//! The ACP v2 adapter: the SDK's v2 connection and wire types, mapped to and from the model's. No
//! wire type leaves this module. ACP v2 is in Preview, and always asked for: the SDK's protocol
//! connector falls back to the (deprecated) v1 adapter for an agent answering version 1.
//!
//! What differs from v1, besides the shapes:
//! - **The agent tells its sessions' state** (`state_update`): nothing is inferred. A prompt's
//!   answer only says the user's message was inserted (`{messageId}`); the turn ends at the first
//!   `idle` after the agent told the work started (or after the answer), with its stop reason,
//!   `error` with its error. The agent's echo of the user's own prompt (`user_message` with that
//!   id) is not given on: the app keeps the prompt as the user sent it. An echo arriving before
//!   the answer is held until the answer says whose it is.
//! - **A turn always ends:** at the agent's idle state; when its session is closed or deleted
//!   (cancelled: the agent may never tell it idle); when the connection ends (the agent crashed
//!   or stopped). Background work does not keep it running: idle ends it whatever the list
//!   says. Idle told again without a stop reason (the list changed) is the same state: it ends
//!   no prompt whose work the agent has not told started.
//! - **Background work** (v2 only): each state's list, tool calls that outlive their turn,
//!   the agent's terminals (`update`); one tool call or terminal cancelled on its own
//!   (`tool_call/cancel`, `terminal/cancel`), sent by [`crate::Connection`] only while it
//!   allows it: the answer accepts, the final status or exit status confirms.
//! - **Cancelling a turn answers nothing for the user:** the agent withdraws what it no longer
//!   needs (`$/cancel_request`); a request answered `cancelled` declines that operation only.
//! - Listing, resuming and closing sessions come with `session`; signing out with any sign-in
//!   method.
//! - **The agent's sign-in state and LLM providers** (ACP's unstable `auth/status` and
//!   `providers/*`, v2 only here): asked right after `initialize`, each only when advertised
//!   (`auth.status`, `providers`); `auth/status_update` is given on only from an agent that
//!   advertised `auth.status`. An answer that fails is a state `unknown`, or no providers, logged:
//!   never a failure to connect. A provider is set with its whole header map, whose values never
//!   reach a log or an error.

mod prompt;
mod request;
mod update;

pub(crate) use prompt::blocks as prompt_blocks;

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use agent_client_protocol::schema::{IndexMap, ProtocolVersion};
use agent_client_protocol::v2::ConnectionTo;
use agent_client_protocol::v2::schema::{
    AuthAccount, AuthMethod, AuthState, AuthStatusRequest, AuthStatusUpdateNotification, CancelSessionNotification,
    CancelTerminalRequest, CancelToolCallRequest, ClientCapabilities, CloseSessionRequest, ContentBlock,
    CreateElicitationResponse, DeleteSessionRequest, ElicitationCapabilities, ElicitationFormCapabilities,
    Implementation, InitializeRequest, InitializeResponse, ListProvidersRequest, ListSessionsRequest, LlmProtocol,
    LoginAuthRequest, LogoutAuthRequest, NewSessionRequest, PromptRequest, ProviderInfo, RequestPermissionRequest,
    ResumeSessionRequest, SessionConfigOptionValue, SetProviderRequest, SetSessionConfigOptionRequest, SystemPrompt,
    TextContent, UpdateSessionNotification,
};
use agent_client_protocol::{
    Client, ConnectTo, ErrorCode, JsonRpcMessage, JsonRpcNotification, JsonRpcRequest, UntypedMessage,
};
use gargouille_model::Timestamp;
use gargouille_model::agent::{
    Account, AgentFailure, AgentInfo, AgentProvider, AgentReport, AgentSession, ConfigOption, ConfigValue, Event,
    MessageChunk, MessageRole, PromptContent, PromptSupport, ProviderForm, ProviderRoute, ProviderSetting, SessionId,
    SessionState, SessionSupport, SignInKind, SignInMethod, SignInState, SignInStatus, StopReason, TurnError, Update,
};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::requests::{Answer, Asked, Requests, next_id};
use crate::v1::ask;
use crate::{Error, Result, lock};

/// How many of a session's own prompts' message ids are kept, to recognise the agent's echo of
/// them: the echo follows the prompt; an older one is never asked for (no replay).
const OWN_MESSAGES: usize = 16;

/// A v2 connection, initialised.
pub(crate) struct Wire {
    acp: ConnectionTo<agent_client_protocol::Agent>,
    /// Ends the connection's driver: the agent's input closes.
    shutdown: CancellationToken,
    /// How to sign in, told with a `-32000`.
    sign_in: Vec<SignInMethod>,
    /// What a prompt may hold beyond text and resource links, as the agent advertised.
    prompt: PromptSupport,
    /// Where what the agent answers about a session goes, in wire order.
    requests: Arc<Requests>,
    /// The prompts waiting for their turn to end, and the user's messages.
    turns: Arc<Turns>,
}

/// The prompts sent and what the agent tells about their turns, shared with the dispatch loop;
/// and whether it tells its sign-in state.
#[derive(Default)]
pub(crate) struct Turns {
    inner: Mutex<TurnsInner>,
    /// The agent advertised `auth.status`: its `auth/status_update` is given on (ignored before
    /// `initialize` answered, and without it).
    tells_sign_in: AtomicBool,
}

#[derive(Default)]
struct TurnsInner {
    /// The prompts whose turn has not ended, by session.
    waiting: HashMap<SessionId, Vec<Watch>>,
    /// How many prompts of each session wait for their answer: the user's messages told meanwhile
    /// are held (`held`) until it says which is the prompt's.
    unanswered: HashMap<SessionId, usize>,
    /// The user's messages held, by session, in order.
    held: HashMap<SessionId, Vec<Event>>,
    /// The ids of each session's latest prompts, as the agent answered them.
    own: HashMap<SessionId, VecDeque<String>>,
    /// The sessions the agent last told idle: an idle again is a repeat (the same state, its
    /// background list changed, say).
    idle: HashSet<SessionId>,
    /// A prompt's next number.
    next: u64,
}

/// A prompt waiting for its turn to end.
struct Watch {
    number: u64,
    /// The agent told work running since the prompt was sent.
    started: bool,
    /// The agent answered the prompt: its message is inserted.
    inserted: bool,
    ended: oneshot::Sender<Ended>,
}

/// How a turn ended: the idle state's stop reason and error, the prompt's error answer, or its
/// session closed or deleted. A turn whose connection ended has its sender dropped.
enum Ended {
    Idle(StopReason, Option<TurnError>),
    Refused(agent_client_protocol::Error),
    Closed,
}

impl Turns {
    /// `event` arrives on the dispatch loop: given on to `requests` (a user's message of a prompt
    /// of ours dropped, or held while a prompt waits for its answer), then the turn it ends
    /// resolved.
    fn arrived(&self, requests: &Requests, event: Event) {
        let mut inner = lock(&self.inner);
        let Some(session) = event.session.clone() else {
            drop(inner);
            requests.emit(event);
            return;
        };
        if let Update::Message(MessageChunk {
            role: MessageRole::User,
            id: Some(id),
            ..
        }) = &event.update
        {
            if inner.unanswered.get(&session).is_some_and(|count| *count > 0) {
                inner.held.entry(session).or_default().push(event);
                return;
            }
            if inner.own.get(&session).is_some_and(|own| own.contains(id)) {
                return;
            }
        }
        let state = match &event.update {
            Update::State(state) => Some(state.clone()),
            _ => None,
        };
        // Given on before the turn resolves: the prompt resolves after its updates.
        requests.emit(event);
        match state {
            Some(SessionState::Running | SessionState::RequiresAction) => {
                inner.idle.remove(&session);
                for watch in inner.waiting.get_mut(&session).into_iter().flatten() {
                    watch.started = true;
                }
            }
            Some(SessionState::Unknown) => {
                inner.idle.remove(&session);
            }
            Some(SessionState::Idle { stop_reason, error }) => {
                // Idle again without a stop reason is the same state told again (its background
                // list changed): it ends no work, so not a prompt inserted whose work the agent
                // has not told started yet. One with a stop reason ends it, the agent never
                // having told it running.
                let repeat = !inner.idle.insert(session.clone()) && stop_reason == StopReason::Other;
                if let Some(waiting) = inner.waiting.get_mut(&session) {
                    let (ended, still): (Vec<Watch>, Vec<Watch>) = std::mem::take(waiting)
                        .into_iter()
                        .partition(|watch| watch.started || (watch.inserted && !repeat));
                    *waiting = still;
                    for watch in ended {
                        let _ = watch.ended.send(Ended::Idle(stop_reason, error.clone()));
                    }
                }
            }
            _ => {}
        }
    }

    /// A prompt of `session` is about to be sent: its number, and where its end goes.
    fn sent(&self, session: &SessionId) -> (u64, oneshot::Receiver<Ended>) {
        let mut inner = lock(&self.inner);
        inner.next += 1;
        let number = inner.next;
        let (ended, end) = oneshot::channel();
        inner.waiting.entry(session.clone()).or_default().push(Watch {
            number,
            started: false,
            inserted: false,
            ended,
        });
        *inner.unanswered.entry(session.clone()).or_default() += 1;
        (number, end)
    }

    /// Prompt `number` of `session` is answered, on the dispatch loop: its message id, or why it
    /// was not inserted. The user's messages held are given on, the prompt's own dropped.
    fn answered(
        &self,
        requests: &Requests,
        session: &SessionId,
        number: u64,
        answer: std::result::Result<String, agent_client_protocol::Error>,
    ) {
        let mut inner = lock(&self.inner);
        let waiting = inner.waiting.entry(session.clone()).or_default();
        let at = waiting.iter().position(|watch| watch.number == number);
        match answer {
            Ok(message) => {
                if let Some(at) = at {
                    waiting[at].inserted = true;
                }
                let own = inner.own.entry(session.clone()).or_default();
                if own.len() == OWN_MESSAGES {
                    own.pop_front();
                }
                own.push_back(message);
            }
            Err(error) => {
                if let Some(at) = at {
                    let _ = waiting.remove(at).ended.send(Ended::Refused(error));
                }
            }
        }
        let unanswered = inner.unanswered.entry(session.clone()).or_default();
        *unanswered = unanswered.saturating_sub(1);
        if *unanswered > 0 {
            return;
        }
        inner.unanswered.remove(session);
        let held = inner.held.remove(session).unwrap_or_default();
        let own = inner.own.get(session).cloned().unwrap_or_default();
        drop(inner);
        for event in held {
            let ours = matches!(&event.update, Update::Message(MessageChunk { id: Some(id), .. }) if own.contains(id));
            if !ours {
                requests.emit(event);
            }
        }
    }

    /// What is kept about `session` is forgotten: it is closed or deleted. Its turns end: the
    /// agent may never tell them idle.
    fn forget(&self, session: &SessionId) {
        let mut inner = lock(&self.inner);
        inner.own.remove(session);
        inner.idle.remove(session);
        inner.held.remove(session);
        inner.unanswered.remove(session);
        for watch in inner.waiting.remove(session).unwrap_or_default() {
            let _ = watch.ended.send(Ended::Closed);
        }
    }

    /// The connection ended: every turn waiting ends with it (its sender dropped: the agent
    /// stopped), and nothing is held any more.
    fn connection_ended(&self) {
        let mut inner = lock(&self.inner);
        inner.waiting.clear();
        inner.unanswered.clear();
        inner.held.clear();
    }
}

/// Ends the turns waiting when the connection's driver ends, however it ends (returned or
/// dropped).
struct EndTurns(Arc<Turns>);

impl Drop for EndTurns {
    fn drop(&mut self) {
        self.0.connection_ended();
    }
}

/// Drives a v2 connection with `agent` until `stopped` or until the agent's output ends; the
/// connection goes to `connected` as soon as it runs.
async fn drive(
    agent: impl ConnectTo<Client>,
    requests: Arc<Requests>,
    turns: Arc<Turns>,
    connected: oneshot::Sender<ConnectionTo<agent_client_protocol::Agent>>,
    stopped: CancellationToken,
) -> agent_client_protocol::Result<()> {
    let (on_permission, on_question) = (Arc::clone(&requests), Arc::clone(&requests));
    let (on_sign_in, sign_in_told) = (Arc::clone(&requests), Arc::clone(&turns));
    let _end_turns = EndTurns(Arc::clone(&turns));
    Client
        .v2()
        .name("gargouille")
        .on_receive_notification(
            async move |notification: SessionUpdateNotification, _cx| {
                for event in notification.events() {
                    turns.arrived(&requests, event);
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_notification(
            async move |notification: AuthStatusUpdateNotification, _cx| {
                // Connection-wide: about no session.
                if sign_in_told.tells_sign_in.load(Ordering::Acquire) {
                    on_sign_in.emit(Event {
                        session: None,
                        update: Update::SignInStatus(sign_in_status(&notification.state, notification.accounts)),
                    });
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
                    // `-32602`: forms are advertised, URL mode is not.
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

/// The v2 implementation of a connection negotiated by the SDK's protocol connector: the
/// connection goes to `connected` (once: a second one is refused).
pub(crate) struct Slot {
    pub(crate) requests: Arc<Requests>,
    pub(crate) turns: Arc<Turns>,
    pub(crate) connected: Arc<Mutex<Option<oneshot::Sender<ConnectionTo<agent_client_protocol::Agent>>>>>,
    pub(crate) stopped: CancellationToken,
}

impl ConnectTo<agent_client_protocol::Agent> for Slot {
    async fn connect_to(self, agent: impl ConnectTo<Client>) -> agent_client_protocol::Result<()> {
        let Some(connected) = lock(&self.connected).take() else {
            return Err(agent_client_protocol::Error::internal_error().data("one v2 connection only"));
        };
        drive(agent, self.requests, self.turns, connected, self.stopped).await
    }
}

/// What `initialize` on a v2 connection gave.
pub(crate) enum Initialized {
    /// The agent speaks v2.
    V2(Box<Wire>, AgentReport),
    /// The agent answered version 1: the protocol connector hands the connection to the v1
    /// adapter.
    V1,
}

impl Wire {
    /// Initialises ACP v2 on `acp`.
    pub(crate) async fn initialize(
        acp: ConnectionTo<agent_client_protocol::Agent>,
        shutdown: CancellationToken,
        requests: Arc<Requests>,
        turns: Arc<Turns>,
    ) -> Result<Initialized> {
        let mut wire = Self {
            acp,
            shutdown,
            sign_in: Vec::new(),
            prompt: PromptSupport::default(),
            requests,
            turns,
        };
        let initialized = match wire.acp.send_initialize(initialize()).block_task().await {
            Ok(agent_client_protocol::v2::InitializeOutcome::Initialized(initialized)) => initialized,
            Ok(_lower) => return Ok(Initialized::V1),
            Err(error) => return Err(wire.initialize_error(&error)),
        };
        if initialized.protocol_version != ProtocolVersion::V2 {
            wire.end();
            return Err(AgentFailure::UnsupportedVersion {
                version: Some(initialized.protocol_version.as_u16().into()),
            }
            .into());
        }
        let tells_sign_in = initialized
            .capabilities
            .auth
            .as_ref()
            .is_some_and(|auth| auth.status.is_some());
        let lists_providers = initialized.capabilities.providers.is_some();
        let mut report = report(*initialized);
        wire.sign_in.clone_from(&report.sign_in);
        wire.prompt = report.prompt;
        wire.requests.told_by_the_agent();
        if tells_sign_in {
            // Its changes from now on: told after its answer, they replace it.
            wire.turns.tells_sign_in.store(true, Ordering::Release);
            report.sign_in_status = Some(match wire.sign_in_status().await {
                Ok(status) => status,
                Err(Error::Stopped) => return Err(Error::Stopped),
                Err(error) => {
                    tracing::warn!("the agent did not tell its sign-in state: {error}");
                    SignInStatus {
                        state: SignInState::Unknown,
                        accounts: Vec::new(),
                    }
                }
            });
        }
        if lists_providers {
            report.providers = Some(match wire.list_providers().await {
                Ok(providers) => providers,
                Err(Error::Stopped) => return Err(Error::Stopped),
                Err(error) => {
                    tracing::warn!("the agent did not list its LLM providers: {error}");
                    Vec::new()
                }
            });
        }
        Ok(Initialized::V2(Box::new(wire), report))
    }

    /// Whether the connection ended: the protocol connector dropped it for the v1 adapter, or the
    /// agent is gone.
    pub(crate) fn ended(acp: &ConnectionTo<agent_client_protocol::Agent>) -> bool {
        acp.is_incoming_closed() || acp.termination().is_some()
    }

    /// `initialize` failed: another protocol version (`-32022`, or an answer the SDK refuses), or
    /// the agent's error.
    fn initialize_error(&self, error: &agent_client_protocol::Error) -> Error {
        let detail = error.data.as_ref().map_or_default(ToString::to_string);
        if i32::from(error.code) == -32022 || detail.contains("protocol version") {
            AgentFailure::UnsupportedVersion {
                version: crate::v1::answered_version(&detail),
            }
            .into()
        } else {
            self.error(error, None)
        }
    }

    /// Signs in with `method` (`auth/login`), which the agent runs itself.
    pub(crate) async fn authenticate(&self, method: &str) -> Result<()> {
        self.request(LoginAuthRequest::new(method.to_owned()), None).await?;
        Ok(())
    }

    /// Signs out (`auth/logout`).
    pub(crate) async fn logout(&self) -> Result<()> {
        self.request(LogoutAuthRequest::new(), None).await?;
        Ok(())
    }

    /// The agent's sign-in state and accounts (`auth/status`).
    pub(crate) async fn sign_in_status(&self) -> Result<SignInStatus> {
        let status = self.request(AuthStatusRequest::new(), None).await?;
        Ok(sign_in_status(&status.state, status.accounts))
    }

    /// The agent's LLM providers (`providers/list`), in its order.
    pub(crate) async fn list_providers(&self) -> Result<Vec<AgentProvider>> {
        let listed = self.request(ListProvidersRequest::new(), None).await?;
        Ok(listed.providers.into_iter().map(provider).collect())
    }

    /// Sets a provider (`providers/set`): its form, base URL and whole header map. Any error the
    /// agent answers (`-32000` too) is [`AgentFailure::ProviderRefused`], every header's value
    /// taken out of what it said.
    pub(crate) async fn set_provider(&self, setting: &ProviderSetting) -> Result<()> {
        let headers: IndexMap<String, String> = setting
            .headers
            .iter()
            .map(|(name, value)| (name.clone(), value.expose().to_owned()))
            .collect();
        let request = SetProviderRequest::new(
            setting.provider.as_str(),
            llm_protocol(&setting.form),
            setting.base_url.as_str(),
        )
        .headers(headers);
        // Whatever the agent answers (a sign-in it requires too), the provider is refused, with its
        // reason.
        match self.acp.send_request(request).block_task().await {
            Ok(_) => Ok(()),
            Err(_) if Self::ended(&self.acp) => Err(Error::Stopped),
            Err(error) => Err(AgentFailure::ProviderRefused {
                provider: setting.provider.clone(),
                code: Some(i32::from(error.code).into()),
                message: without_header_values(&error.to_string(), setting),
            }
            .into()),
        }
    }

    /// Opens a session in `folder`, with these directories and this system prompt when given. Its
    /// config options and commands are told before the agent's next message is read; empty, only
    /// to replace what the agent told before answering.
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
            requests.root(&session);
            let told = requests.config_options(&session).is_some();
            if told || !answer.config_options.is_empty() {
                requests.emit(Event {
                    session: Some(session.clone()),
                    update: Update::ConfigOptions(update::config_options(answer.config_options)),
                });
            }
            if !answer.available_commands.is_empty() {
                requests.emit(Event {
                    session: Some(session.clone()),
                    update: Update::Commands(update::commands(answer.available_commands)),
                });
            }
            session
        })
        .await
    }

    /// Resumes `session` in `folder` (`session/resume`, no replay), with these directories and
    /// this system prompt when given. Its config options and commands replace the ones told.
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
            requests.emit(Event {
                session: Some(about.clone()),
                update: Update::ConfigOptions(update::config_options(answer.config_options)),
            });
            requests.emit(Event {
                session: Some(about),
                update: Update::Commands(update::commands(answer.available_commands)),
            });
        })
        .await
    }

    /// One page of the agent's sessions (`session/list`), as v1's.
    pub(crate) async fn list_sessions(
        &self,
        cwd: Option<&Path>,
        cursor: Option<String>,
    ) -> Result<(Vec<AgentSession>, Option<String>)> {
        let mut request = ListSessionsRequest::new();
        if let Some(cwd) = cwd {
            request = request.cwd(cwd.to_path_buf());
        }
        if let Some(cursor) = cursor {
            request = request.cursor(cursor);
        }
        let page = self.request(request, None).await?;
        let sessions = page
            .sessions
            .into_iter()
            .map(|info| AgentSession {
                id: SessionId(info.session_id.0.to_string()),
                folder: info.cwd.into_inner(),
                additional_directories: info
                    .additional_directories
                    .into_iter()
                    .map(|directory| directory.into_inner())
                    .collect(),
                title: info.title,
                updated_at: info.updated_at.as_deref().and_then(Timestamp::parse),
                stored: None,
            })
            .collect();
        Ok((sessions, page.next_cursor.map(|cursor| cursor.0.to_string())))
    }

    pub(crate) async fn delete_session(&self, session: &SessionId) -> Result<()> {
        self.turns.forget(session);
        self.request(DeleteSessionRequest::new(wire_session(session)), Some(session))
            .await?;
        Ok(())
    }

    /// Sets config option `id` of `session` (`type` `id` or `boolean`); resolves with all of them,
    /// told before the agent's next message is read.
    pub(crate) async fn set_config_option(
        &self,
        session: &SessionId,
        id: &str,
        value: ConfigValue,
    ) -> Result<Vec<ConfigOption>> {
        let value = match value {
            ConfigValue::Id(id) => SessionConfigOptionValue::id(id),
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

    /// `prompt` for `session`, ready to send, when the agent takes it all: nothing is sent yet.
    pub(crate) fn prompt_request(&self, session: &SessionId, prompt: &[PromptContent]) -> Result<Prompt> {
        Ok(Prompt(PromptRequest::new(
            wire_session(session),
            prompt_blocks(self.prompt, prompt)?,
        )))
    }

    /// Sends `prompt`; resolves when its turn ends: the agent's first `idle` once it told the work
    /// started or answered the prompt. `error` is the agent's failure; a prompt not inserted is
    /// its error answer. A turn whose session is closed or deleted ends cancelled; one whose
    /// connection ends (the agent crashed or stopped) is [`Error::Stopped`].
    pub(crate) async fn prompt(&self, session: &SessionId, prompt: Prompt) -> Result<StopReason> {
        let (number, ended) = self.turns.sent(session);
        let (turns, requests, about) = (Arc::clone(&self.turns), Arc::clone(&self.requests), session.clone());
        let sent = self
            .acp
            .prepare_request(prompt.0)
            .on_receiving_result(async move |result| {
                let answer = result.map(|answer| answer.message_id.0.to_string());
                turns.answered(&requests, &about, number, answer);
                Ok(())
            });
        if let Err(error) = sent {
            self.turns.answered(&self.requests, session, number, Err(error.clone()));
            return Err(self.error(&error, Some(session)));
        }
        match ended.await.map_err(|_| Error::Stopped)? {
            Ended::Idle(StopReason::Error, error) => Err(Error::Failure(match error {
                Some(error) if error.code == i64::from(i32::from(ErrorCode::AUTH_REQUIRED)) => {
                    AgentFailure::SignInRequired {
                        methods: self.sign_in.clone(),
                    }
                }
                Some(error) => AgentFailure::Other {
                    code: Some(error.code),
                    message: error.message,
                },
                None => AgentFailure::Other {
                    code: None,
                    message: "the turn failed".to_owned(),
                },
            })),
            Ended::Idle(stop_reason, _) => Ok(stop_reason),
            Ended::Refused(error) => Err(self.error(&error, Some(session))),
            Ended::Closed => Ok(StopReason::Cancelled),
        }
    }

    pub(crate) fn cancel(&self, session: &SessionId) -> Result<()> {
        self.acp
            .send_notification(CancelSessionNotification::new(wire_session(session)))
            .map_err(|error| self.error(&error, Some(session)))
    }

    /// Cancels tool call `id` of `session` on its own (`tool_call/cancel`): resolves once the
    /// agent accepted it; its final status says when it stopped.
    pub(crate) async fn cancel_tool_call(&self, session: &SessionId, id: &str) -> Result<()> {
        self.request(
            CancelToolCallRequest::new(wire_session(session), id.to_owned()),
            Some(session),
        )
        .await?;
        Ok(())
    }

    /// Stops terminal `id` of `session` (`terminal/cancel`): resolves once the agent accepted it;
    /// its exit status says when it stopped.
    pub(crate) async fn cancel_terminal(&self, session: &SessionId, id: &str) -> Result<()> {
        self.request(
            CancelTerminalRequest::new(wire_session(session), id.to_owned()),
            Some(session),
        )
        .await?;
        Ok(())
    }

    pub(crate) async fn close_session(&self, session: &SessionId) -> Result<()> {
        self.turns.forget(session);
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

    async fn request<R>(&self, request: R, session: Option<&SessionId>) -> Result<R::Response>
    where
        R: JsonRpcRequest,
    {
        self.acp
            .send_request(request)
            .block_task()
            .await
            .map_err(|error| self.error(&error, session))
    }

    /// Sends `request`; `then` takes the answer on the dispatch loop, before the agent's next
    /// message is read: what it tells is in wire order.
    async fn request_in_order<R, T>(
        &self,
        request: R,
        session: Option<&SessionId>,
        then: impl FnOnce(R::Response) -> T + Send + 'static,
    ) -> Result<T>
    where
        R: JsonRpcRequest,
        T: Send + 'static,
    {
        let (answered, answer) = oneshot::channel();
        self.acp
            .prepare_request(request)
            .on_receiving_result(async move |result| {
                let _ = answered.send(result.map(then));
                Ok(())
            })
            .map_err(|error| self.error(&error, session))?;
        let result = answer.await.map_err(|_| Error::Stopped)?;
        result.map_err(|error| self.error(&error, session))
    }

    /// An error from the SDK, for a request about `session` if any, as v1's.
    fn error(&self, error: &agent_client_protocol::Error, session: Option<&SessionId>) -> Error {
        if Self::ended(&self.acp) {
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

/// A prompt checked and ready to send.
pub(crate) struct Prompt(PromptRequest);

/// `initialize`: who the client is, and the only client capability this crate handles beyond v2's
/// baseline (plans, sub-agents, notices, compactions, boolean config options need none): question
/// forms. No URL questions, no terminal sign-in.
pub(crate) fn initialize() -> InitializeRequest {
    InitializeRequest::new(
        ProtocolVersion::V2,
        Implementation::new("gargouille", env!("CARGO_PKG_VERSION")).title("Gargouille"),
    )
    .capabilities(
        ClientCapabilities::new().elicitation(ElicitationCapabilities::new().form(ElicitationFormCapabilities::new())),
    )
}

/// What the agent said about itself, as the model's: listing, resuming and closing come with
/// `session`; signing out with any sign-in method.
fn report(initialized: InitializeResponse) -> AgentReport {
    let session = initialized.capabilities.session;
    let prompt = session.as_ref().and_then(|session| session.prompt.as_ref());
    let sign_in: Vec<SignInMethod> = initialized.auth_methods.into_iter().map(sign_in_method).collect();
    AgentReport {
        info: Some(AgentInfo {
            name: initialized.info.name,
            title: initialized.info.title,
            version: initialized.info.version,
        }),
        protocol_version: initialized.protocol_version.as_u16(),
        prompt: PromptSupport {
            image: prompt.is_some_and(|prompt| prompt.image.is_some()),
            audio: prompt.is_some_and(|prompt| prompt.audio.is_some()),
            embedded_context: prompt.is_some_and(|prompt| prompt.embedded_context.is_some()),
        },
        sessions: SessionSupport {
            load: false,
            resume: session.is_some(),
            list: session.is_some(),
            close: session.is_some(),
            delete: session.as_ref().is_some_and(|session| session.delete.is_some()),
            system_prompt: session.as_ref().is_some_and(|session| session.system_prompt.is_some()),
            additional_directories: session
                .as_ref()
                .is_some_and(|session| session.additional_directories.is_some()),
        },
        sign_out: !sign_in.is_empty(),
        sign_in,
        sign_in_status: None,
        providers: None,
    }
}

fn sign_in_method(method: AuthMethod) -> SignInMethod {
    match method {
        AuthMethod::Agent(agent) => SignInMethod {
            id: agent.method_id.0.to_string(),
            name: agent.name,
            description: agent.description,
            kind: SignInKind::Agent,
        },
        AuthMethod::Terminal(terminal) => {
            let mut env: Vec<(String, String)> = Vec::new();
            // The last of a name wins.
            for variable in terminal.env {
                env.retain(|(name, _)| *name != variable.name);
                env.push((variable.name, variable.value));
            }
            env.sort();
            SignInMethod {
                id: terminal.method_id.0.to_string(),
                name: terminal.name,
                description: terminal.description,
                kind: SignInKind::Terminal {
                    args: terminal.args,
                    env,
                },
            }
        }
        other => {
            let json = serde_json::to_value(&other).unwrap_or_default();
            let field = |key: &str| json.get(key).and_then(serde_json::Value::as_str).map(str::to_owned);
            SignInMethod {
                id: field("methodId").unwrap_or_default(),
                name: field("name").unwrap_or_default(),
                description: field("description"),
                kind: SignInKind::Other,
            }
        }
    }
}

/// A sign-in state and accounts, as the model's: a state this version does not know (of a later
/// version, or the agent's own `_…`) is unknown.
fn sign_in_status(state: &AuthState, accounts: Vec<AuthAccount>) -> SignInStatus {
    let state = serde_json::to_value(state).unwrap_or_default();
    SignInStatus {
        state: SignInState::from_acp(state.as_str().unwrap_or_default()),
        accounts: accounts
            .into_iter()
            .map(|account| Account {
                label: account.label,
                description: account.description,
                name: account.name,
                email: account.email,
                organisation: account.organization,
                active: account.active,
            })
            .collect(),
    }
}

/// A provider, as the model's: the agent's own forms (`_…`) left out of those it takes; its
/// current one kept as it is, for display.
fn provider(info: ProviderInfo) -> AgentProvider {
    AgentProvider {
        id: info.provider_id.0.to_string(),
        forms: info
            .supported
            .iter()
            .filter_map(|form| ProviderForm::from_acp(&protocol_name(form)))
            .collect(),
        required: info.required,
        current: info.current.map(|current| {
            let name = protocol_name(&current.api_type);
            ProviderRoute {
                form: ProviderForm::from_acp(&name).unwrap_or(ProviderForm::Other(name)),
                base_url: current.base_url,
            }
        }),
    }
}

/// How ACP names `protocol`.
fn protocol_name(protocol: &LlmProtocol) -> String {
    match serde_json::to_value(protocol) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

fn llm_protocol(form: &ProviderForm) -> LlmProtocol {
    match form {
        ProviderForm::Anthropic => LlmProtocol::Anthropic,
        ProviderForm::OpenAi => LlmProtocol::OpenAi,
        ProviderForm::Azure => LlmProtocol::Azure,
        ProviderForm::Vertex => LlmProtocol::Vertex,
        ProviderForm::Bedrock => LlmProtocol::Bedrock,
        ProviderForm::Other(other) => LlmProtocol::Other(other.clone()),
    }
}

/// `message` with every header value of `setting` taken out, an agent may repeat what it was
/// sent: each value, and the credential after its scheme (`Bearer <token>`, any scheme, any
/// case), as sent and as JSON writes them; and what is left of one where the message was cut (a
/// prefix of three characters or more, at the end), as `gargouille_source::http::redact` does.
fn without_header_values(message: &str, setting: &ProviderSetting) -> String {
    let mut secrets: Vec<String> = Vec::new();
    for (_, value) in &setting.headers {
        let value = value.expose().trim();
        let credential = value
            .split_once(char::is_whitespace)
            .filter(|(scheme, _)| !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
            .map(|(_, credential)| credential.trim());
        for secret in std::iter::once(value).chain(credential) {
            let quoted = serde_json::to_string(secret).unwrap_or_default();
            let escaped = quoted.get(1..quoted.len().saturating_sub(1)).unwrap_or_default();
            for written in [secret, escaped] {
                if !written.is_empty() && !secrets.iter().any(|known| known == written) {
                    secrets.push(written.to_owned());
                }
            }
        }
    }
    // The longest first: a value holds its credential.
    secrets.sort_by_key(|secret| std::cmp::Reverse(secret.len()));
    let mut message = message.to_owned();
    for secret in &secrets {
        message = message.replace(secret.as_str(), "…");
    }
    for secret in &secrets {
        message = without_cut_secret(message, secret);
    }
    message
}

/// `text` without what is left of `secret` where `text` was cut: its longest prefix of three
/// characters or more at the end.
fn without_cut_secret(mut text: String, secret: &str) -> String {
    let cut = secret
        .char_indices()
        .map(|(at, c)| at + c.len_utf8())
        .rev()
        .filter(|&len| secret[..len].chars().count() >= 3)
        .find(|&len| text.ends_with(&secret[..len]));
    if let Some(len) = cut {
        text.truncate(text.len() - len);
        text.push('…');
    }
    text
}

/// A system prompt: `append`, one text block (never empty: the caller checks).
fn system_prompt(text: &str) -> SystemPrompt {
    SystemPrompt::new(vec![ContentBlock::Text(TextContent::new(text.to_owned()))])
}

fn wire_session(session: &SessionId) -> agent_client_protocol::v2::schema::SessionId {
    agent_client_protocol::v2::schema::SessionId::new(session.0.as_str())
}

/// `elicitation/create`, read here rather than by the SDK, as over v1.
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
    /// What it tells, in order (a state is told with its background list before it); nothing
    /// without a session.
    fn events(self) -> Vec<Event> {
        let Some(session) = self.0.get("sessionId").and_then(serde_json::Value::as_str) else {
            return Vec::new();
        };
        let session = SessionId(session.to_owned());
        match serde_json::from_value::<UpdateSessionNotification>(self.0) {
            Ok(notification) => update::events(&session, notification.update),
            Err(_) => vec![Event {
                session: Some(session),
                update: Update::Other,
            }],
        }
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

#[cfg(test)]
mod tests {
    use gargouille_model::agent::{HeaderValue, ProviderForm, ProviderSetting};

    use super::without_header_values;

    fn setting(headers: &[(&str, &str)]) -> ProviderSetting {
        ProviderSetting {
            provider: "main".into(),
            form: ProviderForm::OpenAi,
            base_url: "https://gateway.example.com".into(),
            headers: headers
                .iter()
                .map(|(name, value)| ((*name).to_owned(), HeaderValue::new(*value)))
                .collect(),
        }
    }

    #[test]
    fn a_token_echoed_without_its_scheme_is_taken_out() {
        for scheme in ["Bearer", "bearer", "BASIC", "Token"] {
            let setting = setting(&[("Authorization", &format!("{scheme} sk-live-abcdef123456"))]);

            let message = without_header_values(
                "401 Incorrect API key provided: sk-live-abcdef123456. See your account.",
                &setting,
            );

            assert!(!message.contains("abcdef"), "{message}");
            assert!(message.contains("Incorrect API key provided"), "{message}");
        }
    }

    #[test]
    fn a_value_cut_at_the_end_of_the_message_is_taken_out() {
        let setting = setting(&[
            ("x-api-key", "sk-ant-abcdef123456"),
            ("Authorization", "Bearer tok-987654321"),
        ]);

        for message in ["gateway said: invalid key sk-ant-abcd", "gateway said: tok-98765"] {
            let redacted = without_header_values(message, &setting);
            assert_eq!(redacted, format!("{}…", &message[..=message.rfind(' ').unwrap()]));
        }
    }

    #[test]
    fn a_value_as_json_writes_it_is_taken_out() {
        let setting = setting(&[("Authorization", r#"Bearer ab"cd\ef12345"#)]);

        let message = without_header_values(
            r#"{"error": "bad header \"Bearer ab\"cd\\ef12345\"", "token": "ab\"cd\\ef12345", "end": 1}"#,
            &setting,
        );

        assert!(!message.contains("cd"), "{message}");
        assert!(message.contains(r#""end": 1"#), "{message}");
    }
}
