//! The fake agent over ACP v2 (`--protocol 2`): the v1 fake agent (`agent.rs`), run in-process
//! and translated, the way an adapter puts a runtime behind ACP. Every prompt does what it does
//! over v1, in v2's shapes:
//! - a prompt is answered `{messageId}` once inserted (after the checks a v2 agent makes first:
//!   an unknown session `-32002`, a block not advertised `-32602`), then echoed (`user_message`),
//!   then `running`; the v1 answer ends the turn: `idle` with its stop reason, `error` with the
//!   error for a v1 error (`cancelled` once cancelled);
//! - `tool_call` is the first `tool_call_update`; a usage without a cost has it `null` (v1 tells
//!   the whole usage, v2 a patch); a v1 diff is `changes` and a `git_patch`; a
//!   permission request has a `title` (the tool call's) and the tool call as `subject`, its
//!   session `requires_action` while it waits during a turn, `running` again once answered;
//! - a question scoped to `initialize` names the v2 request; an answer of an action it does not
//!   know is a `cancel`;
//! - config options have `configId` and `groupId`, commands `type: "command"` and inputs
//!   `type: "text"`; `current_mode_update` is not sent;
//! - `session/cancel` is passed on, then what the cancelled session still asks is answered
//!   `cancelled` to the v1 agent and withdrawn from the client (`$/cancel_request`): a v2 client
//!   answers nothing itself; a request of a session being cancelled is answered `cancelled`
//!   unasked;
//! - `session/resume` sends the session's state before its answer; `replayFrom` is refused
//!   `-32602` (no replay).
//!
//! The prompts `patches` and `patches-clear` are v2's own ([`patches`]), and so is background
//! work (`background-…`, `tool_call/cancel`, `terminal/cancel`: [`background`]): never passed on.
//! A session that reported a background list has it on every state the bridge sends.
//!
//! Its sign-in state and providers (`auth/status`, `providers/*`, `auth/status_update`: `auth.rs`)
//! are the v1 agent's, passed on as they are: the words are the same.
//!
//! Listing, resuming and closing are v2's baseline: advertised with `session`, refused by the v1
//! agent when its options do not have them.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use agent_client_protocol::schema::ProtocolVersion;
use agent_client_protocol::v1::schema as v1;
use agent_client_protocol::v2::schema as v2;
use agent_client_protocol::{ByteStreams, Client, ConnectTo, RequestCancellationHandle, Responder, UntypedMessage};
use serde_json::{Value as Json, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

use super::{Options, Takes, ran, refuse_content, v1_agent};

#[path = "background.rs"]
mod background;

use background::Background;

/// How long background work waits before it goes on by itself (a build ending, a wake-up).
const SHORTLY: std::time::Duration = std::time::Duration::from_millis(50);

/// Waits until the client made `file`: a minute at most.
async fn exists(file: &std::path::Path) {
    for _ in 0..6000 {
        if file.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
}

type Outer = agent_client_protocol::v2::ConnectionTo<Client>;
type Inner = agent_client_protocol::v1::ConnectionTo<agent_client_protocol::Agent>;

/// The v2 agent: the v1 one, started at `initialize`, translated.
pub(crate) fn agent(options: Options) -> impl ConnectTo<Client> {
    let bridge = Arc::new(Bridge {
        options: Mutex::new(Some(options)),
        inner: OnceLock::new(),
        outer: OnceLock::new(),
        state: Mutex::new(State::default()),
    });
    let (on_initialize, on_request, on_cancel) = (Arc::clone(&bridge), Arc::clone(&bridge), bridge);
    agent_client_protocol::Agent
        .v2()
        .name("fake-agent")
        .on_receive_request(
            async move |request: v2::InitializeRequest, responder, cx: Outer| {
                let bridge = Arc::clone(&on_initialize);
                let id = serde_json::to_value(responder.raw_id()).unwrap_or_default();
                cx.clone().spawn(async move {
                    match bridge.initialize(request, id, cx).await {
                        Ok(response) => responder.respond(response),
                        Err(error) => responder.respond_with_error(error),
                    }
                })
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_request(
            async move |request: UntypedMessage, responder: Responder<Json, _>, _cx: Outer| {
                Arc::clone(&on_request).request(&request.method, request.params, responder)
            },
            agent_client_protocol::on_receive_request!(),
        )
        .on_receive_notification(
            async move |notification: UntypedMessage, _cx| {
                if notification.method == "session/cancel"
                    && let Some(session) = notification.params["sessionId"].as_str()
                {
                    on_cancel.cancel(session)?;
                }
                Ok(())
            },
            agent_client_protocol::on_receive_notification!(),
        )
}

/// The two sides: the client (v2) and the v1 agent.
struct Bridge {
    options: Mutex<Option<Options>>,
    inner: OnceLock<Inner>,
    outer: OnceLock<Outer>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// The sessions opened or resumed.
    sessions: HashSet<String>,
    /// The sessions whose turn runs.
    running: HashSet<String>,
    /// The sessions whose turn (or a child's work) was cancelled, until it ends.
    cancelling: HashSet<String>,
    /// The children the v1 agent announced.
    children: HashSet<String>,
    /// The v1 agent's requests passed on to the client, waiting.
    forwarded: Vec<Forwarded>,
    /// The client's `initialize`, as its id: what a question scoped to it names.
    initialize: Json,
    /// The last number given.
    next: u64,
    /// What a prompt may hold beyond text and links.
    takes: Takes,
    /// Each session's background work.
    background: std::collections::HashMap<String, Background>,
    /// The background prompts waiting for their turn to be cancelled (`background-wait`).
    waiting: std::collections::HashMap<String, tokio::sync::oneshot::Sender<()>>,
}

impl State {
    /// `update` of `session`, a state with the session's background list when it reports one.
    fn stamp(&self, session: &str, update: Json) -> Json {
        match self.background.get(session) {
            Some(background) => background.stamp(update),
            None => update,
        }
    }

    /// The state a repeat tells: `running` while a turn runs.
    fn current(&self, session: &str) -> &'static str {
        if self.running.contains(session) {
            "running"
        } else {
            "idle"
        }
    }
}

/// A request of the v1 agent passed on to the client.
struct Forwarded {
    number: u64,
    session: Option<String>,
    permission: bool,
    withdraw: RequestCancellationHandle,
    reply: Responder<Json>,
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn invalid(what: impl Into<String>) -> agent_client_protocol::Error {
    agent_client_protocol::Error::invalid_params().data(what.into())
}

/// The updates of a prompt only v2 has words for, if `prompt` is one:
/// - `patches`: usage with a cost, then without (unchanged); compaction `cmp-1` completed with a
///   summary, then its summary alone (its status unchanged);
/// - `patches-clear`: usage with its cost `null` (cleared).
fn patches(prompt: &str) -> Option<Vec<Json>> {
    let summary = |text: &str| json!([{ "type": "text", "text": text }]);
    match prompt {
        "patches" => Some(vec![
            json!({ "sessionUpdate": "usage_update", "used": 10, "size": 100, "cost": { "amount": 0.5, "currency": "USD" } }),
            json!({ "sessionUpdate": "usage_update", "used": 20, "size": 100 }),
            json!({ "sessionUpdate": "compaction_update", "compactionId": "cmp-1", "status": "completed", "summary": summary("kept") }),
            json!({ "sessionUpdate": "compaction_update", "compactionId": "cmp-1", "summary": summary("kept, again") }),
        ]),
        "patches-clear" => Some(vec![
            json!({ "sessionUpdate": "usage_update", "used": 30, "size": 100, "cost": null }),
        ]),
        _ => None,
    }
}

fn session_update(session: &str, update: Json) -> UntypedMessage {
    let mut params = json!({ "sessionId": session });
    params["update"] = update;
    UntypedMessage::new("session/update", params).unwrap_or_else(|_| unreachable!("an object"))
}

impl Bridge {
    fn outer(&self) -> agent_client_protocol::Result<&Outer> {
        self.outer
            .get()
            .ok_or_else(|| agent_client_protocol::Error::invalid_request().data("not initialised"))
    }

    fn inner(&self) -> agent_client_protocol::Result<&Inner> {
        self.inner
            .get()
            .ok_or_else(|| agent_client_protocol::Error::invalid_request().data("not initialised"))
    }

    /// Starts the v1 agent and initialises it with what v2 needs no capability for, and the
    /// client's forms; its answer in v2's shape.
    async fn initialize(
        self: Arc<Self>,
        request: v2::InitializeRequest,
        id: Json,
        cx: Outer,
    ) -> agent_client_protocol::Result<v2::InitializeResponse> {
        let options = lock(&self.options)
            .take()
            .ok_or_else(|| agent_client_protocol::Error::invalid_request().data("initialised once here"))?;
        let _ = self.outer.set(cx);
        {
            let mut state = lock(&self.state);
            state.initialize = id;
            state.takes = options.prompt;
        }
        let (client_io, agent_io) = tokio::io::duplex(1 << 20);
        let (agent_reader, agent_writer) = tokio::io::split(agent_io);
        let agent = v1_agent(options);
        tokio::spawn(agent.connect_to(ByteStreams::new(agent_writer.compat_write(), agent_reader.compat())));
        let (client_reader, client_writer) = tokio::io::split(client_io);
        let (connected, inner) = tokio::sync::oneshot::channel();
        tokio::spawn(Arc::clone(&self).client(
            ByteStreams::new(client_writer.compat_write(), client_reader.compat()),
            connected,
        ));
        let inner = inner
            .await
            .map_err(|_| agent_client_protocol::Error::internal_error())?;
        let _ = self.inner.set(inner.clone());
        let forms = request
            .capabilities
            .elicitation
            .as_ref()
            .is_some_and(|elicitation| elicitation.form.is_some());
        let mut capabilities = v1::ClientCapabilities::new()
            .plan(v1::PlanCapabilities::new())
            .subagents(v1::SubagentCapabilities::new())
            .session(
                v1::ClientSessionCapabilities::new()
                    .notices(v1::NoticeCapabilities::new())
                    .compaction(v1::CompactionCapabilities::new())
                    .config_options(
                        v1::SessionConfigOptionsCapabilities::new().boolean(v1::BooleanConfigOptionCapabilities::new()),
                    ),
            );
        if forms {
            capabilities = capabilities
                .elicitation(v1::ElicitationCapabilities::new().form(v1::ElicitationFormCapabilities::new()));
        }
        let initialize = v1::InitializeRequest::new(ProtocolVersion::V1)
            .client_info(v1::Implementation::new(request.info.name, request.info.version).title(request.info.title))
            .client_capabilities(capabilities);
        let answered = inner.send_request(initialize).block_task().await?;
        serde_json::from_value(initialized(&answered)).map_err(agent_client_protocol::Error::into_internal_error)
    }

    /// The v1 client of the v1 agent: what it streams and asks goes to the client, translated.
    async fn client(
        self: Arc<Self>,
        transport: impl ConnectTo<Client>,
        connected: tokio::sync::oneshot::Sender<Inner>,
    ) -> agent_client_protocol::Result<()> {
        let (on_update, on_request) = (Arc::clone(&self), self);
        Client
            .v1()
            .name("fake-agent v2")
            .on_receive_notification(
                async move |notification: UntypedMessage, _cx| {
                    if notification.method == "auth/status_update" {
                        on_update.outer()?.send_notification(notification)?;
                    } else if notification.method == "session/update"
                        && let Some(session) = notification.params["sessionId"].as_str()
                        && let Some(update) = update_v2(&notification.params["update"])
                    {
                        let ended = on_update.follow(&update);
                        on_update.outer()?.send_notification(session_update(session, update))?;
                        if let Some(child) = ended {
                            on_update.dismiss(&child)?;
                        }
                    }
                    Ok(())
                },
                agent_client_protocol::on_receive_notification!(),
            )
            .on_receive_request(
                async move |request: UntypedMessage, responder: Responder<Json, _>, _cx| {
                    Arc::clone(&on_request).forward(request, responder.into_raw())
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_with(transport, async move |cx: Inner| {
                let _ = connected.send(cx.clone());
                cx.incoming_closed().await;
                Ok(())
            })
            .await
    }

    /// A request of the v1 agent, passed on to the client: answered `cancelled` at once when its
    /// session's turn is being cancelled.
    fn forward(self: Arc<Self>, request: UntypedMessage, reply: Responder<Json>) -> agent_client_protocol::Result<()> {
        let permission = request.method == "session/request_permission";
        let mut params = request.params;
        let session = params["sessionId"].as_str().map(str::to_owned);
        let mut state = lock(&self.state);
        if session
            .as_ref()
            .is_some_and(|session| state.cancelling.contains(session))
        {
            return reply.respond(dismissed(permission));
        }
        if permission {
            params = permission_v2(&params);
        } else if params.get("requestId").is_some_and(|id| !id.is_null()) {
            params["requestId"] = state.initialize.clone();
        }
        let outer = self.outer()?;
        let withdrawn = reply.cancellation();
        let sent = outer.send_request(UntypedMessage::new(&request.method, params)?);
        state.next += 1;
        let number = state.next;
        let blocks = permission
            && session.as_ref().is_some_and(|session| {
                state.running.contains(session) && !state.forwarded.iter().any(|other| other.blocks(session))
            });
        state.forwarded.push(Forwarded {
            number,
            session: session.clone(),
            permission,
            withdraw: sent.cancellation_handle(),
            reply,
        });
        drop(state);
        // The v1 agent withdraws it (`$/cancel_request`): answered "cancelled", withdrawn from
        // the client too.
        let watcher = Arc::clone(&self);
        tokio::spawn(async move {
            withdrawn.cancelled().await;
            let forwarded = {
                let mut state = lock(&watcher.state);
                let at = state.forwarded.iter().position(|forwarded| forwarded.number == number);
                at.map(|at| state.forwarded.remove(at))
            };
            if let Some(forwarded) = forwarded {
                let _ = forwarded.reply.respond(dismissed(forwarded.permission));
                let _ = forwarded.withdraw.cancel();
            }
        });
        if let (true, Some(session)) = (blocks, &session) {
            let update = lock(&self.state).stamp(session, background::state("requires_action", &json!({})));
            outer.send_notification(session_update(session, update))?;
        }
        let bridge = Arc::clone(&self);
        outer.spawn(async move {
            let answer = sent.block_task().await;
            let mut state = lock(&bridge.state);
            let Some(at) = state.forwarded.iter().position(|forwarded| forwarded.number == number) else {
                // Withdrawn: already answered.
                return Ok(());
            };
            let forwarded = state.forwarded.remove(at);
            let resumes = forwarded.session.as_ref().is_some_and(|session| {
                forwarded.permission
                    && state.running.contains(session)
                    && !state.forwarded.iter().any(|other| other.blocks(session))
            });
            drop(state);
            match answer {
                Ok(answer) if forwarded.permission => forwarded.reply.respond(answer)?,
                // An action this version does not know: `cancel`.
                Ok(answer) => forwarded.reply.respond(match answer["action"].as_str() {
                    Some("accept" | "decline" | "cancel") => answer,
                    _ => json!({ "action": "cancel" }),
                })?,
                Err(error) => forwarded.reply.respond_with_error(error)?,
            }
            if let (true, Some(session)) = (resumes, &forwarded.session) {
                let update = lock(&bridge.state).stamp(session, background::state("running", &json!({})));
                bridge.outer()?.send_notification(session_update(session, update))?;
            }
            Ok(())
        })
    }

    /// Follows the children the v1 agent announces: a child told idle (or unknown) is no longer
    /// being cancelled; told idle, `cancelled`, its id (what it still asks is then dismissed).
    fn follow(&self, update: &Json) -> Option<String> {
        if update["sessionUpdate"] != "subagent_update" {
            return None;
        }
        let child = update["sessionId"].as_str()?.to_owned();
        let mut state = lock(&self.state);
        state.children.insert(child.clone());
        match update["state"]["state"].as_str() {
            Some("idle") => {
                state.cancelling.remove(&child);
                (update["state"]["stopReason"] == "cancelled").then_some(child)
            }
            Some("unknown") => {
                state.cancelling.remove(&child);
                None
            }
            _ => None,
        }
    }

    /// `session/cancel`: passed on, then what the session still asks answered `cancelled` and
    /// withdrawn from the client.
    fn cancel(&self, session: &str) -> agent_client_protocol::Result<()> {
        let mut state = lock(&self.state);
        if state.running.contains(session) || state.children.contains(session) {
            state.cancelling.insert(session.to_owned());
        }
        // A background prompt waiting for it: its foreground ends, its background goes on.
        if let Some(waiting) = state.waiting.remove(session) {
            let _ = waiting.send(());
        }
        drop(state);
        self.inner()?
            .send_notification(v1::CancelNotification::new(v1::SessionId::new(session)))?;
        self.dismiss(session)
    }

    /// What `session` still asks: answered `cancelled` to the v1 agent, withdrawn from the client.
    fn dismiss(&self, session: &str) -> agent_client_protocol::Result<()> {
        let mut state = lock(&self.state);
        let (dismissed, kept): (Vec<Forwarded>, Vec<Forwarded>) = std::mem::take(&mut state.forwarded)
            .into_iter()
            .partition(|forwarded| forwarded.session.as_deref() == Some(session));
        state.forwarded = kept;
        drop(state);
        for forwarded in dismissed {
            forwarded.reply.respond(self::dismissed(forwarded.permission))?;
            forwarded.withdraw.cancel()?;
        }
        Ok(())
    }

    /// A request of the client.
    fn request(
        self: Arc<Self>,
        method: &str,
        params: Json,
        responder: Responder<Json, agent_client_protocol::V2>,
    ) -> agent_client_protocol::Result<()> {
        match method {
            "session/prompt" => self.prompt(&params, responder),
            "session/new" => self.new_session(params, responder),
            "session/resume" => self.resume(params, responder),
            "session/set_config_option" => self.set_config_option(params, responder),
            "session/close" => {
                // Its background work stops with it, its children's too: nothing more is told.
                let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
                self.relay(method, params, responder, move |bridge, answer| {
                    let children = format!("{session}-child-");
                    lock(&bridge.state)
                        .background
                        .retain(|other, _| *other != session && !other.starts_with(&children));
                    Ok(answer)
                })
            }
            "session/list" | "session/delete" => self.relay(method, params, responder, |_, answer| Ok(answer)),
            "tool_call/cancel" | "terminal/cancel" => self.cancel_item(method, &params, responder),
            "auth/login" => self.relay("authenticate", params, responder, |_, answer| Ok(answer)),
            "auth/logout" => self.relay("logout", json!({}), responder, |_, answer| Ok(answer)),
            method if super::Auth::answers(method) => self.relay(method, params, responder, |_, answer| Ok(answer)),
            _ => responder.respond_with_error(agent_client_protocol::Error::method_not_found()),
        }
    }

    /// Sends `method` to the v1 agent; its answer, through `then`, goes to the client on the v1
    /// agent's dispatch loop: before anything the agent tells after it, in wire order.
    fn relay(
        self: &Arc<Self>,
        method: &str,
        params: Json,
        responder: Responder<Json, agent_client_protocol::V2>,
        then: impl FnOnce(&Self, Json) -> agent_client_protocol::Result<Json> + Send + 'static,
    ) -> agent_client_protocol::Result<()> {
        let bridge = Arc::clone(self);
        self.inner()?
            .prepare_request(UntypedMessage::new(method, params)?)
            .on_receiving_result(async move |result| {
                let answer = result.and_then(|answer| then(&bridge, answer));
                responder.respond_with_result(answer)
            })
    }

    fn new_session(
        self: &Arc<Self>,
        mut params: Json,
        responder: Responder<Json, agent_client_protocol::V2>,
    ) -> agent_client_protocol::Result<()> {
        if params.get("mcpServers").is_none_or(Json::is_null) {
            params["mcpServers"] = json!([]);
        }
        self.relay("session/new", params, responder, |bridge, mut answer| {
            if let Some(session) = answer["sessionId"].as_str() {
                lock(&bridge.state).sessions.insert(session.to_owned());
            }
            setup_v2(&mut answer);
            Ok(answer)
        })
    }

    /// The session's state is sent before the answer.
    fn resume(
        self: &Arc<Self>,
        mut params: Json,
        responder: Responder<Json, agent_client_protocol::V2>,
    ) -> agent_client_protocol::Result<()> {
        if params.get("replayFrom").is_some_and(|replay| !replay.is_null()) {
            return responder.respond_with_error(invalid("no replay"));
        }
        if params.get("mcpServers").is_none_or(Json::is_null) {
            params["mcpServers"] = json!([]);
        }
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        self.relay("session/resume", params, responder, move |bridge, mut answer| {
            let (current, update) = {
                let mut state = lock(&bridge.state);
                state.sessions.insert(session.clone());
                let current = state.background.get(&session).map_or_default(Background::current);
                let update = state.stamp(&session, background::state(state.current(&session), &json!({})));
                (current, update)
            };
            // Each listed item as it is now, before the state that lists it.
            for item in current {
                bridge.outer()?.send_notification(session_update(&session, item))?;
            }
            bridge.outer()?.send_notification(session_update(&session, update))?;
            setup_v2(&mut answer);
            Ok(answer)
        })
    }

    fn set_config_option(
        self: &Arc<Self>,
        params: Json,
        responder: Responder<Json, agent_client_protocol::V2>,
    ) -> agent_client_protocol::Result<()> {
        let request: v2::SetSessionConfigOptionRequest = match serde_json::from_value(params) {
            Ok(request) => request,
            Err(error) => return responder.respond_with_error(invalid(error.to_string())),
        };
        let value = if let Some(id) = request.value.as_id() {
            v1::SessionConfigOptionValue::value_id(id.0.to_string())
        } else if let Some(value) = request.value.as_bool() {
            v1::SessionConfigOptionValue::boolean(value)
        } else {
            return responder.respond_with_error(invalid("a value of a type this agent does not know"));
        };
        let request = v1::SetSessionConfigOptionRequest::new(
            v1::SessionId::new(request.session_id.0.as_ref()),
            request.config_id.0.to_string(),
            value,
        );
        let params = serde_json::to_value(request).map_err(agent_client_protocol::Error::into_internal_error)?;
        self.relay("session/set_config_option", params, responder, |_, mut answer| {
            setup_v2(&mut answer);
            Ok(answer)
        })
    }

    /// A prompt: checked, inserted (answered with its id), echoed, `running`; the v1 agent's
    /// answer ends it.
    fn prompt(
        self: Arc<Self>,
        params: &Json,
        responder: Responder<Json, agent_client_protocol::V2>,
    ) -> agent_client_protocol::Result<()> {
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let mut state = lock(&self.state);
        if !state.sessions.contains(&session) {
            drop(state);
            return responder
                .respond_with_error(v1::Error::session_not_found(v1::SessionId::new(session.as_str())).into());
        }
        let blocks: Vec<v1::ContentBlock> = match serde_json::from_value(params["prompt"].clone()) {
            Ok(blocks) => blocks,
            Err(error) => return responder.respond_with_error(invalid(error.to_string())),
        };
        if let Err(refused) = refuse_content(&blocks, state.takes) {
            return responder.respond_with_error(invalid(refused));
        }
        state.next += 1;
        let message = format!("user-{}", state.next);
        state.running.insert(session.clone());
        drop(state);
        let outer = self.outer()?.clone();
        responder.respond(json!({ "messageId": message }))?;
        outer.send_notification(session_update(
            &session,
            json!({ "sessionUpdate": "user_message", "messageId": message, "content": params["prompt"] }),
        ))?;
        let running = lock(&self.state).stamp(&session, background::state("running", &json!({})));
        outer.send_notification(session_update(&session, running))?;
        // What only v2 says: patches leaving a field unchanged, or clearing it.
        let text = blocks.first().and_then(|block| match block {
            v1::ContentBlock::Text(text) => Some(text.text.as_str()),
            _ => None,
        });
        if let Some(updates) = text.and_then(patches) {
            for update in updates {
                outer.send_notification(session_update(&session, update))?;
            }
            let idle = {
                let mut state = lock(&self.state);
                state.running.remove(&session);
                state.stamp(
                    &session,
                    background::state("idle", &json!({ "stopReason": "end_turn" })),
                )
            };
            return outer.send_notification(session_update(&session, idle));
        }
        if let Some(prompt) = text.filter(|text| text.starts_with("background-")) {
            return self.background(&session, prompt);
        }
        let turn = self.inner()?.send_request(UntypedMessage::new(
            "session/prompt",
            json!({ "sessionId": session, "prompt": blocks }),
        )?);
        let bridge = Arc::clone(&self);
        outer.clone().spawn(async move {
            let answer = turn.block_task().await;
            let cancelled = {
                let mut state = lock(&bridge.state);
                state.running.remove(&session);
                state.cancelling.remove(&session)
            };
            let idle = match answer {
                Ok(answer) => background::state("idle", &json!({ "stopReason": answer["stopReason"] })),
                Err(_) if cancelled => {
                    json!({ "sessionUpdate": "state_update", "state": "idle", "stopReason": "cancelled" })
                }
                Err(error) => json!({
                    "sessionUpdate": "state_update",
                    "state": "idle",
                    "stopReason": "error",
                    "error": { "code": i32::from(error.code), "message": error.message },
                }),
            };
            let idle = lock(&bridge.state).stamp(&session, idle);
            outer.send_notification(session_update(&session, idle))
        })
    }

    /// Background prompt `prompt` of `session` (see [`background`]), its turn running.
    fn background(self: Arc<Self>, session: &str, prompt: &str) -> agent_client_protocol::Result<()> {
        let outer = self.outer()?.clone();
        let played = lock(&self.state)
            .background
            .entry(session.to_owned())
            .or_default()
            .play(session, prompt);
        let Some(mut played) = played else {
            lock(&self.state).running.remove(session);
            let idle = background::state("idle", &json!({ "stopReason": "refusal" }));
            return outer.send_notification(session_update(session, idle));
        };
        if let Some((child, own)) = played.child.take() {
            lock(&self.state).background.insert(child, own);
        }
        for (about, update) in played.updates {
            outer.send_notification(session_update(&about, update))?;
        }
        let session = session.to_owned();
        let follows = session.clone();
        match played.on_cancel {
            Some(last) => {
                let (cancelled, on_cancel) = tokio::sync::oneshot::channel();
                lock(&self.state).waiting.insert(session.clone(), cancelled);
                let bridge = Arc::clone(&self);
                outer.clone().spawn(async move {
                    let _ = on_cancel.await;
                    {
                        let mut state = lock(&bridge.state);
                        state.running.remove(&session);
                        state.cancelling.remove(&session);
                    }
                    for (about, update) in last {
                        outer.send_notification(session_update(&about, update))?;
                    }
                    Ok(())
                })?;
            }
            None => {
                lock(&self.state).running.remove(&session);
            }
        }
        if !played.later.is_empty() {
            let outer = self.outer()?.clone();
            let (later, go, writes, follow) = (played.later, played.go, played.writes, played.follow);
            tokio::spawn(async move {
                tokio::time::sleep(SHORTLY).await;
                // Until the client says (a test waits for its own work first): a minute at most.
                if let Some(go) = go {
                    exists(&go).await;
                }
                for (path, text) in writes {
                    if let Err(error) = std::fs::write(&path, text) {
                        eprintln!("fake-agent: cannot write {}: {error}", path.display());
                    }
                }
                for (about, update) in later {
                    let _ = outer.send_notification(session_update(&about, update));
                }
                if let Some(follow) = follow {
                    exists(&follow.steps.join("run")).await;
                    if follow.command == "crash" {
                        std::process::exit(3);
                    }
                    let told = if let Some(text) = follow.command.strip_prefix("say ") {
                        background::said(&follow.call, text)
                    } else {
                        let (output, _) = ran(&follow.command);
                        background::ran(&follow.call, &follow.command, &output)
                    };
                    let _ = outer.send_notification(session_update(&follows, told));
                    exists(&follow.steps.join("end")).await;
                    for (about, update) in follow.last {
                        let _ = outer.send_notification(session_update(&about, update));
                    }
                }
            });
        }
        Ok(())
    }

    /// `tool_call/cancel` or `terminal/cancel`: accepted for a listed item that allows it, then
    /// confirmed and the list told again; `-32602` otherwise. A held one waits for its file first
    /// (a minute at most), and is refused if the file reads `refuse`.
    fn cancel_item(
        self: &Arc<Self>,
        method: &str,
        params: &Json,
        responder: Responder<Json, agent_client_protocol::V2>,
    ) -> agent_client_protocol::Result<()> {
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let held = {
            let state = lock(&self.state);
            let id = params["toolCallId"].as_str().or_else(|| params["terminalId"].as_str());
            state
                .background
                .get(&session)
                .zip(id)
                .and_then(|(background, id)| background.held(id))
        };
        let Some(file) = held else {
            return self.answer_cancel(method, params, responder);
        };
        let (bridge, method, params) = (Arc::clone(self), method.to_owned(), params.clone());
        tokio::spawn(async move {
            exists(&file).await;
            let answered = if std::fs::read_to_string(&file).is_ok_and(|text| text.trim() == "refuse") {
                responder.respond_with_error(invalid("refused, as asked"))
            } else {
                bridge.answer_cancel(&method, &params, responder)
            };
            if let Err(error) = answered {
                eprintln!("fake-agent: cannot answer a held cancel: {error}");
            }
        });
        Ok(())
    }

    /// A cancel of [`Bridge::cancel_item`]'s, answered now.
    fn answer_cancel(
        &self,
        method: &str,
        params: &Json,
        responder: Responder<Json, agent_client_protocol::V2>,
    ) -> agent_client_protocol::Result<()> {
        let session = params["sessionId"].as_str().unwrap_or_default().to_owned();
        let confirmed = {
            let mut state = lock(&self.state);
            let current = state.current(&session);
            state.background.get_mut(&session).and_then(|background| {
                if method == "tool_call/cancel" {
                    background.cancel_tool_call(params["toolCallId"].as_str()?, current)
                } else {
                    background.cancel_terminal(params["terminalId"].as_str()?, current)
                }
            })
        };
        let Some(confirmed) = confirmed else {
            return responder.respond_with_error(invalid("unknown, ended, or not cancellable"));
        };
        // Accepted first; the confirmation follows.
        responder.respond(json!({}))?;
        let outer = self.outer()?;
        for update in confirmed {
            outer.send_notification(session_update(&session, update))?;
        }
        Ok(())
    }
}

impl Forwarded {
    /// It is a permission request of `session`: the session's work waits for it.
    fn blocks(&self, session: &str) -> bool {
        self.permission && self.session.as_deref() == Some(session)
    }
}

/// The answer when the user gave none.
fn dismissed(permission: bool) -> Json {
    if permission {
        json!({ "outcome": { "outcome": "cancelled" } })
    } else {
        json!({ "action": "cancel" })
    }
}

/// The v1 agent's answer to `initialize`, in v2's shape.
fn initialized(answered: &v1::InitializeResponse) -> Json {
    let capabilities = &answered.agent_capabilities;
    let marker = |on: bool| if on { json!({}) } else { Json::Null };
    let sessions = &capabilities.session_capabilities;
    let info = answered.agent_info.as_ref();
    let methods: Vec<Json> = answered
        .auth_methods
        .iter()
        .map(|method| match method {
            v1::AuthMethod::Terminal(terminal) => {
                let mut env: Vec<(&String, &String)> = terminal.env.iter().collect();
                env.sort();
                json!({
                    "type": "terminal",
                    "methodId": terminal.id.0,
                    "name": terminal.name,
                    "description": terminal.description,
                    "args": terminal.args,
                    "env": env.into_iter().map(|(name, value)| json!({ "name": name, "value": value })).collect::<Vec<_>>(),
                })
            }
            other => json!({
                "type": "agent",
                "methodId": other.id().0,
                "name": other.name(),
                "description": other.description(),
            }),
        })
        .collect();
    let mut initialized = json!({
        "protocolVersion": 2,
        "info": {
            "name": info.map_or("fake-agent", |info| info.name.as_str()),
            "title": info.and_then(|info| info.title.clone()),
            "version": info.map_or("0", |info| info.version.as_str()),
        },
        "capabilities": {
            "session": {
                "prompt": {
                    "image": marker(capabilities.prompt_capabilities.image),
                    "audio": marker(capabilities.prompt_capabilities.audio),
                    "embeddedContext": marker(capabilities.prompt_capabilities.embedded_context),
                },
                "delete": marker(sessions.delete.is_some()),
                "systemPrompt": marker(sessions.system_prompt.is_some()),
                "additionalDirectories": marker(sessions.additional_directories.is_some()),
            },
        },
        "authMethods": methods,
    });
    // Its sign-in state and providers, as the v1 agent advertised them.
    if let Some(status) = capabilities.auth.status.as_ref() {
        initialized["capabilities"]["auth"] = json!({ "status": status });
    }
    if let Some(providers) = capabilities.providers.as_ref() {
        initialized["capabilities"]["providers"] = json!(providers);
    }
    initialized
}

/// A setup answer's config options in v2's shape.
fn setup_v2(answer: &mut Json) {
    if let Some(answer) = answer.as_object_mut() {
        answer.remove("modes");
        if let Some(Json::Array(options)) = answer.remove("configOptions") {
            answer.insert(
                "configOptions".to_owned(),
                Json::Array(options.iter().map(config_option_v2).collect()),
            );
        }
    }
}

/// `id` is `configId`, `group` is `groupId`.
fn config_option_v2(option: &Json) -> Json {
    let mut option = option.clone();
    if let Some(object) = option.as_object_mut() {
        if let Some(id) = object.remove("id") {
            object.insert("configId".to_owned(), id);
        }
        if let Some(Json::Array(groups)) = object.get_mut("options") {
            for group in groups {
                if let Some(group) = group.as_object_mut()
                    && let Some(id) = group.remove("group")
                {
                    group.insert("groupId".to_owned(), id);
                }
            }
        }
    }
    option
}

/// A v1 permission request in v2's shape: the tool call's title as the request's, the tool call
/// as its subject.
fn permission_v2(params: &Json) -> Json {
    let tool_call = tool_call_v2(&params["toolCall"]);
    json!({
        "sessionId": params["sessionId"],
        "title": params["toolCall"]["title"].as_str().unwrap_or("Allow this?"),
        "subject": { "type": "tool_call", "toolCall": tool_call },
        "options": params["options"],
    })
}

/// A v1 tool call (or patch) in v2's shape: its diffs as changes and a patch.
fn tool_call_v2(call: &Json) -> Json {
    let mut call = call.clone();
    if let Some(Json::Array(content)) = call.get_mut("content") {
        for item in content {
            if item["type"] == "diff" {
                *item = diff_v2(item);
            }
        }
    }
    call
}

/// A v1 diff (`path`, `oldText`, `newText`) as `changes` and a `git_patch`.
fn diff_v2(diff: &Json) -> Json {
    let path = diff["path"].as_str().unwrap_or_default();
    let old = diff["oldText"].as_str();
    let new = diff["newText"].as_str().unwrap_or_default();
    let (operation, from) = match old {
        Some(_) => ("modify", path),
        None => ("add", "/dev/null"),
    };
    let old_lines: Vec<&str> = old.unwrap_or_default().lines().collect();
    let new_lines: Vec<&str> = new.lines().collect();
    let mut text = format!(
        "diff --git {path} {path}\n--- {from}\n+++ {path}\n@@ -1,{} +1,{} @@\n",
        old_lines.len(),
        new_lines.len()
    );
    for line in old_lines {
        let _ = writeln!(text, "-{line}");
    }
    for line in new_lines {
        let _ = writeln!(text, "+{line}");
    }
    json!({
        "type": "diff",
        "changes": [{ "operation": operation, "path": path, "fileType": "text" }],
        "patch": { "format": "git_patch", "text": text },
    })
}

/// A v1 session update in v2's shape; `None` for one v2 does not have (`current_mode_update`).
fn update_v2(update: &Json) -> Option<Json> {
    let mut update = update.clone();
    match update["sessionUpdate"].as_str().unwrap_or_default() {
        "tool_call" => {
            // Created whole: v1's `tool_call` has every field, empty lists included.
            update = tool_call_v2(&update);
            update["sessionUpdate"] = json!("tool_call_update");
            for list in ["content", "locations"] {
                if update.get(list).is_none() {
                    update[list] = json!([]);
                }
            }
            if update.get("status").is_none() {
                update["status"] = json!("pending");
            }
        }
        "tool_call_update" => update = tool_call_v2(&update),
        "plan" => {
            let entries = update["entries"].clone();
            update = json!({
                "sessionUpdate": "plan_update",
                "plan": { "type": "items", "planId": "plan", "entries": entries },
            });
        }
        "config_option_update" => {
            if let Some(Json::Array(options)) = update.get_mut("configOptions") {
                for option in options {
                    *option = config_option_v2(option);
                }
            }
        }
        "available_commands_update" => {
            if let Some(Json::Array(commands)) = update.get_mut("availableCommands") {
                for command in commands {
                    command["type"] = json!("command");
                    if let Some(input) = command.get_mut("input")
                        && input.is_object()
                    {
                        input["type"] = json!("text");
                    }
                }
            }
        }
        // v1 tells the whole usage; a v2 patch leaving the cost out would keep the one before.
        "usage_update" => {
            if update.get("cost").is_none() {
                update["cost"] = Json::Null;
            }
        }
        "current_mode_update" => return None,
        _ => {}
    }
    Some(update)
}

/// Answers `initialize` with `answer` (`{"result": …}` or `{"error": …}`), then reads until the
/// client hangs up.
pub(crate) async fn answer_initialize<R, W>(reader: R, writer: W, answer: Json) -> agent_client_protocol::Result<()>
where
    R: AsyncRead + Send + 'static,
    W: AsyncWrite + Send + 'static,
{
    let mut lines = BufReader::new(Box::pin(reader)).lines();
    let mut writer = Box::pin(writer);
    while let Some(line) = lines
        .next_line()
        .await
        .map_err(agent_client_protocol::Error::into_internal_error)?
    {
        let Ok(message) = serde_json::from_str::<Json>(&line) else {
            continue;
        };
        if message["method"] == "initialize" {
            let mut response = json!({ "jsonrpc": "2.0", "id": message["id"] });
            if let (Some(response), Some(answer)) = (response.as_object_mut(), answer.as_object()) {
                response.extend(answer.clone());
            }
            let mut line = response.to_string();
            line.push('\n');
            writer
                .write_all(line.as_bytes())
                .await
                .map_err(agent_client_protocol::Error::into_internal_error)?;
            writer
                .flush()
                .await
                .map_err(agent_client_protocol::Error::into_internal_error)?;
        }
    }
    Ok(())
}
