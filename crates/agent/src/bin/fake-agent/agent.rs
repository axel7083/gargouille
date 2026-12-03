//! The fake agent, built with the same SDK as the client; the tests also run it in-process.
//!
//! Its answer depends on the prompt:
//! - `wait`: nothing until the turn is cancelled, then says `late` and ends `Cancelled`;
//! - `permission`: asks to edit a file, then says the outcome (`cancelled` or `selected <id>`);
//! - `pid`: says its process id;
//! - `spawn`: starts itself as a child that sleeps (`fake-agent sleep`), says the child's id;
//! - `client`: says the client's name, version and title, then its capabilities as JSON;
//! - `fail`: answers the prompt with an error;
//! - `crash`: writes 50 lines to its standard error and exits with status 3, as a process only
//!   ([`Options::exits`]); answers with an error otherwise;
//! - `future`: sends an update of a kind no version of ACP has, then says `still here`;
//! - `question`: asks a form (a required `name`, a boolean `tea`) when the client advertised
//!   forms, then says the answer (`accepted {…}`, `declined`, `cancelled`); `no questions`
//!   otherwise;
//! - anything else: `Hello, ` and `world` (one message), a plan, a tool call started then
//!   completed, the plan again with its step done, `EndTurn`. The plan is a `plan_update` when the
//!   client advertised `plan`, a v1 `plan` otherwise.
//!
//! A prompt or a close for a session it did not open is answered `-32002`. With
//! [`Options::sign_in`], it advertises two sign-in methods, `fake-login` (the agent's) and
//! `fake-terminal` (run in a terminal), and answers `session/new` with `-32000` until signed in;
//! signing in (with either method: the client must not send the terminal one) writes the file,
//! so the next process is signed in too. With [`Options::logout`], it advertises `logout`, which
//! removes the file.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::Error as SchemaError;
use agent_client_protocol::v1::schema::{
    AgentAuthCapabilities, AgentCapabilities, AuthMethod, AuthMethodAgent, AuthMethodTerminal, AuthenticateRequest,
    AuthenticateResponse, CancelNotification, CloseSessionRequest, CloseSessionResponse, ContentBlock, ContentChunk,
    CreateElicitationRequest, ElicitationAction, ElicitationFormMode, ElicitationSchema, ElicitationSessionScope,
    Implementation, InitializeRequest, InitializeResponse, LogoutCapabilities, LogoutRequest, LogoutResponse,
    MessageId, NewSessionRequest, NewSessionResponse, PermissionOption, PermissionOptionKind, Plan, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, PlanUpdate, PlanUpdateContent, PromptRequest, PromptResponse,
    RequestPermissionOutcome, RequestPermissionRequest, SessionCapabilities, SessionCloseCapabilities, SessionId,
    SessionNotification, SessionUpdate, StopReason, ToolCall, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields,
    ToolKind,
};
use agent_client_protocol::{ByteStreams, Client, UntypedMessage};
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
    let opened = Arc::new(Opened::default());
    let (on_new, on_close) = (Arc::clone(&opened), Arc::clone(&opened));
    let sign_in = options.sign_in;
    let (on_new_sign_in, on_authenticate, on_logout) = (sign_in.clone(), sign_in.clone(), sign_in.clone());
    let logout = options.logout;
    let exits = options.exits;
    let cancelled = Arc::new(Notify::new());
    let on_cancel = Arc::clone(&cancelled);
    let client = Arc::new(Mutex::new(None::<InitializeRequest>));
    let on_initialize = Arc::clone(&client);
    let can_close = options.closed.is_some();
    let closed = options.closed;
    agent_client_protocol::Agent
        .v1()
        .name("fake-agent")
        .on_receive_request(
            async move |request: InitializeRequest, responder, _cx| {
                let response = initialized(request.protocol_version, can_close, sign_in.is_some(), logout);
                *on_initialize.lock().unwrap_or_else(PoisonError::into_inner) = Some(request);
                responder.respond(response)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |_request: NewSessionRequest, responder, _cx| {
                if on_new_sign_in.as_ref().is_some_and(|file| !file.exists()) {
                    return responder.respond_with_error(agent_client_protocol::Error::auth_required());
                }
                responder.respond(NewSessionResponse::new(on_new.open()))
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
            async move |_request: LogoutRequest, responder, _cx| match &on_logout {
                Some(file) if logout => {
                    let _ = std::fs::remove_file(file);
                    responder.respond(LogoutResponse::new())
                }
                _ => responder.respond_with_error(agent_client_protocol::Error::method_not_found()),
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: CloseSessionRequest, responder, _cx| {
                if !on_close.close(&request.session_id.0) {
                    return responder.respond_with_error(SchemaError::session_not_found(request.session_id).into());
                }
                if let Some(closed) = &closed {
                    closed
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(request.session_id.0.to_string());
                }
                responder.respond(CloseSessionResponse::new())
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
                let cancelled = Arc::clone(&cancelled);
                let client = client.lock().unwrap_or_else(PoisonError::into_inner).clone();
                cx.clone().spawn(async move {
                    match turn(&cx, request, &cancelled, client.as_ref(), exits).await? {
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

/// The sessions it opened.
#[derive(Default)]
struct Opened {
    next: AtomicU32,
    ids: Mutex<HashSet<String>>,
}

impl Opened {
    fn open(&self) -> String {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let id = format!("fake-{}-{number}", std::process::id());
        self.ids
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.clone());
        id
    }

    fn has(&self, id: &str) -> bool {
        self.ids.lock().unwrap_or_else(PoisonError::into_inner).contains(id)
    }

    fn close(&self, id: &str) -> bool {
        self.ids.lock().unwrap_or_else(PoisonError::into_inner).remove(id)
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

/// A turn: how it ends, `None` for an error.
async fn turn(
    cx: &ConnectionTo<Client>,
    request: PromptRequest,
    cancelled: &Notify,
    client: Option<&InitializeRequest>,
    exits: bool,
) -> agent_client_protocol::Result<Option<StopReason>> {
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
        "permission" => {
            let outcome = cx
                .send_request(RequestPermissionRequest::new(
                    session.clone(),
                    ToolCallUpdate::new("edit-1", ToolCallUpdateFields::new().title("Edit README.md")),
                    vec![
                        PermissionOption::new("allow", "Allow", PermissionOptionKind::AllowOnce),
                        PermissionOption::new("reject", "Reject", PermissionOptionKind::RejectOnce),
                    ],
                ))
                .block_task()
                .await?
                .outcome;
            let said = match outcome {
                RequestPermissionOutcome::Selected(selected) => format!("selected {}", selected.option_id.0),
                _ => "cancelled".to_owned(),
            };
            say(message(&said, "msg-1"))?;
        }
        "question" => say(message(&question(cx, &session, client).await?, "msg-1"))?,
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
        "client" => {
            let said = client.map_or_else(String::new, |client| {
                let info = client.client_info.as_ref();
                format!(
                    "{} {} {}\n{}",
                    info.map_or("", |info| info.name.as_str()),
                    info.map_or("", |info| info.version.as_str()),
                    info.and_then(|info| info.title.as_deref()).unwrap_or_default(),
                    serde_json::to_string(&client.client_capabilities).unwrap_or_default(),
                )
            });
            say(message(&said, "msg-1"))?;
        }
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
            say(SessionUpdate::ToolCallUpdate(ToolCallUpdate::new(
                "call-1",
                ToolCallUpdateFields::new().status(ToolCallStatus::Completed),
            )))?;
            say(plan(advertised, PlanEntryStatus::Completed))?;
        }
    }
    Ok(Some(StopReason::EndTurn))
}

/// Asks the question form, when the client advertised forms; what to say about the answer.
async fn question(
    cx: &ConnectionTo<Client>,
    session: &SessionId,
    client: Option<&InitializeRequest>,
) -> agent_client_protocol::Result<String> {
    let forms = client.is_some_and(|client| {
        client
            .client_capabilities
            .elicitation
            .as_ref()
            .is_some_and(|elicitation| elicitation.form.is_some())
    });
    if !forms {
        return Ok("no questions".to_owned());
    }
    let form = ElicitationFormMode::new(
        ElicitationSessionScope::new(session.clone()),
        ElicitationSchema::new().string("name", true).boolean("tea", false),
    );
    let action = cx
        .send_request(CreateElicitationRequest::new(form, "Who are you?"))
        .block_task()
        .await?
        .action;
    Ok(match action {
        ElicitationAction::Accept(accepted) => format!(
            "accepted {}",
            serde_json::to_string(&accepted.content).unwrap_or_default()
        ),
        ElicitationAction::Decline => "declined".to_owned(),
        _ => "cancelled".to_owned(),
    })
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
