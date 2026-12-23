//! The fake agent, built with the same SDK as the client; the tests also run it in-process.
//!
//! Its answer depends on the prompt (the words after its last `\n\n---\n\n`, what the client
//! sets before them aside: a session's instructions, a note):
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
//! - `env`: says its environment, a `NAME=value` line each, sorted: what it was started with;
//! - `tool <text>`: a tool call (`execute`, a new id each time) with `<text>` as its input's
//!   `command` and its content;
//! - `run <program> [args…]`: runs the program in its folder (arguments split on spaces, no
//!   shell), a tool call with the command as its input and what it printed as its content, failed
//!   when the program did;
//! - `read-file <path>…`: a tool call (`read`, a new id each time) with each `<path>` (no space
//!   in one) as a location, ended;
//! - `spawn`: starts itself as a child that sleeps (`fake-agent sleep`), says the child's id;
//! - `client`: says the client's name, version and title, then its capabilities as JSON;
//! - `setup`: says what the session was last opened or resumed with
//!   (`system prompt: <text or none>; directories: [...]; resumes: <n>`);
//! - `prompts`: says the text of every prompt the session received, this one included (JSON);
//! - `content` (its first block): says what the prompt held, block by block, as JSON
//!   ([`content_said`]): a text's text, a link's fields, an image's, audio's or resource's MIME
//!   type, size and a hash of its bytes ([`fnv`], of the base64 decoded);
//! - `fail`: answers the prompt with an error;
//! - `refusal`: ends `Refusal`;
//! - `crash`: writes 50 lines to its standard error and exits with status 3, as a process only
//!   ([`Options::exits`]); answers with an error otherwise;
//! - `crash-on-cancel`: the same, once it said `going down` and the turn is cancelled: a crash
//!   the client reads after everything the agent sent before it (over v2, the prompt's answer);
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
//! - `steps`: a checklist `plan-1` of three steps, the first done, the second in progress;
//! - `config-update`: changes the model to `smart` itself and tells every option
//!   (`config_option_update`), with one of a type no version has;
//! - `config-fewer`: tells every option but the effort, and a boolean `verbose` it did not have
//!   (`config_option_update`): one option removed, one added;
//! - `commands`: offers `/echo` (with an input hint) and `/review`, then only `/echo`;
//! - `/echo <text>`: says `text`; `/review`: says `reviewed`;
//! - `/say <text> | <text>…`: says each `text`, a message of its own (`tool <text>`: a tool call
//!   that said `text` instead);
//! - `/plan <text>`: a Markdown plan `plan-md` of `text`, when the client advertised `plan`;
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
//! - `sign-in-changed`: tells its sign-in state changed ([`Auth::status_update`]), says `told`
//!   (`nothing to tell` without one);
//! - `subagents`, `subagent-ask`, `subagent-wait`, `subagent-misbehave`, `subagent-claim <id>`,
//!   `subagents-again`, `cancels`, `misdirected`: sub-agents, to a client advertising them
//!   (`subagents`, which says more);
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
//!
//! [`Options::sessions`] advertises resuming, listing and deleting sessions, a system prompt and
//! additional directories ([`Advertised`]); a request using what it did not advertise is refused.
//! [`Options::prompt`] advertises images, audio and embedded context in prompts ([`Takes`]); a
//! prompt holding a block it did not advertise, or data that is not base64, is refused `-32602`
//! (as ACP v2 asks of agents), after it was recorded for `prompts`: a client never sends one.
//!
//! A request a client may not send for a sub-agent's session (a prompt, a close, a resume, a
//! delete, a config option set) is refused `-32602` and recorded (`misdirected`); a
//! `session/cancel` naming one cancels the child's work only.
//!
//! [`Options::auth`] gives it a sign-in state and LLM providers (ACP's unstable `auth/status` and
//! `providers/*`: [`Auth`]).
//!
//! With [`Options::state`], what it knows of its sessions (what they were opened with, their
//! prompts) is kept in a file: another process resumes, lists and deletes them.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::Error as SchemaError;
use agent_client_protocol::v1::schema::{
    AgentAuthCapabilities, AgentCapabilities, AuthMethod, AuthMethodAgent, AuthMethodTerminal, AuthStatusCapabilities,
    AuthenticateRequest, AuthenticateResponse, AvailableCommand, AvailableCommandInput, AvailableCommandsUpdate,
    CancelNotification, CloseSessionRequest, CloseSessionResponse, CompactionStatus, CompactionSummaryChunk,
    CompactionUpdate, ContentBlock, ContentChunk, Cost, DeleteSessionRequest, DeleteSessionResponse, Diff,
    EmbeddedResourceResource, Implementation, InitializeRequest, InitializeResponse, ListSessionsRequest,
    ListSessionsResponse, LogoutCapabilities, LogoutRequest, LogoutResponse, MessageId, NewSessionRequest,
    NewSessionResponse, Notice, NoticeSeverity, PermissionOption, PermissionOptionKind, Plan, PlanEntry,
    PlanEntryPriority, PlanEntryStatus, PlanRemoved, PlanUpdate, PlanUpdateContent, PromptCapabilities, PromptRequest,
    PromptResponse, ProvidersCapabilities, RequestPermissionOutcome, RequestPermissionRequest, ResumeSessionRequest,
    ResumeSessionResponse, SessionAdditionalDirectoriesCapabilities, SessionCapabilities, SessionCloseCapabilities,
    SessionConfigOption, SessionConfigOptionCategory, SessionConfigOptionValue, SessionConfigSelectGroup,
    SessionConfigSelectOption, SessionDeleteCapabilities, SessionId, SessionInfo, SessionInfoUpdate,
    SessionListCapabilities, SessionNotification, SessionResumeCapabilities, SessionSystemPromptCapabilities,
    SessionUpdate, SetSessionConfigOptionRequest, SetSessionConfigOptionResponse, StopReason, SystemPrompt, ToolCall,
    ToolCallContent, ToolCallLocation, ToolCallStatus, ToolCallUpdate, ToolCallUpdateFields, ToolKind,
    UnstructuredCommandInput, UsageUpdate,
};
use agent_client_protocol::{ByteStreams, Client, ConnectTo, UntypedMessage};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::Notify;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

#[path = "auth.rs"]
mod auth;
#[path = "subagents.rs"]
mod subagents;
#[path = "v2.rs"]
mod v2;

pub use auth::Auth;
pub use subagents::Subagents;

/// How the fake agent behaves beyond its prompts.
#[derive(Debug, Clone, Default)]
#[allow(clippy::struct_excessive_bools, reason = "one flag per option of its command line")]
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
    /// What it does with sessions beyond opening and closing them.
    pub sessions: Advertised,
    /// Where it keeps the sessions it opened, so that another process resumes, lists and deletes
    /// them (`--state <file>`); in memory only when `None`.
    pub state: Option<PathBuf>,
    /// What a prompt may hold beyond text and resource links.
    pub prompt: Takes,
    /// Resuming a session announces its sub-agents again (`--subagents-at-resume`): see
    /// `subagents`.
    pub subagents_at_resume: bool,
    /// The ACP versions it speaks.
    pub speaks: Speaks,
    /// Its sign-in state and LLM providers.
    pub auth: Auth,
    /// When set, each prompt it receives is appended to this file whole, its blocks as ACP JSON on
    /// one line (`--prompts-to <file>`): what a client sent, for a test to read.
    pub prompts_to: Option<PathBuf>,
}

#[cfg(test)]
impl Options {
    /// These options, speaking v1 and v2 when `v2`, else v1 only.
    #[must_use]
    #[allow(dead_code, reason = "for the integration tests, which include this file")]
    pub fn speaking_v2(self, v2: bool) -> Self {
        Self {
            speaks: if v2 { Speaks::V1AndV2 } else { Speaks::V1 },
            ..self
        }
    }
}

/// The ACP versions the fake agent speaks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Speaks {
    /// Version 1 only: a client asking for 2 is answered 1 (the SDK's v1 agent).
    #[default]
    V1,
    /// Both (`--protocol 2`): the SDK's protocol router picks the version the client asks for; v2
    /// translates the v1 agent (`v2.rs`).
    V1AndV2,
    /// Nothing but this answer to `initialize` (`--initialize-answer <json>`): another version, or
    /// an error.
    #[allow(dead_code, reason = "the tests including this file do not all use it")]
    Answers(serde_json::Value),
}

/// What the fake agent advertises a prompt may hold beyond text and resource links
/// (`promptCapabilities`). A prompt holding anything else is refused `-32602`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "one flag per capability, as advertised")]
pub struct Takes {
    /// Images (`--image`).
    pub image: bool,
    /// Audio (`--audio`).
    pub audio: bool,
    /// Embedded resources (`--embedded-context`).
    pub embedded_context: bool,
}

/// What the fake agent advertises and does with sessions beyond opening and closing them. A
/// request using what it did not advertise is refused: `method not found` for a method,
/// `-32602` for a field.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "one flag per capability, as advertised")]
pub struct Advertised {
    /// `session/resume` (`--resume`): a session it knows (opened here, or in its state file) is
    /// active again; one it does not know is `-32002`.
    pub resume: bool,
    /// `session/list` (`--list`): the sessions it knows, by id, two per page.
    pub list: bool,
    /// `session/delete` (`--delete`): forgets a session; one it does not know is `-32002`, which a
    /// client counts as deleted.
    pub delete: bool,
    /// `systemPrompt` (`--system-prompt`), `append` only.
    pub system_prompt: bool,
    /// `additionalDirectories` (`--additional-directories`).
    pub additional_directories: bool,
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

/// Answers the client writing to `reader` and reading from `writer` until it hangs up, in the
/// versions [`Options::speaks`] says.
pub async fn serve<R, W>(reader: R, writer: W, options: Options) -> agent_client_protocol::Result<()>
where
    R: AsyncRead + Send + 'static,
    W: AsyncWrite + Send + 'static,
{
    match options.speaks.clone() {
        Speaks::V1 => {
            v1_agent(options)
                .connect_to(ByteStreams::new(writer.compat_write(), reader.compat()))
                .await
        }
        Speaks::V1AndV2 => {
            agent_client_protocol::Agent
                .protocol_router()
                .with_v1(v1_agent(options.clone()))
                .with_v2(v2::agent(options))
                .connect_to(ByteStreams::new(writer.compat_write(), reader.compat()))
                .await
        }
        Speaks::Answers(answer) => v2::answer_initialize(reader, writer, answer).await,
    }
}

/// The fake agent, ACP v1: what [`serve`] runs, and what the v2 agent translates.
#[allow(clippy::too_many_lines, reason = "one handler per method, in one builder")]
pub(crate) fn v1_agent(options: Options) -> impl ConnectTo<Client> {
    let advertised = options.sessions;
    let takes = options.prompt;
    let prompts_to = options.prompts_to;
    let opened = Arc::new(Opened::new(
        options.session_config,
        options.at_config,
        options.exits,
        advertised,
        options.state,
    ));
    let (on_new, on_close, on_config) = (Arc::clone(&opened), Arc::clone(&opened), Arc::clone(&opened));
    let (on_resume, on_list, on_delete) = (Arc::clone(&opened), Arc::clone(&opened), Arc::clone(&opened));
    let sign_in = options.sign_in;
    let (on_new_sign_in, on_authenticate, on_logout) = (sign_in.clone(), sign_in.clone(), sign_in.clone());
    let (logout, exits) = (options.logout, options.exits);
    let (cancelled, on_cancel) = shared(Notify::new());
    let (client, on_initialize) = shared(Mutex::new(None::<InitializeRequest>));
    let (can_close, closed) = (options.closed.is_some(), options.closed);
    let (at_initialize, ask_at_new_session) = (options.at_initialize, options.ask_at_new_session);
    let early_answer = Arc::new(Mutex::new(None::<String>));
    let subagents = Arc::new(Subagents::default());
    let (on_cancel_child, on_prompt_child, on_close_child) =
        (Arc::clone(&subagents), Arc::clone(&subagents), Arc::clone(&subagents));
    let (on_resume_child, on_delete_child, on_config_child) =
        (Arc::clone(&subagents), Arc::clone(&subagents), Arc::clone(&subagents));
    let subagents_at_resume = options.subagents_at_resume;
    let auth = auth::Shared::new(options.auth);
    let (on_initialize_auth, on_prompt_auth) = (Arc::clone(&auth), Arc::clone(&auth));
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
                let response = initialized(
                    request.protocol_version,
                    can_close,
                    advertised,
                    sign_in.is_some(),
                    logout,
                    takes,
                    &on_initialize_auth.get(),
                );
                *on_initialize.lock().unwrap_or_else(PoisonError::into_inner) = Some(request);
                responder.respond(response)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: NewSessionRequest, responder, cx: ConnectionTo<Client>| {
                if on_new_sign_in.as_ref().is_some_and(|file| !file.exists()) {
                    return responder.respond_with_error(agent_client_protocol::Error::auth_required());
                }
                if let Err(refused) =
                    on_new.check_setup(&request.additional_directories, request.system_prompt.as_ref())
                {
                    return responder.respond_with_error(refused);
                }
                let (session, options) = on_new.open(&request);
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
                if on_config_child.misdirected("session/set_config_option", &request.session_id.0) {
                    return responder.respond_with_error(subagents::refused());
                }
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
                if on_close_child.misdirected("session/close", &request.session_id.0) {
                    return responder.respond_with_error(subagents::refused());
                }
                responder.respond_with_result(close_session(&on_close, closed.as_deref(), request.session_id))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: ResumeSessionRequest, responder, cx: ConnectionTo<Client>| {
                if on_resume_child.misdirected("session/resume", &request.session_id.0) {
                    return responder.respond_with_error(subagents::refused());
                }
                let resumed = on_resume.resume(&request);
                let announce = subagents_at_resume && resumed.is_ok();
                if announce {
                    subagents::before_resume(&cx, &on_resume_child, &request.session_id.0)?;
                }
                responder.respond_with_result(resumed)?;
                if announce {
                    subagents::after_resume(&cx, &request.session_id.0)?;
                }
                Ok(())
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: ListSessionsRequest, responder, _cx| {
                responder.respond_with_result(on_list.list(&request))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: DeleteSessionRequest, responder, _cx| {
                if on_delete_child.misdirected("session/delete", &request.session_id.0) {
                    return responder.respond_with_error(subagents::refused());
                }
                responder.respond_with_result(on_delete.delete(request.session_id))
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |cancel: CancelNotification, _cx| {
                // A child's cancel stops the child's work, not the turn.
                if !on_cancel_child.cancelled(&cancel.session_id.0) {
                    on_cancel.notify_one();
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
        .on_receive_request(
            async move |request: PromptRequest, responder, cx: ConnectionTo<Client>| {
                // Answered from a task: the dispatch loop stays free for a cancel or a permission.
                if on_prompt_child.misdirected("session/prompt", &request.session_id.0) {
                    return responder.respond_with_error(subagents::refused());
                }
                if !opened.has(&request.session_id.0) {
                    return responder.respond_with_error(SchemaError::session_not_found(request.session_id).into());
                }
                opened.prompted(&request);
                if let Some(file) = &prompts_to {
                    record_prompt(file, &request.prompt);
                }
                if let Err(refused) = refuse_content(&request.prompt, takes) {
                    return responder.respond_with_error(agent_client_protocol::Error::invalid_params().data(refused));
                }
                let asked = Asked {
                    cancelled: Arc::clone(&cancelled),
                    client: lock(&client).clone(),
                    prompt_id: serde_json::to_value(responder.raw_id()).unwrap_or_default(),
                    early_answer: lock(&early_answer).clone(),
                    opened: Arc::clone(&opened),
                    subagents: Arc::clone(&subagents),
                    auth: on_prompt_auth.get(),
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
        .on_receive_request(
            async move |request: UntypedMessage,
                        responder: agent_client_protocol::Responder<serde_json::Value, agent_client_protocol::V1>,
                        _cx| {
                if Auth::answers(&request.method) {
                    auth.answer(&request.method, &request.params, responder.into_raw())
                } else {
                    responder.respond_with_error(agent_client_protocol::Error::method_not_found())
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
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

/// The sessions it opened (active, with their config options), and the ones it knows: opened
/// here or, with a state file, by another process.
struct Opened {
    next: AtomicU32,
    ids: Mutex<HashMap<String, Option<FakeConfig>>>,
    known: Mutex<BTreeMap<String, Known>>,
    /// The config options a new session starts with.
    start: Option<FakeConfig>,
    at_config: AtConfig,
    /// It runs as a process ([`Options::exits`]).
    exits: bool,
    advertised: Advertised,
    state: Option<PathBuf>,
}

/// What the fake agent knows of a session: what it was opened or resumed with, and its prompts.
#[derive(Debug, Clone, Default, PartialEq)]
struct Known {
    cwd: String,
    /// The additional directories it was last opened or resumed with.
    directories: Vec<String>,
    /// The system prompt it was last opened or resumed with.
    system_prompt: Option<String>,
    /// How many times it was resumed.
    resumes: u64,
    /// The text of each prompt, in order.
    prompts: Vec<String>,
}

/// How many sessions a page of `session/list` holds.
const PAGE: usize = 2;

impl Known {
    fn to_json(&self) -> serde_json::Value {
        json!({
            "cwd": self.cwd,
            "directories": self.directories,
            "systemPrompt": self.system_prompt,
            "resumes": self.resumes,
            "prompts": self.prompts,
        })
    }

    fn from_json(value: &serde_json::Value) -> Self {
        let strings = |key: &str| -> Vec<String> {
            value[key].as_array().map_or_else(Vec::new, |items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect()
            })
        };
        Self {
            cwd: value["cwd"].as_str().unwrap_or_default().to_owned(),
            directories: strings("directories"),
            system_prompt: value["systemPrompt"].as_str().map(str::to_owned),
            resumes: value["resumes"].as_u64().unwrap_or_default(),
            prompts: strings("prompts"),
        }
    }

    /// What it was opened or resumed with, as the prompt `setup` says it.
    fn setup_said(&self) -> String {
        format!(
            "system prompt: {}; directories: {}; resumes: {}",
            self.system_prompt.as_deref().unwrap_or("none"),
            serde_json::to_string(&self.directories).unwrap_or_default(),
            self.resumes
        )
    }
}

impl Opened {
    fn new(
        start: Option<FakeConfig>,
        at_config: AtConfig,
        exits: bool,
        advertised: Advertised,
        state: Option<PathBuf>,
    ) -> Self {
        let known = state
            .as_deref()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|state| {
                state["sessions"].as_object().map(|sessions| {
                    sessions
                        .iter()
                        .map(|(id, known)| (id.clone(), Known::from_json(known)))
                        .collect()
                })
            })
            .unwrap_or_default();
        Self {
            next: AtomicU32::new(0),
            ids: Mutex::default(),
            known: Mutex::new(known),
            start,
            at_config,
            exits,
            advertised,
            state,
        }
    }

    /// Writes what it knows to its state file, if it has one.
    fn save(&self, known: &BTreeMap<String, Known>) {
        if let Some(file) = &self.state {
            let sessions: serde_json::Map<String, serde_json::Value> =
                known.iter().map(|(id, known)| (id.clone(), known.to_json())).collect();
            if let Err(error) = std::fs::write(file, json!({ "sessions": sessions }).to_string()) {
                eprintln!("fake-agent: cannot write {}: {error}", file.display());
            }
        }
    }

    /// `-32602` for directories or a system prompt it did not advertise, or a system prompt it
    /// cannot apply (empty, not text only, not `append`).
    fn check_setup(
        &self,
        directories: &[PathBuf],
        system_prompt: Option<&SystemPrompt>,
    ) -> Result<(), agent_client_protocol::Error> {
        let refused = |why: &str| Err(agent_client_protocol::Error::invalid_params().data(why.to_owned()));
        if !directories.is_empty() && !self.advertised.additional_directories {
            return refused("additionalDirectories is not advertised");
        }
        if directories.iter().any(|directory| !directory.is_absolute()) {
            return refused("a directory is not absolute");
        }
        if let Some(prompt) = system_prompt {
            if !self.advertised.system_prompt {
                return refused("systemPrompt is not advertised");
            }
            if prompt.mode != agent_client_protocol::v1::schema::SystemPromptMode::Append
                || prompt.content.is_empty()
                || prompt
                    .content
                    .iter()
                    .any(|block| !matches!(block, ContentBlock::Text(_)))
            {
                return refused("only a non-empty append of text blocks");
            }
        }
        Ok(())
    }

    /// A new session: its id, and its config options if it has some.
    fn open(&self, request: &NewSessionRequest) -> (String, Option<Vec<SessionConfigOption>>) {
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let id = format!("fake-{}-{number}", std::process::id());
        lock(&self.ids).insert(id.clone(), self.start.clone());
        let mut known = lock(&self.known);
        known.insert(
            id.clone(),
            Known {
                cwd: request.cwd.display().to_string(),
                directories: paths(&request.additional_directories),
                system_prompt: request.system_prompt.as_ref().map(prompt_text),
                ..Known::default()
            },
        );
        self.save(&known);
        (id, self.start.as_ref().map(FakeConfig::options))
    }

    /// `session/resume`: a session it knows is active again, with what the request gives.
    fn resume(&self, request: &ResumeSessionRequest) -> agent_client_protocol::Result<ResumeSessionResponse> {
        if !self.advertised.resume {
            return Err(agent_client_protocol::Error::method_not_found());
        }
        self.check_setup(&request.additional_directories, request.system_prompt.as_ref())?;
        let id = request.session_id.0.to_string();
        let mut known = lock(&self.known);
        let Some(session) = known.get_mut(&id) else {
            return Err(SchemaError::session_not_found(request.session_id.clone()).into());
        };
        if session.cwd != request.cwd.display().to_string() {
            return Err(agent_client_protocol::Error::invalid_params().data("another cwd".to_owned()));
        }
        session.directories = paths(&request.additional_directories);
        session.system_prompt = request.system_prompt.as_ref().map(prompt_text);
        session.resumes += 1;
        self.save(&known);
        let config = lock(&self.ids).entry(id).or_insert_with(|| self.start.clone()).clone();
        Ok(ResumeSessionResponse::new().config_options(config.as_ref().map(FakeConfig::options)))
    }

    /// `session/list`: the sessions it knows, in the request's `cwd` when given, a page at a time.
    fn list(&self, request: &ListSessionsRequest) -> agent_client_protocol::Result<ListSessionsResponse> {
        if !self.advertised.list {
            return Err(agent_client_protocol::Error::method_not_found());
        }
        let start = match &request.cursor {
            None => 0,
            Some(cursor) => cursor
                .strip_prefix("fake-page:")
                .and_then(|start| start.parse().ok())
                .ok_or_else(|| agent_client_protocol::Error::invalid_params().data("unknown cursor".to_owned()))?,
        };
        let cwd = request.cwd.as_ref().map(|cwd| cwd.display().to_string());
        let known = lock(&self.known);
        let matching: Vec<(&String, &Known)> = known
            .iter()
            .filter(|(_, session)| cwd.as_ref().is_none_or(|cwd| *cwd == session.cwd))
            .collect();
        let sessions = matching
            .iter()
            .skip(start)
            .take(PAGE)
            .map(|(id, session)| {
                let info = SessionInfo::new((*id).clone(), PathBuf::from(&session.cwd))
                    .title(session.prompts.first().cloned())
                    .updated_at("2026-12-03T10:00:00Z".to_owned());
                if self.advertised.additional_directories {
                    info.additional_directories(session.directories.iter().map(PathBuf::from).collect())
                } else {
                    info
                }
            })
            .collect();
        let next = (start + PAGE < matching.len()).then(|| format!("fake-page:{}", start + PAGE));
        Ok(ListSessionsResponse::new(sessions).next_cursor(next))
    }

    /// `session/delete`: forgets a session it knows.
    fn delete(&self, id: SessionId) -> agent_client_protocol::Result<DeleteSessionResponse> {
        if !self.advertised.delete {
            return Err(agent_client_protocol::Error::method_not_found());
        }
        lock(&self.ids).remove(&*id.0);
        let mut known = lock(&self.known);
        if known.remove(&*id.0).is_none() {
            return Err(SchemaError::session_not_found(id).into());
        }
        self.save(&known);
        Ok(DeleteSessionResponse::new())
    }

    /// A prompt for one of its sessions: its text is remembered.
    fn prompted(&self, request: &PromptRequest) {
        let mut known = lock(&self.known);
        if let Some(session) = known.get_mut(&*request.session_id.0) {
            session.prompts.push(prompt_said(&request.prompt));
            self.save(&known);
        }
    }

    /// What it says to `prompt` about `session`: `setup`, what it was last opened or resumed
    /// with; `prompts`, the text of every prompt it received (JSON).
    fn said(&self, session: &str, prompt: &str) -> String {
        let known = lock(&self.known).get(session).cloned().unwrap_or_default();
        match prompt {
            "setup" => known.setup_said(),
            _ => serde_json::to_string(&known.prompts).unwrap_or_default(),
        }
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
        self.options_update(session, FakeConfig::changed_by_the_agent)
    }

    /// `prompt` (`config-update`, `config-fewer`) changes `session`'s options: the agent tells
    /// them ([`Self::tell_changed`], [`FakeConfig::fewer`]).
    fn tell_options(
        &self,
        cx: &ConnectionTo<Client>,
        session: &str,
        prompt: &str,
    ) -> agent_client_protocol::Result<()> {
        if prompt == "config-update" {
            return self.tell_changed(cx, session);
        }
        let update = self.options_update(session, |config| config.fewer());
        cx.send_notification(UntypedMessage::new("session/update", update)?)
    }

    /// The `session/update` telling `session`'s options, as `options` gives them.
    fn options_update(
        &self,
        session: &str,
        options: impl FnOnce(&mut FakeConfig) -> serde_json::Value,
    ) -> serde_json::Value {
        let mut ids = lock(&self.ids);
        let options = ids
            .get_mut(session)
            .map(|config| config.get_or_insert_with(FakeConfig::default))
            .map_or_default(options);
        json!({
            "sessionId": session,
            "update": { "sessionUpdate": "config_option_update", "configOptions": options },
        })
    }
}

fn paths(paths: &[PathBuf]) -> Vec<String> {
    paths.iter().map(|path| path.display().to_string()).collect()
}

/// Appends `prompt`, whole, to `file`: its blocks as ACP JSON, on one line.
fn record_prompt(file: &std::path::Path, prompt: &[ContentBlock]) {
    use std::io::Write as _;
    let line = serde_json::to_string(prompt).unwrap_or_default();
    let appended = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut file| writeln!(file, "{line}"));
    if let Err(error) = appended {
        eprintln!("fake-agent: cannot write {}: {error}", file.display());
    }
}

/// A system prompt's text, its blocks joined.
fn prompt_text(prompt: &SystemPrompt) -> String {
    prompt_said(&prompt.content)
}

/// The text of `blocks`, joined.
fn prompt_said(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            ContentBlock::Text(text) => Some(text.text.as_str()),
            _ => None,
        })
        .collect()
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
fn initialized(
    version: ProtocolVersion,
    can_close: bool,
    advertised: Advertised,
    sign_in: bool,
    logout: bool,
    takes: Takes,
    auth: &Auth,
) -> InitializeResponse {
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
        .agent_capabilities(agent_capabilities(can_close, advertised, logout, takes, auth))
        .auth_methods(methods)
        .agent_info(Implementation::new("fake-agent", env!("CARGO_PKG_VERSION")).title("Fake agent"))
}

/// What it can do: sessions, signing out, its sign-in state, providers, prompts.
fn agent_capabilities(
    can_close: bool,
    advertised: Advertised,
    logout: bool,
    takes: Takes,
    told: &Auth,
) -> AgentCapabilities {
    let mut session = SessionCapabilities::new();
    if can_close {
        session = session.close(SessionCloseCapabilities::new());
    }
    if advertised.resume {
        session = session.resume(SessionResumeCapabilities::new());
    }
    if advertised.list {
        session = session.list(SessionListCapabilities::new());
    }
    if advertised.delete {
        session = session.delete(SessionDeleteCapabilities::new());
    }
    if advertised.system_prompt {
        session = session.system_prompt(SessionSystemPromptCapabilities::new());
    }
    if advertised.additional_directories {
        session = session.additional_directories(SessionAdditionalDirectoriesCapabilities::new());
    }
    let mut auth = AgentAuthCapabilities::new();
    if logout {
        auth = auth.logout(LogoutCapabilities::new());
    }
    if told.advertises_status() {
        auth = auth.status(AuthStatusCapabilities::new());
    }
    let mut capabilities = AgentCapabilities::new();
    if told.advertises_providers() {
        capabilities = capabilities.providers(ProvidersCapabilities::new());
    }
    capabilities
        .session_capabilities(session)
        .auth(auth)
        .prompt_capabilities(
            PromptCapabilities::new()
                .image(takes.image)
                .audio(takes.audio)
                .embedded_context(takes.embedded_context),
        )
}

/// Why `blocks` are refused, if they are: a kind not advertised, data that is not base64.
pub(crate) fn refuse_content(blocks: &[ContentBlock], takes: Takes) -> Result<(), String> {
    for block in blocks {
        let (advertised, data) = match block {
            ContentBlock::Image(image) => (takes.image, Some(&image.data)),
            ContentBlock::Audio(audio) => (takes.audio, Some(&audio.data)),
            ContentBlock::Resource(resource) => (
                takes.embedded_context,
                match &resource.resource {
                    EmbeddedResourceResource::BlobResourceContents(blob) => Some(&blob.blob),
                    _ => None,
                },
            ),
            _ => (true, None),
        };
        if !advertised {
            return Err(format!("{} was not advertised", kind_of(block)));
        }
        if let Some(data) = data
            && STANDARD.decode(data).is_err()
        {
            return Err(format!("{} data is not base64", kind_of(block)));
        }
    }
    Ok(())
}

fn kind_of(block: &ContentBlock) -> &'static str {
    match block {
        ContentBlock::Text(_) => "text",
        ContentBlock::Image(_) => "image",
        ContentBlock::Audio(_) => "audio",
        ContentBlock::ResourceLink(_) => "resource_link",
        ContentBlock::Resource(_) => "resource",
        _ => "other",
    }
}

/// FNV-1a, 64 bits, as hex: a hash of what a block held, for the tests to compare.
#[must_use]
pub fn fnv(bytes: &[u8]) -> String {
    let hash = bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// What `blocks` held, as JSON: a text's text, a link's fields, an image's, audio's or embedded
/// resource's MIME type and URI, its size and [`fnv`] of its bytes (base64 decoded; a text
/// resource's UTF-8).
#[must_use]
pub fn content_said(blocks: &[ContentBlock]) -> serde_json::Value {
    let bytes = |data: &[u8]| json!({ "bytes": data.len(), "fnv": fnv(data) });
    let decoded = |data: &str| STANDARD.decode(data).unwrap_or_default();
    blocks
        .iter()
        .map(|block| match block {
            ContentBlock::Text(text) => json!({ "type": "text", "text": text.text }),
            ContentBlock::ResourceLink(link) => json!({
                "type": "resource_link",
                "uri": link.uri,
                "name": link.name,
                "mimeType": link.mime_type,
                "title": link.title,
                "description": link.description,
                "size": link.size,
            }),
            ContentBlock::Image(image) => json!({
                "type": "image",
                "mimeType": image.mime_type,
                "uri": image.uri,
                "data": bytes(&decoded(&image.data)),
            }),
            ContentBlock::Audio(audio) => json!({
                "type": "audio",
                "mimeType": audio.mime_type,
                "data": bytes(&decoded(&audio.data)),
            }),
            ContentBlock::Resource(resource) => match &resource.resource {
                EmbeddedResourceResource::TextResourceContents(text) => json!({
                    "type": "resource",
                    "uri": text.uri,
                    "mimeType": text.mime_type,
                    "text": bytes(text.text.as_bytes()),
                }),
                EmbeddedResourceResource::BlobResourceContents(blob) => json!({
                    "type": "resource",
                    "uri": blob.uri,
                    "mimeType": blob.mime_type,
                    "blob": bytes(&decoded(&blob.blob)),
                }),
                _ => json!({ "type": "resource" }),
            },
            _ => json!({ "type": "other" }),
        })
        .collect()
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
    /// Its sub-agents.
    subagents: Arc<Subagents>,
    /// Its sign-in state and providers.
    auth: Auth,
}

/// Writes 50 lines to the standard error and exits with status 3.
fn crash() -> ! {
    for number in 1..=50 {
        eprintln!("fake-agent: stderr line {number}");
    }
    std::process::exit(3);
}

/// A turn: how it ends, `None` for an error. The prompts `env`, `tool` and `run` first.
async fn turn(
    cx: &ConnectionTo<Client>,
    request: PromptRequest,
    asked: &Asked,
    exits: bool,
) -> agent_client_protocol::Result<Option<StopReason>> {
    let words = users_words(&request.prompt);
    let said = match command_said(&words) {
        Some(update) => Some(update),
        None => sign_in_changed(cx, &words, asked)?,
    };
    let Some(update) = said else {
        return scripted_turn(cx, request, asked, exits).await;
    };
    cx.send_notification(SessionNotification::new(request.session_id, update))?;
    Ok(Some(StopReason::EndTurn))
}

/// The prompt `sign-in-changed`: tells the sign-in state changed, if it has a change to tell;
/// what it says of it.
fn sign_in_changed(
    cx: &ConnectionTo<Client>,
    words: &str,
    asked: &Asked,
) -> agent_client_protocol::Result<Option<SessionUpdate>> {
    if words == "sign-in-changed" {
        let told = asked.auth.tell_update(cx)?;
        Ok(Some(message(if told { "told" } else { "nothing to tell" }, "msg-1")))
    } else {
        Ok(None)
    }
}

/// The words of `prompt` that choose its turn: its first block's text after its last
/// `\n\n---\n\n` (what the client sets before the user's words aside).
fn users_words(prompt: &[ContentBlock]) -> String {
    match prompt.first() {
        Some(ContentBlock::Text(text)) => text.text.rsplit("\n\n---\n\n").next().unwrap_or_default().to_owned(),
        _ => String::new(),
    }
}

/// Any other turn: how it ends, `None` for an error.
async fn scripted_turn(
    cx: &ConnectionTo<Client>,
    request: PromptRequest,
    asked: &Asked,
    exits: bool,
) -> agent_client_protocol::Result<Option<StopReason>> {
    let (cancelled, client) = (&asked.cancelled, asked.client.as_ref());
    let session = request.session_id;
    let prompt = users_words(&request.prompt);
    let say = |update: SessionUpdate| cx.send_notification(SessionNotification::new(session.clone(), update));
    match prompt.as_str() {
        "wait" => {
            cancelled.notified().await;
            say(message("late", "msg-late"))?;
            return Ok(Some(StopReason::Cancelled));
        }
        "crash" | "crash-on-cancel" if exits => {
            say(message("going down", "msg-1"))?;
            if prompt == "crash-on-cancel" {
                cancelled.notified().await;
            }
            crash();
        }
        "fail" | "crash" | "crash-on-cancel" => return Ok(None),
        "refusal" => return Ok(Some(StopReason::Refusal)),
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
        told_now if TOLD.contains(&told_now) || told_now.starts_with("/plan ") || told_now.starts_with("/say ") => {
            for update in told(&prompt, client) {
                say(update)?;
            }
        }
        "/review" => say(message("reviewed", "msg-1"))?,
        echo if echo.starts_with("/echo ") => say(message(&echo["/echo ".len()..], "msg-1"))?,
        "config-update" | "config-fewer" => asked.opened.tell_options(cx, &session.0, &prompt)?,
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
        "content" => say(message(&content_said(&request.prompt).to_string(), "msg-1"))?,
        "setup" | "prompts" => say(message(&asked.opened.said(&session.0, &prompt), "msg-1"))?,
        delegating if subagents::is_prompt(delegating) => {
            return subagents::turn(cx, &session, delegating, asked).await.map(Some);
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

/// The prompts [`told`] answers, besides `/plan <text>`.
const TOLD: [&str; 7] = ["plans", "steps", "commands", "usage", "info", "notice", "compaction"];

/// A checklist `plan-1` of three steps, the first done, the second in progress.
fn checklist() -> SessionUpdate {
    let step = |content, status| PlanEntry::new(content, PlanEntryPriority::Medium, status);
    SessionUpdate::PlanUpdate(PlanUpdate::new(PlanUpdateContent::items(
        "plan-1",
        vec![
            step("Find the cause", PlanEntryStatus::Completed),
            step("Write the test", PlanEntryStatus::InProgress),
            step("Fix it", PlanEntryStatus::Pending),
        ],
    )))
}

/// What prompt `plans`, `steps`, `/plan <text>`, `commands`, `usage`, `info`, `notice`, `compaction` or
/// `tools-wait` (before the cancel) tells; a notice, a compaction or a `/plan` only when `client`
/// advertised them.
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
        "steps" => vec![checklist()],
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
        written
            if written.starts_with("/plan ")
                && client.is_some_and(|client| client.client_capabilities.plan.is_some()) =>
        {
            vec![plan(PlanUpdateContent::markdown("plan-md", &written["/plan ".len()..]))]
        }
        texts if texts.starts_with("/say ") => messages(&texts["/say ".len()..]),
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

    /// Every option but the effort, and a boolean `verbose` it never offered before, as JSON.
    fn fewer(&self) -> serde_json::Value {
        let mut options: Vec<SessionConfigOption> = self
            .options()
            .into_iter()
            .filter(|option| option.id.0.as_ref() != "effort")
            .collect();
        options.push(SessionConfigOption::boolean("verbose", "Verbose", false));
        serde_json::to_value(options).unwrap_or_default()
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

/// Each of `texts` (` | ` between them), a message of its own, or a tool call (`tool <text>`).
fn messages(texts: &str) -> Vec<SessionUpdate> {
    texts
        .split(" | ")
        .enumerate()
        .map(|(at, text)| match text.strip_prefix("tool ") {
            Some(text) => tool_call(text, text.to_owned(), true),
            None => message(text, &format!("msg-{}", at + 1)),
        })
        .collect()
}

/// What prompt `env`, `tool <text>`, `read-file <path>…` or `run <command>` tells; `None` for another prompt.
fn command_said(prompt: &str) -> Option<SessionUpdate> {
    if prompt == "env" {
        // What it was started with: a test of what its client gives it, not configuration.
        return Some(message(&environment(), "msg-1"));
    }
    if let Some(text) = prompt.strip_prefix("tool ") {
        return Some(tool_call(text, text.to_owned(), true));
    }
    if let Some(paths) = prompt.strip_prefix("read-file ") {
        let SessionUpdate::ToolCall(mut call) = tool_call(paths, String::new(), true) else {
            return None;
        };
        call.title = "Read files".into();
        let locations = paths.split_whitespace().map(ToolCallLocation::new).collect::<Vec<_>>();
        return Some(SessionUpdate::ToolCall(call.kind(ToolKind::Read).locations(locations)));
    }
    let command = prompt.strip_prefix("run ")?;
    let (said, succeeded) = ran(command);
    Some(tool_call(command, said, succeeded))
}

/// Its environment, a `NAME=value` line each, sorted.
fn environment() -> String {
    let mut lines: Vec<String> = std::env::vars_os()
        .map(|(name, value)| format!("{}={}", name.to_string_lossy(), value.to_string_lossy()))
        .collect();
    lines.sort();
    lines.join("\n")
}

/// Runs `command` in the agent's folder (split on spaces, no shell): what it printed, and whether
/// it succeeded.
fn ran(command: &str) -> (String, bool) {
    let mut words = command.split_whitespace();
    let Some(program) = words.next() else {
        return ("nothing to run".into(), false);
    };
    match std::process::Command::new(program)
        .args(words)
        .stdin(std::process::Stdio::null())
        .output()
    {
        Ok(output) => (
            format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
            output.status.success(),
        ),
        Err(error) => (error.to_string(), false),
    }
}

/// A tool call (`tool-<n>`, a new one each time) that ran `command` and said `said`, ended.
fn tool_call(command: &str, said: String, succeeded: bool) -> SessionUpdate {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    SessionUpdate::ToolCall(
        ToolCall::new(
            format!("tool-{}", NEXT.fetch_add(1, Ordering::Relaxed)),
            "Run a command",
        )
        .kind(ToolKind::Execute)
        .status(if succeeded {
            ToolCallStatus::Completed
        } else {
            ToolCallStatus::Failed
        })
        .raw_input(json!({ "command": command }))
        .content(vec![ToolCallContent::from(said)]),
    )
}

fn internal(error: &std::io::Error) -> agent_client_protocol::Error {
    agent_client_protocol::Error::internal_error().data(error.to_string())
}
