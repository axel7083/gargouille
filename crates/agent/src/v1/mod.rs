//! The ACP v1 adapter: the SDK's v1 connection and wire types, mapped to and from the model's.
//! No wire type leaves this module.
//!
//! **Deprecated:** frozen, bug fixes only. Gargouille speaks v2 (`v2`); this adapter is kept for
//! the agents that do not speak v2 yet, and goes once the agents users rely on do. New features
//! are v2's only.

mod prompt;
mod request;
mod update;

pub(crate) use prompt::blocks as prompt_blocks;
pub(crate) use request::question;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    AuthMethod, AuthenticateRequest, BooleanConfigOptionCapabilities, CancelNotification, ClientCapabilities,
    ClientSessionCapabilities, CloseSessionRequest, CompactionCapabilities, ContentBlock, CreateElicitationResponse,
    DeleteSessionRequest, ElicitationCapabilities, ElicitationFormCapabilities, Implementation, InitializeRequest,
    InitializeResponse, ListSessionsRequest, LogoutRequest, NewSessionRequest, NoticeCapabilities, PlanCapabilities,
    PromptRequest, RequestPermissionRequest, ResumeSessionRequest, SessionConfigOptionValue,
    SessionConfigOptionsCapabilities, SessionNotification, SetSessionConfigOptionRequest, SubagentCapabilities,
    SystemPrompt, TextContent,
};
use agent_client_protocol::{
    Client, ConnectTo, ErrorCode, JsonRpcMessage, JsonRpcNotification, JsonRpcRequest, JsonRpcResponse, Protocol,
    Responder, UntypedMessage,
};
use gargouille_model::Timestamp;
use gargouille_model::agent::{
    AgentFailure, AgentInfo, AgentReport, AgentSession, ConfigOption, ConfigValue, Event, PromptContent, PromptSupport,
    SessionId, SessionSupport, SignInKind, SignInMethod, StopReason, Update,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::requests::{Answer, Asked, Requests, next_id};
use crate::{Error, Result, lock};

/// A v1 connection, initialised.
pub(crate) struct Wire {
    acp: ConnectionTo<agent_client_protocol::Agent>,
    /// Ends the connection's driver, which drops the transport: the agent's input closes.
    shutdown: CancellationToken,
    /// How to sign in, told with a `-32000`.
    sign_in: Vec<SignInMethod>,
    /// What a prompt may hold beyond text and resource links, as the agent advertised.
    prompt: PromptSupport,
    /// Where what the agent answers about a session goes, in wire order.
    requests: Arc<Requests>,
}

/// Drives a v1 connection with `agent` until `stopped` or until the agent's output ends; the
/// connection goes to `connected` as soon as it runs. What the agent streams and asks goes to
/// `requests`.
pub(crate) async fn drive(
    agent: impl ConnectTo<Client>,
    requests: Arc<Requests>,
    connected: oneshot::Sender<ConnectionTo<agent_client_protocol::Agent>>,
    stopped: CancellationToken,
) -> agent_client_protocol::Result<()> {
    let (on_update, on_permission, on_question) = (Arc::clone(&requests), Arc::clone(&requests), requests);
    Client
        .v1()
        .name("gargouille")
        .on_receive_notification(
            async move |notification: SessionUpdateNotification, _cx| {
                if let Some(event) = notification.event() {
                    on_update.emit(event);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, _cx| {
                let asked = Asked::Permission(request::permission(next_id(), request));
                ask(&on_permission, asked, responder, |answer| match answer {
                    Answer::Permission(answer) => Some(request::permission_answer(answer)),
                    Answer::Question(_) => None,
                });
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: ElicitationRequest, responder, _cx| match request::question(next_id(), &request.0) {
                Ok(question) => {
                    ask(
                        &on_question,
                        Asked::Question(question),
                        responder,
                        |answer| match answer {
                            Answer::Question(answer) => Some(request::question_answer(answer)),
                            Answer::Permission(_) => None,
                        },
                    );
                    Ok(())
                }
                Err(refused) => {
                    // `-32602`, as the recorder answers it: a recording replays.
                    tracing::warn!("question refused: {refused}");
                    responder.respond_with_error(agent_client_protocol::Error::invalid_params())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(agent, async move |cx: ConnectionTo<agent_client_protocol::Agent>| {
            let _ = connected.send(cx.clone());
            tokio::select! {
                () = stopped.cancelled() => {}
                () = cx.incoming_closed() => {}
            }
            Ok(())
        })
        .await
}

/// The v1 implementation of a connection negotiated by the SDK's protocol connector: the
/// connection goes to `connected` (once: a second one is refused).
pub(crate) struct Slot {
    pub(crate) requests: Arc<Requests>,
    pub(crate) connected: Arc<Mutex<Option<oneshot::Sender<ConnectionTo<agent_client_protocol::Agent>>>>>,
    pub(crate) stopped: CancellationToken,
}

impl ConnectTo<agent_client_protocol::Agent> for Slot {
    async fn connect_to(self, agent: impl ConnectTo<Client>) -> agent_client_protocol::Result<()> {
        let Some(connected) = lock(&self.connected).take() else {
            return Err(agent_client_protocol::Error::internal_error().data("one v1 connection only"));
        };
        drive(agent, self.requests, connected, self.stopped).await
    }
}

impl Wire {
    /// Initialises ACP v1 on `acp` with `request`: the agent must answer version 1.
    pub(crate) async fn initialize(
        acp: ConnectionTo<agent_client_protocol::Agent>,
        shutdown: CancellationToken,
        requests: Arc<Requests>,
        request: InitializeRequest,
    ) -> Result<(Self, AgentReport)> {
        let mut wire = Self {
            acp,
            shutdown,
            sign_in: Vec::new(),
            prompt: PromptSupport::default(),
            requests,
        };
        let initialized = match wire.acp.send_request(request).block_task().await {
            Ok(initialized) => initialized,
            Err(error) => {
                wire.end();
                return Err(wire.initialize_error(&error));
            }
        };
        if initialized.protocol_version != ProtocolVersion::V1 {
            wire.end();
            return Err(AgentFailure::UnsupportedVersion {
                version: Some(initialized.protocol_version.as_u16().into()),
            }
            .into());
        }
        let report = report(initialized);
        wire.sign_in.clone_from(&report.sign_in);
        wire.prompt = report.prompt;
        Ok((wire, report))
    }

    /// Repeats `initialize` with what this adapter handles ([`initialize`]), as a client may once
    /// the agent chose v1; the agent's new answer.
    pub(crate) async fn initialize_again(&mut self) -> Result<AgentReport> {
        let initialized = self
            .acp
            .send_request(initialize())
            .block_task()
            .await
            .map_err(|error| self.error(&error, None))?;
        if initialized.protocol_version != ProtocolVersion::V1 {
            return Err(AgentFailure::UnsupportedVersion {
                version: Some(initialized.protocol_version.as_u16().into()),
            }
            .into());
        }
        let report = report(initialized);
        self.sign_in.clone_from(&report.sign_in);
        self.prompt = report.prompt;
        Ok(report)
    }

    /// `initialize` failed: another protocol version (the SDK refuses an answer in another
    /// version before it reaches us), or the agent's error.
    fn initialize_error(&self, error: &agent_client_protocol::Error) -> Error {
        let detail = error.data.as_ref().and_then(|data| data.as_str()).unwrap_or_default();
        if detail.contains("protocol version") {
            AgentFailure::UnsupportedVersion {
                version: answered_version(detail),
            }
            .into()
        } else {
            self.error(error, None)
        }
    }

    /// Signs in with `method`, which the agent runs itself.
    pub(crate) async fn authenticate(&self, method: &str) -> Result<()> {
        self.request(AuthenticateRequest::new(method.to_owned()), None).await?;
        Ok(())
    }

    pub(crate) async fn logout(&self) -> Result<()> {
        self.request(LogoutRequest::new(), None).await?;
        Ok(())
    }

    /// Opens a session in `folder`, with these directories besides it and this system prompt
    /// (`append`, one text block), when given. Its config options, when the agent gave some (its
    /// modes are ignored), are told ([`Update::ConfigOptions`]) before the agent's next message is
    /// read: in order with the updates that follow.
    pub(crate) async fn new_session(
        &self,
        folder: &Path,
        directories: Vec<PathBuf>,
        system_prompt: Option<&str>,
    ) -> Result<SessionId> {
        let requests = Arc::clone(&self.requests);
        let request = NewSessionRequest::new(folder)
            .additional_directories(directories)
            .system_prompt(system_prompt.map(self::system_prompt));
        self.request_in_order(request, None, move |answer| {
            let session = SessionId(answer.session_id.0.to_string());
            // Before the agent's next message: it can never be anyone's child.
            requests.root(&session);
            if let Some(options) = answer.config_options {
                requests.emit(Event {
                    session: Some(session.clone()),
                    update: Update::ConfigOptions(update::config_options(options)),
                });
            }
            session
        })
        .await
    }

    /// Resumes `session` in `folder` (`session/resume`, never `session/load`), with these
    /// directories besides it and this system prompt, when given. Its config options are told as
    /// with [`Wire::new_session`].
    pub(crate) async fn resume_session(
        &self,
        session: &SessionId,
        folder: &Path,
        directories: Vec<PathBuf>,
        system_prompt: Option<&str>,
    ) -> Result<()> {
        let requests = Arc::clone(&self.requests);
        let request = ResumeSessionRequest::new(wire_session(session), folder)
            .additional_directories(directories)
            .system_prompt(system_prompt.map(self::system_prompt));
        let about = session.clone();
        self.request_in_order(request, Some(session), move |answer| {
            if let Some(options) = answer.config_options {
                requests.emit(Event {
                    session: Some(about),
                    update: Update::ConfigOptions(update::config_options(options)),
                });
            }
        })
        .await
    }

    /// One page of the agent's sessions (`session/list`), in `cwd` only when given, from `cursor`
    /// (the last page's, opaque): the sessions, and the next page's cursor (none at the end).
    pub(crate) async fn list_sessions(
        &self,
        cwd: Option<&Path>,
        cursor: Option<String>,
    ) -> Result<(Vec<AgentSession>, Option<String>)> {
        let request = ListSessionsRequest::new()
            .cwd(cwd.map(Path::to_path_buf))
            .cursor(cursor);
        let page = self.request(request, None).await?;
        let sessions = page
            .sessions
            .into_iter()
            .map(|info| AgentSession {
                id: SessionId(info.session_id.0.to_string()),
                folder: info.cwd,
                additional_directories: info.additional_directories,
                title: info.title,
                updated_at: info.updated_at.as_deref().and_then(Timestamp::parse),
                stored: None,
            })
            .collect();
        Ok((sessions, page.next_cursor))
    }

    pub(crate) async fn delete_session(&self, session: &SessionId) -> Result<()> {
        self.request(DeleteSessionRequest::new(wire_session(session)), Some(session))
            .await?;
        Ok(())
    }

    /// Sets config option `id` of `session`; resolves with all of them, as the agent answered,
    /// told ([`Update::ConfigOptions`]) before the agent's next message is read.
    pub(crate) async fn set_config_option(
        &self,
        session: &SessionId,
        id: &str,
        value: ConfigValue,
    ) -> Result<Vec<ConfigOption>> {
        let value = match value {
            ConfigValue::Id(id) => SessionConfigOptionValue::value_id(id),
            ConfigValue::Boolean(value) => SessionConfigOptionValue::boolean(value),
        };
        let request = SetSessionConfigOptionRequest::new(wire_session(session), id.to_owned(), value);
        let (requests, about) = (Arc::clone(&self.requests), session.clone());
        self.request_in_order(request, Some(session), move |answer| {
            let options = update::config_options(answer.config_options);
            requests.emit(Event {
                session: Some(about),
                update: Update::ConfigOptions(options.clone()),
            });
            options
        })
        .await
    }

    /// `prompt` for `session`, ready to send, when the agent takes it all (see [`prompt_blocks`]):
    /// nothing is sent yet.
    pub(crate) fn prompt_request(&self, session: &SessionId, prompt: &[PromptContent]) -> Result<Prompt> {
        Ok(Prompt(PromptRequest::new(
            wire_session(session),
            prompt_blocks(self.prompt, prompt)?,
        )))
    }

    /// Sends `prompt`, made by [`Wire::prompt_request`]; resolves with the agent's answer.
    pub(crate) async fn prompt(&self, session: &SessionId, prompt: Prompt) -> Result<StopReason> {
        Ok(update::stop_reason(
            self.request(prompt.0, Some(session)).await?.stop_reason,
        ))
    }

    pub(crate) fn cancel(&self, session: &SessionId) -> Result<()> {
        self.acp
            .send_notification(CancelNotification::new(wire_session(session)))
            .map_err(|error| self.error(&error, Some(session)))
    }

    pub(crate) async fn close_session(&self, session: &SessionId) -> Result<()> {
        self.request(CloseSessionRequest::new(wire_session(session)), Some(session))
            .await?;
        Ok(())
    }

    /// Ends the connection: the agent's input closes.
    pub(crate) fn end(&self) {
        self.shutdown.cancel();
    }

    /// Resolves once the connection ended.
    pub(crate) async fn terminated(&self) {
        self.acp.terminated().await;
    }

    /// Resolves once the connection ended; outlives the wire.
    pub(crate) fn on_terminated(&self) -> impl Future<Output = ()> + Send + 'static {
        let acp = self.acp.clone();
        async move {
            acp.terminated().await;
        }
    }

    /// Sends `request`, about `session` if any.
    async fn request<R>(&self, request: R, session: Option<&SessionId>) -> Result<R::Response>
    where
        R: agent_client_protocol::JsonRpcRequest,
    {
        self.acp
            .send_request(request)
            .block_task()
            .await
            .map_err(|error| self.error(&error, session))
    }

    /// Sends `request`, about `session` if any; `then` takes the answer on the dispatch loop,
    /// before the agent's next message is read: what it tells is in wire order.
    async fn request_in_order<R, T>(
        &self,
        request: R,
        session: Option<&SessionId>,
        then: impl FnOnce(R::Response) -> T + Send + 'static,
    ) -> Result<T>
    where
        R: agent_client_protocol::JsonRpcRequest,
        T: Send + 'static,
    {
        let (answered, answer) = oneshot::channel();
        self.acp
            .prepare_request(request)
            .on_receiving_result(async move |result| {
                let _ = answered.send(result.map(then));
                // An error here would end the connection: the caller is told instead.
                Ok(())
            })
            .map_err(|error| self.error(&error, session))?;
        // Dropped unanswered: the connection ended.
        let result = answer.await.map_err(|_| Error::Stopped)?;
        result.map_err(|error| self.error(&error, session))
    }

    /// An error from the SDK, for a request about `session` if any: the agent's, explained, or the
    /// end of the connection.
    fn error(&self, error: &agent_client_protocol::Error, session: Option<&SessionId>) -> Error {
        if self.acp.is_incoming_closed() || self.acp.termination().is_some() {
            return Error::Stopped;
        }
        Error::Failure(match (error.code, session) {
            (ErrorCode::AUTH_REQUIRED, _) => AgentFailure::SignInRequired {
                methods: self.sign_in.clone(),
            },
            (ErrorCode::RESOURCE_NOT_FOUND, Some(session)) => AgentFailure::UnknownSession {
                session: session.clone(),
            },
            (code, _) => AgentFailure::Other {
                code: Some(i32::from(code).into()),
                message: error.to_string(),
            },
        })
    }
}

/// A prompt checked and ready to send: what the agent takes, as wire content blocks (which do not
/// leave this module).
pub(crate) struct Prompt(PromptRequest);

/// `initialize`: who the client is, and only what this crate handles: plans, question forms,
/// sub-agents, notices, compactions and boolean config options. No URL questions, file system or
/// terminal.
fn initialize() -> InitializeRequest {
    InitializeRequest::new(ProtocolVersion::V1)
        .client_info(client_info())
        .client_capabilities(
            ClientCapabilities::new()
                .plan(PlanCapabilities::new())
                .subagents(SubagentCapabilities::new())
                .elicitation(ElicitationCapabilities::new().form(ElicitationFormCapabilities::new()))
                .session(
                    ClientSessionCapabilities::new()
                        .notices(NoticeCapabilities::new())
                        .compaction(CompactionCapabilities::new())
                        .config_options(
                            SessionConfigOptionsCapabilities::new().boolean(BooleanConfigOptionCapabilities::new()),
                        ),
                ),
        )
}

/// Who the client is.
fn client_info() -> Implementation {
    Implementation::new("gargouille", env!("CARGO_PKG_VERSION")).title("Gargouille")
}

/// `initialize` on a connection a v2 `initialize` opened, which a v1 agent answered: what the
/// agent read of the v2 request, in v1's words (the SDK's protocol connector compares the two, and
/// keeps the connection only when they are the same). Question forms and boolean config options:
/// v2's baseline beyond them (plans, sub-agents, notices, compactions) has no v1 marker in a v2
/// request, so the agent was not told about it.
pub(crate) fn initialize_after_v2() -> InitializeRequest {
    InitializeRequest::new(ProtocolVersion::V1)
        .client_info(client_info())
        .client_capabilities(
            ClientCapabilities::new()
                .elicitation(ElicitationCapabilities::new().form(ElicitationFormCapabilities::new()))
                .session(ClientSessionCapabilities::new().config_options(
                    SessionConfigOptionsCapabilities::new().boolean(BooleanConfigOptionCapabilities::new()),
                )),
        )
}

/// What the agent said about itself, as the model's.
fn report(initialized: InitializeResponse) -> AgentReport {
    let capabilities = initialized.agent_capabilities;
    let sessions = &capabilities.session_capabilities;
    AgentReport {
        info: initialized.agent_info.map(
            |Implementation {
                 name, title, version, ..
             }| AgentInfo { name, title, version },
        ),
        protocol_version: initialized.protocol_version.as_u16(),
        prompt: PromptSupport {
            image: capabilities.prompt_capabilities.image,
            audio: capabilities.prompt_capabilities.audio,
            embedded_context: capabilities.prompt_capabilities.embedded_context,
        },
        sessions: SessionSupport {
            load: capabilities.load_session,
            resume: sessions.resume.is_some(),
            list: sessions.list.is_some(),
            close: sessions.close.is_some(),
            delete: sessions.delete.is_some(),
            system_prompt: sessions.system_prompt.is_some(),
            additional_directories: sessions.additional_directories.is_some(),
        },
        sign_in: initialized.auth_methods.into_iter().map(sign_in_method).collect(),
        sign_out: capabilities.auth.logout.is_some(),
        sign_in_status: None,
        providers: None,
    }
}

fn sign_in_method(method: AuthMethod) -> SignInMethod {
    let (id, name, description) = (
        method.id().0.to_string(),
        method.name().to_owned(),
        method.description().map(str::to_owned),
    );
    let kind = match method {
        AuthMethod::Agent(_) => SignInKind::Agent,
        AuthMethod::Terminal(terminal) => {
            let mut env: Vec<(String, String)> = terminal.env.into_iter().collect();
            env.sort();
            SignInKind::Terminal {
                args: terminal.args,
                env,
            }
        }
        _ => SignInKind::Other,
    };
    SignInMethod {
        id,
        name,
        description,
        kind,
    }
}

/// The version an agent answered, from the SDK's refusal: the number after `negotiated`, or the
/// first one.
pub(crate) fn answered_version(detail: &str) -> Option<u64> {
    let detail = detail.split_once("negotiated").map_or(detail, |(_, after)| after);
    detail
        .split(|c: char| !c.is_ascii_digit())
        .find(|number| !number.is_empty())
        .and_then(|number| number.parse().ok())
}

/// A system prompt: `append`, one text block (never empty: the caller checks).
fn system_prompt(text: &str) -> SystemPrompt {
    SystemPrompt::new(vec![ContentBlock::Text(TextContent::new(text.to_owned()))])
}

fn wire_session(session: &SessionId) -> agent_client_protocol::v1::schema::SessionId {
    agent_client_protocol::v1::schema::SessionId::new(session.0.as_str())
}

/// Asks the user `asked`, answered on the wire through `responder` as `wire` says; the agent
/// withdrawing it (`$/cancel_request`) closes it. Returns at once: the dispatch loop goes on.
pub(crate) fn ask<T, P>(
    requests: &Arc<Requests>,
    asked: Asked,
    responder: Responder<T, P>,
    wire: fn(Answer) -> Option<T>,
) where
    T: JsonRpcResponse + 'static,
    P: Protocol,
    Responder<T, P>: Send + 'static,
{
    let id = match &asked {
        Asked::Permission(request) => request.id,
        Asked::Question(question) => question.id,
    };
    let withdrawn = responder.cancellation();
    let reply = Box::new(move |answer| {
        if let Some(answer) = wire(answer) {
            let _ = responder.respond(answer);
        }
    });
    let closed = requests.ask(asked, reply);
    let requests = Arc::clone(requests);
    tokio::spawn(async move {
        tokio::select! {
            () = withdrawn.cancelled() => requests.withdraw(id),
            _ = closed => {}
        }
    });
}

/// `elicitation/create`, read here rather than by the SDK: a field it cannot parse (a kind or a
/// format of a later version) is kept raw instead of the question refused.
#[derive(Debug, Clone)]
struct ElicitationRequest(serde_json::Value);

const ELICITATION_CREATE: &str = "elicitation/create";

impl JsonRpcMessage for ElicitationRequest {
    fn matches_method(method: &str) -> bool {
        method == ELICITATION_CREATE
    }

    fn method(&self) -> &str {
        ELICITATION_CREATE
    }

    fn to_untyped_message(&self) -> std::result::Result<UntypedMessage, agent_client_protocol::Error> {
        UntypedMessage::new(ELICITATION_CREATE, &self.0)
    }

    fn parse_message(
        method: &str,
        params: &serde_json::Value,
    ) -> std::result::Result<Self, agent_client_protocol::Error> {
        if method == ELICITATION_CREATE {
            Ok(Self(params.clone()))
        } else {
            Err(agent_client_protocol::Error::method_not_found())
        }
    }
}

impl JsonRpcRequest for ElicitationRequest {
    type Response = CreateElicitationResponse;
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
            session: Some(SessionId(session)),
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
