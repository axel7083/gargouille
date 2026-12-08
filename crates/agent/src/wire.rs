//! The adapter a connection speaks through, chosen once from the negotiated protocol version:
//! v2 (`v2`), or v1 (`v1`, deprecated). Each method is the adapter's.
//!
//! The client always asks for v2, through the SDK's protocol connector (`Client::protocol_connector`)
//! with both adapters: an agent answering 2 is spoken to in v2; one answering 1 in v1, on the same
//! connection (the connector keeps it because the v1 adapter then sends exactly what the agent
//! read of the v2 request: [`v1::initialize_after_v2`]); anything else, or `-32022`, is
//! `AgentFailure::UnsupportedVersion`. The v1 adapter then repeats `initialize` with what it
//! handles (plans, sub-agents, notices, compactions, which a v2 request has no v1 words for), as
//! ACP allows a client after the agent chose a lower version; an agent refusing the repeat keeps
//! the first. A v1 agent is logged, once, as deprecated.

use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use agent_client_protocol::{ByteStreams, Client};
use gargouille_model::agent::{
    AgentFailure, AgentProvider, AgentReport, AgentSession, ConfigOption, ConfigValue, PromptContent, ProviderSetting,
    SessionId, SignInStatus, StopReason,
};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::oneshot;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};
use tokio_util::sync::CancellationToken;

use crate::requests::Requests;
use crate::{Error, Result, lock, v1, v2};

/// A connection's adapter.
pub(crate) enum Wire {
    V1(v1::Wire),
    V2(Box<v2::Wire>),
}

/// A prompt checked and ready to send, in the adapter's wire types.
pub(crate) enum Prompt {
    V1(v1::Prompt),
    V2(v2::Prompt),
}

/// Calls `$method` of whichever adapter speaks.
macro_rules! either {
    ($wire:expr, $wire_name:ident => $call:expr) => {
        match $wire {
            Wire::V1($wire_name) => $call,
            Wire::V2($wire_name) => $call,
        }
    };
}

impl Wire {
    /// Initialises ACP with an agent writing to `reader` and reading from `writer`, asking for
    /// v2; what it streams and asks goes to `requests`.
    pub(crate) async fn connect<R, W>(reader: R, writer: W, requests: Arc<Requests>) -> Result<(Self, AgentReport)>
    where
        R: AsyncRead + Send + 'static,
        W: AsyncWrite + Send + 'static,
    {
        negotiate(reader, writer, requests).await
    }

    pub(crate) async fn authenticate(&self, method: &str) -> Result<()> {
        either!(self, wire => wire.authenticate(method).await)
    }

    pub(crate) async fn logout(&self) -> Result<()> {
        either!(self, wire => wire.logout().await)
    }

    /// `auth/status`, v2 only here (nothing is sent over v1).
    pub(crate) async fn sign_in_status(&self) -> Result<SignInStatus> {
        match self {
            Self::V2(wire) => wire.sign_in_status().await,
            Self::V1(_) => Err(v2_only("telling its sign-in state")),
        }
    }

    /// `providers/list`, v2 only here (nothing is sent over v1).
    pub(crate) async fn list_providers(&self) -> Result<Vec<AgentProvider>> {
        match self {
            Self::V2(wire) => wire.list_providers().await,
            Self::V1(_) => Err(v2_only("listing LLM providers")),
        }
    }

    /// `providers/set`, v2 only here (nothing is sent over v1).
    pub(crate) async fn set_provider(&self, setting: &ProviderSetting) -> Result<()> {
        match self {
            Self::V2(wire) => wire.set_provider(setting).await,
            Self::V1(_) => Err(v2_only("setting an LLM provider")),
        }
    }

    pub(crate) async fn new_session(
        &self,
        folder: &Path,
        directories: Vec<PathBuf>,
        system_prompt: Option<&str>,
    ) -> Result<SessionId> {
        either!(self, wire => wire.new_session(folder, directories, system_prompt).await)
    }

    pub(crate) async fn resume_session(
        &self,
        session: &SessionId,
        folder: &Path,
        directories: Vec<PathBuf>,
        system_prompt: Option<&str>,
    ) -> Result<()> {
        either!(self, wire => wire.resume_session(session, folder, directories, system_prompt).await)
    }

    pub(crate) async fn list_sessions(
        &self,
        cwd: Option<&Path>,
        cursor: Option<String>,
    ) -> Result<(Vec<AgentSession>, Option<String>)> {
        either!(self, wire => wire.list_sessions(cwd, cursor).await)
    }

    pub(crate) async fn delete_session(&self, session: &SessionId) -> Result<()> {
        either!(self, wire => wire.delete_session(session).await)
    }

    pub(crate) async fn set_config_option(
        &self,
        session: &SessionId,
        id: &str,
        value: ConfigValue,
    ) -> Result<Vec<ConfigOption>> {
        either!(self, wire => wire.set_config_option(session, id, value).await)
    }

    pub(crate) fn prompt_request(&self, session: &SessionId, prompt: &[PromptContent]) -> Result<Prompt> {
        match self {
            Self::V1(wire) => wire.prompt_request(session, prompt).map(Prompt::V1),
            Self::V2(wire) => wire.prompt_request(session, prompt).map(Prompt::V2),
        }
    }

    pub(crate) async fn prompt(&self, session: &SessionId, prompt: Prompt) -> Result<StopReason> {
        match (self, prompt) {
            (Self::V1(wire), Prompt::V1(prompt)) => wire.prompt(session, prompt).await,
            (Self::V2(wire), Prompt::V2(prompt)) => wire.prompt(session, prompt).await,
            _ => Err(Error::other("a prompt made for another protocol version")),
        }
    }

    pub(crate) fn cancel(&self, session: &SessionId) -> Result<()> {
        either!(self, wire => wire.cancel(session))
    }

    pub(crate) async fn close_session(&self, session: &SessionId) -> Result<()> {
        either!(self, wire => wire.close_session(session).await)
    }

    /// `tool_call/cancel`, v2 only: v1 has no such method (nothing is sent).
    pub(crate) async fn cancel_tool_call(&self, session: &SessionId, id: &str) -> Result<()> {
        match self {
            Self::V2(wire) => wire.cancel_tool_call(session, id).await,
            Self::V1(_) => Err(v2_only("cancelling a tool call on its own")),
        }
    }

    /// `terminal/cancel`, v2 only: v1 has no such method (nothing is sent).
    pub(crate) async fn cancel_terminal(&self, session: &SessionId, id: &str) -> Result<()> {
        match self {
            Self::V2(wire) => wire.cancel_terminal(session, id).await,
            Self::V1(_) => Err(v2_only("stopping a terminal")),
        }
    }

    pub(crate) fn end(&self) {
        either!(self, wire => wire.end());
    }

    pub(crate) async fn terminated(&self) {
        either!(self, wire => wire.terminated().await);
    }

    pub(crate) fn on_terminated(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + 'static>> {
        either!(self, wire => Box::pin(wire.on_terminated()))
    }
}

/// What only ACP v2 has (or Gargouille speaks only in v2): unsupported by an agent speaking v1
/// (deprecated).
pub(crate) fn v2_only(what: &str) -> Error {
    AgentFailure::Unsupported {
        what: format!("{what} (ACP v2 only: the agent speaks v1)"),
    }
    .into()
}

/// Asks for v2 through the SDK's protocol connector, falling back to v1 on the same connection
/// for an agent answering 1.
async fn negotiate<R, W>(reader: R, writer: W, requests: Arc<Requests>) -> Result<(Wire, AgentReport)>
where
    R: AsyncRead + Send + 'static,
    W: AsyncWrite + Send + 'static,
{
    let shutdown = CancellationToken::new();
    let turns = Arc::new(v2::Turns::default());
    let (v1_connected, v1_acp) = oneshot::channel();
    let (v2_connected, v2_acp) = oneshot::channel();
    let (v1_connected, v2_connected) = (
        Arc::new(Mutex::new(Some(v1_connected))),
        Arc::new(Mutex::new(Some(v2_connected))),
    );
    let (v1_requests, v2_requests, v1_stopped, v2_stopped) = (
        Arc::clone(&requests),
        Arc::clone(&requests),
        shutdown.clone(),
        shutdown.clone(),
    );
    let v2_turns = Arc::clone(&turns);
    // The connector opens a second connection only when the v1 adapter's `initialize` differs
    // from what the agent read: never, by construction. Should it, that one ends at once.
    let writer: Pin<Box<dyn AsyncWrite + Send>> = Box::pin(writer);
    let reader: Pin<Box<dyn AsyncRead + Send>> = Box::pin(reader);
    let transport = Mutex::new(Some((writer, reader)));
    let agent = move || {
        let (writer, reader) = lock(&transport).take().unwrap_or_else(|| {
            tracing::warn!("the protocol connector asked for a second connection to the agent");
            (Box::pin(tokio::io::sink()), Box::pin(tokio::io::empty()))
        });
        ByteStreams::new(writer.compat_write(), reader.compat())
    };
    let connector = Client
        .protocol_connector()
        .with_v1(move || v1::Slot {
            requests: Arc::clone(&v1_requests),
            connected: Arc::clone(&v1_connected),
            stopped: v1_stopped.clone(),
        })
        .with_v2(move || v2::Slot {
            requests: Arc::clone(&v2_requests),
            turns: Arc::clone(&v2_turns),
            connected: Arc::clone(&v2_connected),
            stopped: v2_stopped.clone(),
        });
    tokio::spawn(async move {
        if let Err(error) = connector.connect_to(agent).await {
            tracing::warn!("agent connection: {error}");
        }
    });
    let acp = v2_acp.await.map_err(|_| Error::Stopped)?;
    let initialized = v2::Wire::initialize(acp.clone(), shutdown.clone(), Arc::clone(&requests), turns);
    tokio::pin!(initialized);
    let mut v1_acp = v1_acp;
    // Set once the connector dropped the v1 adapter's slot without taking it: the connection
    // ended, and how is `initialize`'s to say.
    let mut v1_gone = false;
    // An agent answering 1: the connector hands the connection to the v1 adapter, which must
    // send its `initialize` before the v2 adapter's request ends.
    let handed = loop {
        tokio::select! {
            initialized = &mut initialized => match initialized {
                Ok(v2::Initialized::V2(wire, report)) => return Ok((Wire::V2(wire), report)),
                Ok(v2::Initialized::V1) => break None,
                // The connector dropped the v2 connection for the v1 adapter. Any other failure
                // (another version, the agent's error) is the agent's, kept.
                Err(Error::Stopped) if v2::Wire::ended(&acp) => break None,
                Err(error) => {
                    shutdown.cancel();
                    return Err(error);
                }
            },
            acp = &mut v1_acp, if !v1_gone => match acp {
                Ok(acp) => break Some(acp),
                Err(_) => v1_gone = true,
            },
        }
    };
    let fallback = match handed {
        Some(acp) => Some(acp),
        None if v1_gone => None,
        None => v1_acp.await.ok(),
    };
    // The connection ended before a v1 adapter took it.
    let Some(acp) = fallback else {
        shutdown.cancel();
        return Err(Error::Stopped);
    };
    let (mut wire, mut report) = v1::Wire::initialize(acp, shutdown, requests, v1::initialize_after_v2()).await?;
    match wire.initialize_again().await {
        Ok(again) => report = again,
        Err(error) => tracing::debug!("the agent refused `initialize` again: {error}"),
    }
    let agent = report.info.as_ref().map_or("the agent", |info| info.name.as_str());
    tracing::warn!("{agent} speaks ACP v1, which Gargouille supports for now as deprecated");
    Ok((Wire::V1(wire), report))
}
