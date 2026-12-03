//! The ACP v1 adapter: the SDK's v1 connection and wire types, mapped to and from the model's.
//! No wire type leaves this module.

mod update;

use std::path::Path;
use std::sync::Mutex;

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    CancelNotification, ClientCapabilities, CloseSessionRequest, ContentBlock, Implementation, InitializeRequest,
    NewSessionRequest, PlanCapabilities, PromptRequest, RequestPermissionOutcome, RequestPermissionRequest,
    RequestPermissionResponse, SessionNotification, TextContent,
};
use agent_client_protocol::{ByteStreams, Client, JsonRpcMessage, JsonRpcNotification, UntypedMessage};
use gargouille_model::agent::{Event, SessionId, StopReason, Update};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::oneshot;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

use crate::connection::OnEvent;
use crate::{AgentCapabilities, Error, Result, lock};

/// A v1 connection, initialised.
pub(crate) struct Wire {
    acp: ConnectionTo<agent_client_protocol::Agent>,
    /// Ends the connection's driver, which drops the transport: the agent's input closes.
    shutdown: Mutex<Option<oneshot::Sender<()>>>,
}

impl Wire {
    /// Initialises ACP v1 with an agent writing to `reader` and reading from `writer`; what it
    /// streams goes to `on_event`.
    pub(crate) async fn connect<R, W>(reader: R, writer: W, on_event: OnEvent) -> Result<(Self, AgentCapabilities)>
    where
        R: AsyncRead + Send + 'static,
        W: AsyncWrite + Send + 'static,
    {
        let transport = ByteStreams::new(writer.compat_write(), reader.compat());
        let (connected, acp) = oneshot::channel();
        let (shutdown, stopped) = oneshot::channel::<()>();
        let driver = Client
            .v1()
            .name("gargouille")
            .on_receive_notification(
                async move |notification: SessionUpdateNotification, _cx| {
                    if let Some(event) = notification.event() {
                        on_event(event);
                    }
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |request: RequestPermissionRequest, responder, _cx| {
                    // Never approved on the user's behalf; until they can be asked, the answer is no.
                    tracing::warn!(
                        session = %request.session_id.0,
                        tool_call = %request.tool_call.tool_call_id.0,
                        title = request.tool_call.fields.title.as_deref().unwrap_or_default(),
                        "permission request cancelled: the user cannot be asked yet",
                    );
                    responder.respond(RequestPermissionResponse::new(RequestPermissionOutcome::Cancelled))
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(
                transport,
                async move |cx: ConnectionTo<agent_client_protocol::Agent>| {
                    let _ = connected.send(cx.clone());
                    tokio::select! {
                        _ = stopped => {}
                        () = cx.incoming_closed() => {}
                    }
                    Ok(())
                },
            );
        tokio::spawn(async move {
            if let Err(error) = driver.await {
                tracing::warn!("agent connection: {error}");
            }
        });
        let acp = acp.await.map_err(|_| Error::Stopped)?;
        let wire = Self {
            acp,
            shutdown: Mutex::new(Some(shutdown)),
        };
        // Only what this crate handles: plans. No file system, terminal, elicitation, subagents,
        // notices or compaction.
        let initialize = InitializeRequest::new(ProtocolVersion::V1)
            .client_info(Implementation::new("gargouille", env!("CARGO_PKG_VERSION")).title("Gargouille"))
            .client_capabilities(ClientCapabilities::new().plan(PlanCapabilities::new()));
        let initialized = match wire.acp.send_request(initialize).block_task().await {
            Ok(initialized) => initialized,
            Err(error) => {
                wire.end();
                // The SDK refuses an answer in another version before it reaches us.
                let detail = error.data.as_ref().and_then(|data| data.as_str()).unwrap_or_default();
                return Err(if detail.contains("protocol version") {
                    Error::Version(detail.to_owned())
                } else {
                    wire.error(&error)
                });
            }
        };
        if initialized.protocol_version != ProtocolVersion::V1 {
            wire.end();
            return Err(Error::Version(format!(
                "it answered version {}",
                initialized.protocol_version
            )));
        }
        let capabilities = AgentCapabilities {
            close_session: initialized.agent_capabilities.session_capabilities.close.is_some(),
        };
        Ok((wire, capabilities))
    }

    pub(crate) async fn new_session(&self, folder: &Path) -> Result<SessionId> {
        let session = self.request(NewSessionRequest::new(folder)).await?;
        Ok(SessionId(session.session_id.0.to_string()))
    }

    /// Sends `text`; resolves with the agent's answer.
    pub(crate) async fn prompt(&self, session: &SessionId, text: &str) -> Result<StopReason> {
        let request = PromptRequest::new(
            wire_session(session),
            vec![ContentBlock::Text(TextContent::new(text.to_owned()))],
        );
        Ok(update::stop_reason(self.request(request).await?.stop_reason))
    }

    pub(crate) fn cancel(&self, session: &SessionId) -> Result<()> {
        self.acp
            .send_notification(CancelNotification::new(wire_session(session)))
            .map_err(|error| self.error(&error))
    }

    pub(crate) async fn close_session(&self, session: &SessionId) -> Result<()> {
        self.request(CloseSessionRequest::new(wire_session(session))).await?;
        Ok(())
    }

    /// Ends the connection: the agent's input closes.
    pub(crate) fn end(&self) {
        if let Some(shutdown) = lock(&self.shutdown).take() {
            let _ = shutdown.send(());
        }
    }

    /// Resolves once the connection ended.
    pub(crate) async fn terminated(&self) {
        self.acp.terminated().await;
    }

    async fn request<R>(&self, request: R) -> Result<R::Response>
    where
        R: agent_client_protocol::JsonRpcRequest,
    {
        self.acp
            .send_request(request)
            .block_task()
            .await
            .map_err(|error| self.error(&error))
    }

    /// An error from the SDK: the agent's, or the end of the connection.
    fn error(&self, error: &agent_client_protocol::Error) -> Error {
        if self.acp.is_incoming_closed() || self.acp.termination().is_some() {
            Error::Stopped
        } else {
            Error::Agent(error.to_string())
        }
    }
}

fn wire_session(session: &SessionId) -> agent_client_protocol::v1::schema::SessionId {
    agent_client_protocol::v1::schema::SessionId::new(session.0.as_str())
}

/// `session/update`, read here rather than by the SDK: an update it cannot parse (one of a later
/// version) is [`Update::Other`] instead of dropped.
#[derive(Debug, Clone)]
struct SessionUpdateNotification(serde_json::Value);

const SESSION_UPDATE: &str = "session/update";

impl SessionUpdateNotification {
    fn event(self) -> Option<Event> {
        let session = self.0.get("sessionId")?.as_str()?.to_owned();
        let update = serde_json::from_value::<SessionNotification>(self.0)
            .map_or(Update::Other, |notification| update::update(notification.update));
        Some(Event {
            session: SessionId(session),
            update,
        })
    }
}

impl JsonRpcMessage for SessionUpdateNotification {
    fn matches_method(method: &str) -> bool {
        method == SESSION_UPDATE
    }

    fn method(&self) -> &str {
        SESSION_UPDATE
    }

    fn to_untyped_message(&self) -> std::result::Result<UntypedMessage, agent_client_protocol::Error> {
        UntypedMessage::new(SESSION_UPDATE, &self.0)
    }

    fn parse_message(
        method: &str,
        params: &serde_json::Value,
    ) -> std::result::Result<Self, agent_client_protocol::Error> {
        if method == SESSION_UPDATE {
            Ok(Self(params.clone()))
        } else {
            Err(agent_client_protocol::Error::method_not_found())
        }
    }
}

impl JsonRpcNotification for SessionUpdateNotification {}
