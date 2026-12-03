//! The fake agent, built with the same SDK as the client; the tests also run it in-process.
//!
//! Its answer depends on the prompt:
//! - `wait`: nothing until the turn is cancelled, then says `late` and ends `Cancelled`;
//! - `permission`: asks to edit a file (with its locations, a text and a diff; one option of each
//!   kind), then says the outcome (`cancelled` or `selected <id>`);
//! - `permission-wait`: asks a permission and a question (when the client advertised forms) at
//!   once, waits for the turn to be cancelled, then says both answers
//!   (`permission cancelled, question cancel`) and ends `Cancelled`;
//! - `permission-late`: waits for the turn to be cancelled, then asks a permission, says the
//!   outcome and ends `Cancelled`: a request already sent when the cancel arrives;
//! - `withdraw`: asks a permission, withdraws it (`$/cancel_request`), then says the outcome;
//! - `pid`: says its process id;
//! - `spawn`: starts itself as a child that sleeps (`fake-agent sleep`), says the child's id;
//! - `client`: says the client's name, version and title, then its capabilities as JSON;
//! - `fail`: answers the prompt with an error;
//! - `crash`: writes 50 lines to its standard error and exits with status 3, as a process only
//!   ([`Options::exits`]); answers with an error otherwise;
//! - `future`: sends an update of a kind no version of ACP has, then says `still here`;
//! - `question`: asks a form with a field of every kind ([`question_schema`]) when the client
//!   advertised forms, then says the answer (`accepted {…}`, `declined`, `cancelled`);
//!   `no questions` otherwise;
//! - `request-question`: the same, scoped to the prompt request instead of the session;
//! - `url-question`: asks a question in URL mode, which no client here advertises, then says how
//!   it was answered (`refused -32602`);
//! - `early-answer`: says how the last question asked outside a turn was answered
//!   ([`AtInitialize::Ask`], [`Options::ask_at_new_session`]), `not answered` until it is;
//! - `plans`: a checklist `plan-1`, a Markdown `plan-2`, `plan-1` emptied, `plan-2` removed, and
//!   a plan it never sent removed;
//! - `config-update`: changes the model to `smart` itself and tells every option
//!   (`config_option_update`), with one of a type no version has;
//! - `commands`: offers `/echo` (with an input hint) and `/review`, then only `/echo`;
//! - `/echo <text>`: says `text`; `/review`: says `reviewed`;
//! - `usage`: tells its usage with a cost, then without;
//! - `notice`: one notice of each severity, and one of its own (`_fake`), when the client
//!   advertised notices; `no notice` otherwise;
//! - `compaction`: compaction `cmp-1` started, two summary chunks, then completed; `cmp-2` of a
//!   status of its own (`_paused`) with an error, then cancelled with its summary and error
//!   cleared; a chunk of `cmp-3`, never started; when the client advertised compaction, `no
//!   compaction` otherwise;
//! - `info`: the session's title and last activity, then the title cleared (the time unchanged);
//! - `tools-wait`: tool calls `tool-1` in progress, `tool-2` pending and `tool-3` completed, waits
//!   for the turn to be cancelled, then completes `tool-1` and ends `Cancelled`;
//! - `tools-left`: tool call `tool-1` in progress, never ended, then `EndTurn`;
//! - `tools-late`: tool call `tool-1` in progress, waits for the turn to be cancelled, then tells
//!   it in progress again (late) and ends `Cancelled`;
//! - anything else: `Hello, ` and `world` (one message), a plan, a tool call started then
//!   completed, the plan again with its step done, `EndTurn`. The plan is a `plan_update` when the
//!   client advertised `plan`, a v1 `plan` otherwise.
//!
//! A prompt or a close for a session it did not open is answered `-32002`. With
//! [`Options::sign_in`], it advertises two sign-in methods, `fake-login` (the agent's) and
//! `fake-terminal` (run in a terminal), and answers `session/new` with `-32000` until signed in;
//! signing in (with either method: the client must not send the terminal one) writes the file,
//! so the next process is signed in too. With [`Options::logout`], it advertises `logout`, which
//! removes the file. [`Options::at_initialize`] can ask a question scoped to the `initialize`
//! request before answering it, or then fail it; [`Options::ask_at_new_session`] asks one about
//! the new session as it answers `session/new`. With [`Options::session_config`], a session has
//! config options ([`FakeConfig`]): a grouped `model`, an `effort` whose values depend on the
//! model, and a boolean `fast`; `session/set_config_option` changes them. [`Options::at_config`]
//! can change the model right after answering `session/new` or `session/set_config_option`, or
//! crash at `session/set_config_option`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::Error as SchemaError;
use agent_client_protocol::v1::schema::{
    AgentAuthCapabilities, AgentCapabilities, AuthMethod, AuthMethodAgent, AuthMethodTerminal, AuthenticateRequest,
    AuthenticateResponse, AvailableCommand, AvailableCommandInput, AvailableCommandsUpdate, CancelNotification,
    CloseSessionRequest, CloseSessionResponse, CompactionStatus, CompactionSummaryChunk, CompactionUpdate,
    ContentBlock, ContentChunk, Cost, Diff, Implementation, InitializeRequest, InitializeResponse, LogoutCapabilities,
    LogoutRequest, LogoutResponse, MessageId, NewSessionRequest, NewSessionResponse, Notice, NoticeSeverity,
    PermissionOption, PermissionOptionKind, Plan, PlanEntry, PlanEntryPriority, PlanEntryStatus, PlanRemoved,
    PlanUpdate, PlanUpdateContent, PromptRequest, PromptResponse, RequestPermissionOutcome, RequestPermissionRequest,
    SessionCapabilities, SessionCloseCapabilities, SessionConfigOption, SessionConfigOptionCategory,
    SessionConfigOptionValue, SessionConfigSelectGroup, SessionConfigSelectOption, SessionId, SessionInfoUpdate,
    SessionNotification, SessionUpdate, SetSessionConfigOptionRequest, SetSessionConfigOptionResponse, StopReason,
    ToolCall, ToolCallContent, ToolCallLocation, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields, ToolKind,
    UnstructuredCommandInput, UsageUpdate,
};
use agent_client_protocol::{ByteStreams, Client, UntypedMessage};
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

/// How the fake agent behaves beyond its prompts.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// When set, it advertises `session/close` and records the sessions it closed here.
    pub closed: Option<Arc<Mutex<Vec<String>>>>,
    /// When set, a session needs signing in, which writes this file (`--sign-in <file>`).
    pub sign_in: Option<PathBuf>,
    /// It advertises `logout`, which removes the sign-in file (`--logout`).
    pub logout: bool,
    /// It runs as a process: `crash` exits it.
    pub exits: bool,
    /// What it does at `initialize` besides answering it.
    pub at_initialize: AtInitialize,
    /// It asks a question about a new session as it answers `session/new`, before any prompt
    /// (`--ask-at-new-session`): just before the answer, so the client always reads the question
    /// before it knows the session, as it may when the question follows the answer.
    pub ask_at_new_session: bool,
    /// The config options a new session starts with, if any (`--config-options`: the default
    /// ones).
    pub session_config: Option<FakeConfig>,
    /// What it does at `session/new` and `session/set_config_option` besides answering them.
    pub at_config: AtConfig,
}

/// What the fake agent does at `session/new` and `session/set_config_option` besides answering
/// them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AtConfig {
    /// Nothing.
    #[default]
    Answer,
    /// It changes the model itself right after answering ([`FakeConfig::changed_by_the_agent`])
    /// (`--update-after-config`).
    AnswerThenUpdate,
    /// It exits with status 3 at `session/set_config_option` instead, as a process only
    /// ([`Options::exits`]); answers with an error otherwise (`--crash-on-set-config`).
    Crash,
}

/// What the fake agent does at `initialize` besides answering it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AtInitialize {
    /// Nothing.
    #[default]
    Answer,
    /// It asks a question scoped to `initialize` first (`--ask-at-initialize`).
    Ask,
    /// It asks the question, then fails `initialize` (`--fail-initialize`).
    AskThenFail,
}

/// The sign-in method the agent runs itself.
pub const SIGN_IN_AGENT: &str = "fake-login";
/// The sign-in method run in a terminal.
pub const SIGN_IN_TERMINAL: &str = "fake-terminal";

/// Answers the client writing to `reader` and reading from `writer` until it hangs up.
pub async fn serve<R, W>(reader: R, writer: W, options: Options) -> agent_client_protocol::Result<()>
where
    R: AsyncRead + Send + 'static,
    W: AsyncWrite + Send + 'static,
{
    let opened = Arc::new(Opened::new(options.session_config, options.at_config, options.exits));
    let (on_new, on_close, on_config) = (Arc::clone(&opened), Arc::clone(&opened), Arc::clone(&opened));
    let sign_in = options.sign_in;
    let (on_new_sign_in, on_authenticate, on_logout) = (sign_in.clone(), sign_in.clone(), sign_in.clone());
    let (logout, exits) = (options.logout, options.exits);
    let (cancelled, on_cancel) = shared(Notify::new());
    let (client, on_initialize) = shared(Mutex::new(None::<InitializeRequest>));
    let (can_close, closed) = (options.closed.is_some(), options.closed);
    let (at_initialize, ask_at_new_session) = (options.at_initialize, options.ask_at_new_session);
    let early_answer = Arc::new(Mutex::new(None::<String>));
    let (on_initialize_answer, on_new_answer) = (Arc::clone(&early_answer), Arc::clone(&early_answer));
    agent_client_protocol::Agent
        .v1()
        .name("fake-agent")
        .on_receive_request(
            async move |request: InitializeRequest, responder, cx: ConnectionTo<Client>| {
                if at_initialize != AtInitialize::Answer {
                    let id = serde_json::to_value(responder.raw_id()).unwrap_or_default();
                    ask_early(&cx, &json!({ "requestId": id }), Arc::clone(&on_initialize_answer))?;
                }
                if at_initialize == AtInitialize::AskThenFail {
                    return responder.respond_with_error(agent_client_protocol::Error::internal_error());
                }
                let response = initialized(request.protocol_version, can_close, sign_in.is_some(), logout);
                *on_initialize.lock().unwrap_or_else(PoisonError::into_inner) = Some(request);
                responder.respond(response)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: NewSessionRequest, responder, cx: ConnectionTo<Client>| {
                if on_new_sign_in.as_ref().is_some_and(|file| !file.exists()) {
                    return responder.respond_with_error(agent_client_protocol::Error::auth_required());
                }
                let (session, options) = on_new.open();
                if ask_at_new_session {
                    ask_early(&cx, &json!({ "sessionId": session }), Arc::clone(&on_new_answer))?;
                }
                responder.respond(NewSessionResponse::new(session.clone()).config_options(options))?;
                on_new.answered(&cx, &session)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: SetSessionConfigOptionRequest, responder, cx: ConnectionTo<Client>| {
                responder.respond_with_result(on_config.set_config(&request))?;
                on_config.answered(&cx, &request.session_id.0)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: AuthenticateRequest, responder, _cx| {
                responder.respond_with_result(authenticate(on_authenticate.as_deref(), &request.method_id.0))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: LogoutRequest, responder, _cx| {
                responder.respond_with_result(log_out(on_logout.as_deref(), logout))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: CloseSessionRequest, responder, _cx| {
                responder.respond_with_result(close_session(&on_close, closed.as_deref(), request.session_id))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |_cancel: CancelNotification, _cx| {
                on_cancel.notify_one();
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: PromptRequest, responder, cx: ConnectionTo<Client>| {
                // Answered from a task: the dispatch loop stays free for a cancel or a permission.
                if !opened.has(&request.session_id.0) {
                    return responder.respond_with_error(SchemaError::session_not_found(request.session_id).into());
                }
                let asked = Asked {
                    cancelled: Arc::clone(&cancelled),
                    client: lock(&client).clone(),
                    prompt_id: serde_json::to_value(responder.raw_id()).unwrap_or_default(),
                    early_answer: lock(&early_answer).clone(),
                    opened: Arc::clone(&opened),
                };
                cx.clone().spawn(async move {
                    match turn(&cx, request, &asked, exits).await? {
                        Some(stop) => responder.respond(PromptResponse::new(stop)),
                        None => responder.respond_with_error(agent_client_protocol::Error::internal_error()),
                    }
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_to(ByteStreams::new(writer.compat_write(), reader.compat()))
        .await
}

/// Asks a question scoped by `scope` outside a turn, without waiting: its answer goes to
/// `answered`.
fn ask_early(
    cx: &ConnectionTo<Client>,
    scope: &serde_json::Value,
    answered: Arc<Mutex<Option<String>>>,
) -> agent_client_protocol::Result<()> {
    let question = cx.send_request(elicitation(
        scope,
        &json!({ "properties": { "name": { "type": "string" } } }),
    ));
    cx.spawn(async move {
        let said = match question.block_task().await {
            Ok(answer) => action_said(&answer),
            Err(error) => format!("error {}", i32::from(error.code)),
        };
        *answered.lock().unwrap_or_else(PoisonError::into_inner) = Some(said);
        Ok(())
    })
}

/// Signs out by removing `file`, when `advertised`.
fn log_out(file: Option<&std::path::Path>, advertised: bool) -> agent_client_protocol::Result<LogoutResponse> {
    match file {
        Some(file) if advertised => {
            let _ = std::fs::remove_file(file);
            Ok(LogoutResponse::new())
        }
        _ => Err(agent_client_protocol::Error::method_not_found()),
    }
}

/// Closes session `id`, recording it in `closed` if any.
fn close_session(
    opened: &Opened,
    closed: Option<&Mutex<Vec<String>>>,
    id: SessionId,
) -> agent_client_protocol::Result<CloseSessionResponse> {
    if !opened.close(&id.0) {
        return Err(SchemaError::session_not_found(id).into());
    }
    if let Some(closed) = closed {
        closed
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(id.0.to_string());
    }
    Ok(CloseSessionResponse::new())
}

/// The sessions it opened, with their config options.
struct Opened {
    next: AtomicU32,
    ids: Mutex<HashMap<String, Option<FakeConfig>>>,
    /// The config options a new session starts with.
    start: Option<FakeConfig>,
    at_config: AtConfig,
    /// It runs as a process ([`Options::exits`]).
    exits: bool,
}

impl Opened {
    fn new(start: Option<FakeConfig>, at_config: AtConfig, exits: bool) -> Self {
        Self {
            next: AtomicU32::new(0),
            ids: Mutex::default(),
            start,
            at_config,
            exits,
        }
    }

    /// A new session: its id, and its config options if it has some.
    fn open(&self) -> (String, Option<Vec<SessionConfigOption>>) {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let id = format!("fake-{}-{number}", std::process::id());
        lock(&self.ids).insert(id.clone(), self.start.clone());
        (id, self.start.as_ref().map(FakeConfig::options))
    }

    fn has(&self, id: &str) -> bool {
        lock(&self.ids).contains_key(id)
    }

    fn close(&self, id: &str) -> bool {
        lock(&self.ids).remove(id).is_some()
    }

    /// `session/set_config_option`: every option once set; `-32602` for an option or a value
    /// not offered.
    fn set_config(
        &self,
        request: &SetSessionConfigOptionRequest,
    ) -> agent_client_protocol::Result<SetSessionConfigOptionResponse> {
        if self.at_config == AtConfig::Crash {
            if self.exits {
                eprintln!("fake-agent: crashing at session/set_config_option");
                std::process::exit(3);
            }
            return Err(agent_client_protocol::Error::internal_error());
        }
        let mut ids = lock(&self.ids);
        let Some(Some(config)) = ids.get_mut(&*request.session_id.0) else {
            return Err(SchemaError::session_not_found(request.session_id.clone()).into());
        };
        config
            .set(&request.config_id.0, &request.value)
            .map_err(|()| agent_client_protocol::Error::invalid_params())?;
        Ok(SetSessionConfigOptionResponse::new(config.options()))
    }

    /// `session/new` or `session/set_config_option` about `session` was answered: with
    /// [`AtConfig::AnswerThenUpdate`], the agent changes its model right after.
    fn answered(&self, cx: &ConnectionTo<Client>, session: &str) -> agent_client_protocol::Result<()> {
        if self.at_config == AtConfig::AnswerThenUpdate {
            self.tell_changed(cx, session)?;
        }
        Ok(())
    }

    /// The agent changes `session`'s model itself ([`FakeConfig::changed_by_the_agent`]) and tells
    /// it.
    fn tell_changed(&self, cx: &ConnectionTo<Client>, session: &str) -> agent_client_protocol::Result<()> {
        let update = self.changed_by_the_agent(session);
        cx.send_notification(UntypedMessage::new("session/update", update)?)
    }

    /// The agent changes `session`'s model itself: the `session/update` telling it.
    fn changed_by_the_agent(&self, session: &str) -> serde_json::Value {
        let mut ids = lock(&self.ids);
        let options = ids
            .get_mut(session)
            .map(|config| config.get_or_insert_with(FakeConfig::default))
            .map_or_default(FakeConfig::changed_by_the_agent);
        json!({
            "sessionId": session,
            "update": { "sessionUpdate": "config_option_update", "configOptions": options },
        })
    }
}

/// Signs in with `method`, either of the two, by writing `file`.
fn authenticate(file: Option<&std::path::Path>, method: &str) -> agent_client_protocol::Result<AuthenticateResponse> {
    match file {
        Some(file) if [SIGN_IN_AGENT, SIGN_IN_TERMINAL].contains(&method) => {
            std::fs::write(file, method).map_err(|error| internal(&error))?;
            Ok(AuthenticateResponse::new())
        }
        _ => Err(agent_client_protocol::Error::invalid_params()),
    }
}

/// The answer to `initialize`: what it can do, how to sign in.
fn initialized(version: ProtocolVersion, can_close: bool, sign_in: bool, logout: bool) -> InitializeResponse {
    let mut session = SessionCapabilities::new();
    if can_close {
        session = session.close(SessionCloseCapabilities::new());
    }
    let mut auth = AgentAuthCapabilities::new();
    if logout {
        auth = auth.logout(LogoutCapabilities::new());
    }
    let methods = if sign_in {
        vec![
            AuthMethod::Agent(AuthMethodAgent::new(SIGN_IN_AGENT, "Fake login").description("In the agent")),
            AuthMethod::Terminal(
                AuthMethodTerminal::new(SIGN_IN_TERMINAL, "Fake terminal login")
                    .args(vec!["--login".to_owned()])
                    .env(HashMap::from([("FAKE_LOGIN".to_owned(), "1".to_owned())])),
            ),
        ]
    } else {
        Vec::new()
    };
    InitializeResponse::new(version)
        .agent_capabilities(AgentCapabilities::new().session_capabilities(session).auth(auth))
        .auth_methods(methods)
        .agent_info(Implementation::new("fake-agent", env!("CARGO_PKG_VERSION")).title("Fake agent"))
}

/// What a turn knows besides its prompt.
struct Asked {
    /// Notified by `session/cancel`.
    cancelled: Arc<Notify>,
    /// What the client sent at `initialize`.
    client: Option<InitializeRequest>,
    /// The prompt request's id, for a question scoped to it.
    prompt_id: serde_json::Value,
    /// How the last question asked outside a turn was answered.
    early_answer: Option<String>,
    /// The sessions, with their config options.
    opened: Arc<Opened>,
}

/// A turn: how it ends, `None` for an error.
async fn turn(
    cx: &ConnectionTo<Client>,
    request: PromptRequest,
    asked: &Asked,
    exits: bool,
) -> agent_client_protocol::Result<Option<StopReason>> {
    let (cancelled, client) = (&asked.cancelled, asked.client.as_ref());
    let session = request.session_id;
    let prompt = match request.prompt.first() {
        Some(ContentBlock::Text(text)) => text.text.clone(),
        _ => String::new(),
    };
    let say = |update: SessionUpdate| cx.send_notification(SessionNotification::new(session.clone(), update));
    match prompt.as_str() {
        "wait" => {
            cancelled.notified().await;
            say(message("late", "msg-late"))?;
            return Ok(Some(StopReason::Cancelled));
        }
        "crash" if exits => {
            say(message("going down", "msg-1"))?;
            for number in 1..=50 {
                eprintln!("fake-agent: stderr line {number}");
            }
            std::process::exit(3);
        }
        "fail" | "crash" => return Ok(None),
        "future" => {
            let update = serde_json::json!({
                "sessionId": session.0,
                "update": { "sessionUpdate": "from_the_future", "what": 42 },
            });
            cx.send_notification(UntypedMessage::new("session/update", update)?)?;
            say(message("still here", "msg-1"))?;
        }
        "permission" | "permission-wait" | "permission-late" | "withdraw" | "question" | "request-question"
        | "url-question" => {
            let (said, stop) = ask(cx, &session, &prompt, asked).await?;
            say(message(&said, "msg-1"))?;
            return Ok(Some(stop));
        }
        "plans" | "commands" | "usage" | "info" | "notice" | "compaction" => {
            for update in told(&prompt, client) {
                say(update)?;
            }
        }
        "/review" => say(message("reviewed", "msg-1"))?,
        echo if echo.starts_with("/echo ") => say(message(&echo["/echo ".len()..], "msg-1"))?,
        "config-update" => asked.opened.tell_changed(cx, &session.0)?,
        "tools-wait" => {
            for update in told(&prompt, client) {
                say(update)?;
            }
            cancelled.notified().await;
            say(completed("tool-1"))?;
            return Ok(Some(StopReason::Cancelled));
        }
        "tools-left" => say(running("tool-1"))?,
        "tools-late" => {
            say(running("tool-1"))?;
            cancelled.notified().await;
            say(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                "tool-1",
                ToolCallUpdateFields::new().status(ToolCallStatus::InProgress),
            )))?;
            return Ok(Some(StopReason::Cancelled));
        }
        "early-answer" => say(message(
            asked.early_answer.as_deref().unwrap_or("not answered"),
            "msg-1",
        ))?,
        "pid" => say(message(&std::process::id().to_string(), "msg-1"))?,
        "spawn" => {
            let mut child = std::process::Command::new(std::env::current_exe().map_err(|error| internal(&error))?)
                .arg("sleep")
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .map_err(|error| internal(&error))?;
            say(message(&child.id().to_string(), "msg-1"))?;
            // Reaped when it ends; it outlives this agent unless the client ends the whole tree.
            std::thread::spawn(move || child.wait());
        }
        "client" => say(message(&client_said(client), "msg-1"))?,
        _ => {
            let advertised = client.is_some_and(|client| client.client_capabilities.plan.is_some());
            say(message("Hello, ", "msg-1"))?;
            say(message("world", "msg-1"))?;
            say(plan(advertised, PlanEntryStatus::InProgress))?;
            say(SessionUpdate::ToolCall(
                ToolCall::new("call-1", "Read the issue")
                    .kind(ToolKind::Read)
                    .status(ToolCallStatus::InProgress),
            ))?;
            say(completed("call-1"))?;
            say(plan(advertised, PlanEntryStatus::Completed))?;
        }
    }
    Ok(Some(StopReason::EndTurn))
}

/// A turn asking the client something: what to say, how it ends.
async fn ask(
    cx: &ConnectionTo<Client>,
    session: &SessionId,
    prompt: &str,
    asked: &Asked,
) -> agent_client_protocol::Result<(String, StopReason)> {
    let said = match prompt {
        "permission" => {
            let outcome = cx.send_request(permission_request(session)).block_task().await?.outcome;
            outcome_said(&outcome)
        }
        "permission-wait" => {
            let permission = cx.send_request(permission_request(session));
            let question = forms(asked.client.as_ref()).then(|| {
                let scope = json!({ "sessionId": session.0 });
                cx.send_request(elicitation(
                    &scope,
                    &json!({ "properties": { "why": { "type": "string" } } }),
                ))
            });
            asked.cancelled.notified().await;
            let permission = outcome_said(&permission.block_task().await?.outcome);
            let question = match question {
                Some(question) => action_said(&question.block_task().await?),
                None => "not asked".to_owned(),
            };
            return Ok((
                format!("permission {permission}, question {question}"),
                StopReason::Cancelled,
            ));
        }
        "permission-late" => {
            asked.cancelled.notified().await;
            let outcome = cx.send_request(permission_request(session)).block_task().await?.outcome;
            return Ok((outcome_said(&outcome), StopReason::Cancelled));
        }
        "withdraw" => {
            let permission = cx.send_request(permission_request(session));
            permission.cancel()?;
            match permission.block_task().await {
                Ok(answer) => outcome_said(&answer.outcome),
                Err(error) => format!("error {}", i32::from(error.code)),
            }
        }
        "question" | "request-question" => {
            if forms(asked.client.as_ref()) {
                let scope = if prompt == "question" {
                    json!({ "sessionId": session.0 })
                } else {
                    json!({ "requestId": asked.prompt_id })
                };
                let answer = cx
                    .send_request(elicitation(&scope, &question_schema()))
                    .block_task()
                    .await?;
                action_said(&answer)
            } else {
                "no questions".to_owned()
            }
        }
        "url-question" => {
            let params = json!({
                "mode": "url",
                "sessionId": session.0,
                "elicitationId": "url-1",
                "url": "https://example.com/sign-in",
                "message": "Sign in",
            });
            match cx
                .send_request(UntypedMessage::new("elicitation/create", params)?)
                .block_task()
                .await
            {
                Ok(answer) => format!("answered {answer}"),
                Err(error) => format!("refused {}", i32::from(error.code)),
            }
        }
        _ => unreachable!("not a prompt asking something"),
    };
    Ok((said, StopReason::EndTurn))
}

/// Who the client said it is, then its capabilities as JSON.
fn client_said(client: Option<&InitializeRequest>) -> String {
    client.map_or_else(String::new, |client| {
        let info = client.client_info.as_ref();
        format!(
            "{} {} {}\n{}",
            info.map_or("", |info| info.name.as_str()),
            info.map_or("", |info| info.version.as_str()),
            info.and_then(|info| info.title.as_deref()).unwrap_or_default(),
            serde_json::to_string(&client.client_capabilities).unwrap_or_default(),
        )
    })
}

/// Tool call `id`, started.
fn running(id: &str) -> SessionUpdate {
    SessionUpdate::ToolCall(
        ToolCall::new(id.to_owned(), "Run the tests")
            .kind(ToolKind::Execute)
            .status(ToolCallStatus::InProgress),
    )
}

fn completed(id: &str) -> SessionUpdate {
    SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
        id.to_owned(),
        ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
    ))
}

/// What prompt `plans`, `commands`, `usage`, `info`, `notice`, `compaction` or `tools-wait` (before
/// the cancel) tells; a notice or a compaction only when `client` advertised them.
fn told(prompt: &str, client: Option<&InitializeRequest>) -> Vec<SessionUpdate> {
    let plan = |content| SessionUpdate::PlanUpdate(PlanUpdate::new(content));
    let compaction = SessionUpdate::CompactionUpdate;
    let chunk =
        |id, text| SessionUpdate::CompactionSummaryChunk(CompactionSummaryChunk::new(id, ContentBlock::from(text)));
    match prompt {
        "plans" => vec![
            plan(PlanUpdateContent::items(
                "plan-1",
                vec![PlanEntry::new(
                    "Read the issue",
                    PlanEntryPriority::High,
                    PlanEntryStatus::Pending,
                )],
            )),
            plan(PlanUpdateContent::markdown("plan-2", "# Plan\n\n1. Fix it\n")),
            plan(PlanUpdateContent::items("plan-1", Vec::new())),
            SessionUpdate::PlanRemoved(PlanRemoved::new("plan-2")),
            SessionUpdate::PlanRemoved(PlanRemoved::new("plan-never")),
        ],
        "commands" => {
            let echo = AvailableCommand::new("echo", "Say it again").input(AvailableCommandInput::Unstructured(
                UnstructuredCommandInput::new("what to say"),
            ));
            vec![
                SessionUpdate::AvailableCommandsUpdate(AvailableCommandsUpdate::new(vec![
                    echo.clone(),
                    AvailableCommand::new("review", "Review the changes"),
                ])),
                SessionUpdate::AvailableCommandsUpdate(AvailableCommandsUpdate::new(vec![echo])),
            ]
        }
        "usage" => vec![
            SessionUpdate::UsageUpdate(UsageUpdate::new(53_000, 200_000).cost(Cost::new(0.045, "USD"))),
            SessionUpdate::UsageUpdate(UsageUpdate::new(54_000, 200_000)),
        ],
        "info" => vec![
            SessionUpdate::SessionInfoUpdate(
                SessionInfoUpdate::new()
                    .title("Fix the tests")
                    .updated_at("2026-12-03T10:00:00Z"),
            ),
            SessionUpdate::SessionInfoUpdate(SessionInfoUpdate::new().title(None::<String>)),
        ],
        "notice" | "compaction" if !advertised(client, &format!("/session/{}", capability(prompt))) => {
            vec![message(&format!("no {prompt}"), "msg-1")]
        }
        "tools-wait" => [
            ("tool-1", ToolCallStatus::InProgress),
            ("tool-2", ToolCallStatus::Pending),
            ("tool-3", ToolCallStatus::Completed),
        ]
        .into_iter()
        .map(|(id, status)| {
            SessionUpdate::ToolCall(
                ToolCall::new(id, "Run the tests")
                    .kind(ToolKind::Execute)
                    .status(status),
            )
        })
        .collect(),
        "notice" => [
            NoticeSeverity::Info,
            NoticeSeverity::Warning,
            NoticeSeverity::Error,
            NoticeSeverity::Other("_fake".to_owned()),
        ]
        .into_iter()
        .map(|severity| {
            SessionUpdate::Notice(
                Notice::new(severity, "MCP server unavailable").description("Continuing without it.".to_owned()),
            )
        })
        .collect(),
        "compaction" => vec![
            compaction(CompactionUpdate::new("cmp-1", CompactionStatus::InProgress)),
            chunk("cmp-1", "## Kept\n"),
            chunk("cmp-1", "The plan."),
            compaction(CompactionUpdate::new("cmp-1", CompactionStatus::Completed)),
            compaction(
                CompactionUpdate::new("cmp-2", CompactionStatus::Other("_paused".to_owned()))
                    .summary(vec![ContentBlock::from("Partial")])
                    .error("Out of tokens"),
            ),
            compaction(
                CompactionUpdate::new("cmp-2", CompactionStatus::Cancelled)
                    .summary(Vec::new())
                    .error(None::<String>),
            ),
            chunk("cmp-3", "Orphan"),
        ],
        _ => Vec::new(),
    }
}

/// The client capability under `session` a prompt needs.
fn capability(prompt: &str) -> &str {
    if prompt == "notice" { "notices" } else { prompt }
}

/// Whether the client advertised the capability at `pointer` in its capabilities.
fn advertised(client: Option<&InitializeRequest>, pointer: &str) -> bool {
    client.is_some_and(|client| {
        serde_json::to_value(&client.client_capabilities)
            .ok()
            .and_then(|capabilities| capabilities.pointer(pointer).cloned())
            .is_some_and(|capability| !capability.is_null())
    })
}

/// A session's config options: `model` (grouped: `fast`, recommended; `smart`), `effort` (`low`
/// and `medium`, and `high` with `smart` only) and `fast` (a boolean).
#[derive(Debug, Clone)]
pub struct FakeConfig {
    model: String,
    effort: String,
    fast: bool,
}

impl Default for FakeConfig {
    fn default() -> Self {
        Self {
            model: "fast".to_owned(),
            effort: "low".to_owned(),
            fast: false,
        }
    }
}

impl FakeConfig {
    fn efforts(&self) -> &'static [&'static str] {
        if self.model == "smart" {
            &["low", "medium", "high"]
        } else {
            &["low", "medium"]
        }
    }

    /// Every option, in its order: model, effort, fast.
    fn options(&self) -> Vec<SessionConfigOption> {
        let model = SessionConfigOption::select(
            "model",
            "Model",
            self.model.clone(),
            vec![
                SessionConfigSelectGroup::new(
                    "recommended",
                    "Recommended",
                    vec![SessionConfigSelectOption::new("fast", "Fast").description("For everyday tasks".to_owned())],
                ),
                SessionConfigSelectGroup::new("more", "More", vec![SessionConfigSelectOption::new("smart", "Smart")]),
            ],
        )
        .category(SessionConfigOptionCategory::Model);
        let effort = SessionConfigOption::select(
            "effort",
            "Effort",
            self.effort.clone(),
            self.efforts()
                .iter()
                .map(|effort| SessionConfigSelectOption::new(*effort, effort.to_uppercase()))
                .collect::<Vec<_>>(),
        )
        .category(SessionConfigOptionCategory::ThoughtLevel);
        let fast = SessionConfigOption::boolean("fast", "Fast mode", self.fast)
            .description("Answers sooner".to_owned())
            .category(SessionConfigOptionCategory::Other("speed".to_owned()));
        vec![model, effort, fast]
    }

    /// The agent changes the model to `smart` itself: every option, as JSON, with one of a type no
    /// version has.
    fn changed_by_the_agent(&mut self) -> serde_json::Value {
        let _ = self.set("model", &SessionConfigOptionValue::value_id("smart"));
        let mut options = serde_json::to_value(self.options()).unwrap_or_default();
        if let Some(options) = options.as_array_mut() {
            options.push(json!({ "id": "dial", "name": "Dial", "type": "_dial", "currentValue": 3 }));
        }
        options
    }

    /// Sets option `id`; the effort goes back to `low` when the model no longer offers it.
    fn set(&mut self, id: &str, value: &SessionConfigOptionValue) -> Result<(), ()> {
        match (id, value.as_value_id().map(|value| &*value.0), value.as_bool()) {
            ("model", Some(model @ ("fast" | "smart")), _) => {
                model.clone_into(&mut self.model);
                if !self.efforts().contains(&self.effort.as_str()) {
                    "low".clone_into(&mut self.effort);
                }
            }
            ("effort", Some(effort), _) if self.efforts().contains(&effort) => effort.clone_into(&mut self.effort),
            ("fast", None, Some(fast)) => self.fast = fast,
            _ => return Err(()),
        }
        Ok(())
    }
}

/// `value`, shared twice.
fn shared<T>(value: T) -> (Arc<T>, Arc<T>) {
    let value = Arc::new(value);
    (Arc::clone(&value), value)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether the client advertised question forms.
fn forms(client: Option<&InitializeRequest>) -> bool {
    client.is_some_and(|client| {
        client
            .client_capabilities
            .elicitation
            .as_ref()
            .is_some_and(|elicitation| elicitation.form.is_some())
    })
}

/// Asks to edit `README.md`, offering an option of each kind.
fn permission_request(session: &SessionId) -> RequestPermissionRequest {
    let call = ToolCallUpdateFields::new()
        .title("Edit README.md")
        .kind(ToolKind::Edit)
        .status(ToolCallStatus::Pending)
        .locations(vec![ToolCallLocation::new("/project/README.md").line(1)])
        .content(vec![
            ToolCallContent::from("Fix the title"),
            ToolCallContent::Diff(Diff::new("/project/README.md", "# New\n").old_text("# Old\n".to_owned())),
        ])
        .raw_input(json!({ "path": "/project/README.md" }));
    RequestPermissionRequest::new(
        session.clone(),
        ToolCallUpdate::new("edit-1", call),
        vec![
            PermissionOption::new("allow", "Allow", PermissionOptionKind::AllowOnce),
            PermissionOption::new("allow-always", "Always allow edits", PermissionOptionKind::AllowAlways),
            PermissionOption::new("reject", "Reject", PermissionOptionKind::RejectOnce),
            PermissionOption::new(
                "reject-always",
                "Always reject edits",
                PermissionOptionKind::RejectAlways,
            ),
        ],
    )
}

fn outcome_said(outcome: &RequestPermissionOutcome) -> String {
    match outcome {
        RequestPermissionOutcome::Selected(selected) => format!("selected {}", selected.option_id.0),
        _ => "cancelled".to_owned(),
    }
}

/// A form question, `scope` its `sessionId` or `requestId`.
fn elicitation(scope: &serde_json::Value, schema: &serde_json::Value) -> UntypedMessage {
    let mut params = json!({ "mode": "form", "message": "Who are you?", "requestedSchema": schema });
    params["requestedSchema"]["type"] = json!("object");
    if let (Some(params), Some(scope)) = (params.as_object_mut(), scope.as_object()) {
        params.extend(scope.clone());
    }
    UntypedMessage::new("elicitation/create", params).unwrap_or_else(|_| unreachable!("an object"))
}

/// A field of every kind: text (with a format, lengths, a date), numbers (whole, with bounds and a
/// default; with fractions), a boolean, single choices (`enum`, titled `oneOf`), multiple choices
/// (`items.enum`, titled `items.anyOf`, with counts), and one of a kind no version has. `name` is
/// required.
pub fn question_schema() -> serde_json::Value {
    json!({
        "properties": {
            "name": { "type": "string", "title": "Name", "minLength": 1, "maxLength": 20 },
            "email": { "type": "string", "format": "email", "description": "Where to write" },
            "birthday": { "type": "string", "format": "date" },
            "age": { "type": "integer", "minimum": 0, "maximum": 150, "default": 30 },
            "ratio": { "type": "number", "minimum": 0, "maximum": 1 },
            "tea": { "type": "boolean", "default": true },
            "colour": { "type": "string", "enum": ["red", "green", "blue"] },
            "size": { "type": "string", "oneOf": [
                { "const": "s", "title": "Small" },
                { "const": "l", "title": "Large", "description": "Roomy" },
            ] },
            "days": { "type": "array", "items": { "type": "string", "enum": ["mon", "tue", "wed"] }, "minItems": 1, "maxItems": 2 },
            "tools": { "type": "array", "items": { "anyOf": [
                { "const": "git", "title": "Git" },
                { "const": "cargo", "title": "Cargo" },
            ] } },
            "mood": { "type": "_mood", "title": "Mood" },
        },
        "required": ["name"],
    })
}

/// What to say about a question's answer.
fn action_said(answer: &serde_json::Value) -> String {
    match answer["action"].as_str() {
        Some("accept") => format!("accepted {}", answer.get("content").unwrap_or(&json!(null))),
        Some("decline") => "declined".to_owned(),
        _ => "cancelled".to_owned(),
    }
}

fn message(text: &str, id: &str) -> SessionUpdate {
    SessionUpdate::AgentMessageChunk(ContentChunk::new(ContentBlock::from(text)).message_id(MessageId::new(id)))
}

/// The plan, one step at `status`: a `plan_update` when the client advertised `plan`.
fn plan(advertised: bool, status: PlanEntryStatus) -> SessionUpdate {
    let entries = vec![PlanEntry::new("Read the issue", PlanEntryPriority::High, status)];
    if advertised {
        SessionUpdate::PlanUpdate(PlanUpdate::new(PlanUpdateContent::items("plan-1", entries)))
    } else {
        SessionUpdate::Plan(Plan::new(entries))
    }
}

fn internal(error: &std::io::Error) -> agent_client_protocol::Error {
    agent_client_protocol::Error::internal_error().data(error.to_string())
}
