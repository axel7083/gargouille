//! What the agent asks the user, waiting for the answer, and the session states around it: a turn
//! is `Running`, `RequiresAction` while a request of its session waits, `Idle` once it ends.
//! Protocol-free: an adapter registers each request with how to answer it on the wire.
//!
//! A request closes when the user answers it, when the turn is cancelled or the session stops
//! (answered "cancelled"), or when the agent withdraws it; [`Update::RequestClosed`] tells which.
//! The user's answer is told first ([`Update::RequestAnswered`]), before it is sent: in the one
//! stream of events, before anything the agent says after reading it.
//! One arriving once its turn is cancelled, or once the agent stopped, is answered "cancelled" at
//! once and only told closed: the user never sees it.
//!
//! What goes by is followed too: each session's config options, as last told, and the tool calls
//! of its turn not yet ended, which cancelling the turn reports cancelled.
//!
//! So are sub-agents: each child a session announced (`Update::Subagent`), with its parent (the
//! first announcement's session, for good) and whether it may be cancelled, as last told. An
//! announcement on a session opened here or a child is refused, not given on, when it names its
//! own session, a session opened here, an ancestor, or a child of another parent, or a new child
//! once [`MAX_SUBAGENTS`] are followed. One on a session neither opened here nor a child (the one
//! being opened, say) is given on, not followed. A child is never prompted: its requests never
//! make a turn `RequiresAction` (its parent tells its state). Its work cancelled here, it stays
//! being cancelled until its parent tells it idle (or its state unknown): what it asks meanwhile
//! is answered "cancelled" unseen. Its work cancelled, here or by the agent (its parent tells it
//! idle, `cancelled`), what it asks is answered "cancelled" and its tool calls not yet ended are
//! told cancelled; idle, they are forgotten.
//!
//! Over ACP v2 the agent tells its sessions' states and withdraws what it no longer needs
//! ([`Requests::told_by_the_agent`]): no state is inferred, and cancelling a turn (or a child's
//! work) answers nothing for the user: only the tool calls not yet ended are told cancelled, as a
//! hint the agent's own updates replace. A turn failing without the agent saying it ended (it
//! stopped, crashed) is told idle, `error`, when the agent last told it running.
//!
//! Background work (ACP v2 only) is followed per session ([`Work`]): the latest list the agent
//! gave, whether it ever gave one, the tool calls not ended that may be cancelled or show a
//! terminal, the terminals not exited that may be stopped, and what of the list ended since. A
//! child's list its parent mirrors in an announcement ([`SubagentUpdate::background`]) counts
//! only once the announcement is accepted: refused, it is not given on, its list with it (a
//! session never writes the list of another than its own child). A list is given on only once
//! the agent reported one, and only when it changes (a mirrored one the same as before is dropped
//! from the announcement); an agent that reported one and then leaves it out (ACP says it must
//! not) is told not reporting ([`Update::Background`] `None`), logged: what runs is not known
//! until it lists again.
//! Cancelling a turn (or a child's work) skips the tool calls in the session's latest list and
//! those showing a listed terminal, which keep running; while the list is not known after having
//! been reported, none is told cancelled (foreground and background cannot be told apart). A
//! session closed (the agent answered) has what its tree listed and did not end told stopped:
//! tool calls cancelled, terminals exited with nothing known of how, the list emptied. Work not
//! listed is never told abandoned: the agent says what ends.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use gargouille_model::agent::{
    AgentFailure, AnswerError, BackgroundWork, CloseReason, ConfigOption, Event, ExitStatus, MAX_SUBAGENTS, Patch,
    PermissionAnswer, PermissionRequest, Question, QuestionAnswer, RequestId, SessionId, SessionState, StopReason,
    SubagentState, SubagentStop, SubagentUpdate, TerminalCapabilities, TerminalUpdate, ToolCall, ToolCapabilities,
    ToolContent, ToolStatus, TurnError, Update,
};
use tokio::sync::oneshot;

use crate::{Error, Result, lock};

/// How many tool calls (or terminals) of a session are followed at most for what they allow and
/// show: a runaway agent does not fill the memory. Beyond, a new one is not followed (it cannot
/// be cancelled here).
const MAX_FOLLOWED: usize = 4096;

/// Where what an agent streams goes.
pub(crate) type OnEvent = Arc<dyn Fn(Event) + Send + Sync>;

/// A request, as the user is asked it.
pub(crate) enum Asked {
    Permission(PermissionRequest),
    Question(Question),
}

/// An answer, as the adapter sends it: the user's, or "cancelled" when the user gave none.
pub(crate) use gargouille_model::agent::RequestAnswer as Answer;

/// Sends an answer to the agent.
pub(crate) type Reply = Box<dyn FnOnce(Answer) + Send>;

/// The requests waiting, and the sessions whose turn runs.
pub(crate) struct Requests {
    on_event: OnEvent,
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    pending: BTreeMap<RequestId, Pending>,
    running: HashSet<SessionId>,
    /// The sessions whose running turn was cancelled, until it ends.
    cancelling: HashSet<SessionId>,
    /// Closed for good ([`CloseReason::Stopped`]): nothing can answer any more.
    stopped: bool,
    /// Each session's config options, as last told.
    config: HashMap<SessionId, Vec<ConfigOption>>,
    /// The tool calls of each session's turn not yet ended, in the order they started; forgotten
    /// when a turn starts or ends (a child's: when it is told idle).
    unfinished: HashMap<SessionId, Vec<String>>,
    /// The sessions opened or resumed here: never anyone's child.
    roots: HashSet<SessionId>,
    /// Each child announced, as last told.
    children: HashMap<SessionId, Child>,
    /// The agent tells the sessions' states and withdraws its requests (ACP v2): nothing inferred.
    told: bool,
    /// Over ACP v2, the sessions the agent last told running or requiring action.
    active: HashSet<SessionId>,
    /// Each session's background work, and what of its own it allows (ACP v2).
    work: HashMap<SessionId, Work>,
}

/// A session's background work as the agent tells it, and what its tool calls and terminals
/// allow.
#[derive(Default)]
struct Work {
    /// The agent gave a list for the session, once at least: from then on it must give one on
    /// every state.
    reported: bool,
    /// The latest list; `None`: not reported (now).
    listed: Option<Vec<BackgroundWork>>,
    /// What of `listed` ended since it was given: a tool call's final status, a terminal's exit.
    ended: HashSet<BackgroundWork>,
    /// The tool calls not ended that may be cancelled or show terminals.
    calls: HashMap<String, Call>,
    /// The terminals not exited that may be stopped.
    terminals: HashSet<String>,
}

/// A tool call not ended, as last told.
#[derive(Default)]
struct Call {
    cancel: bool,
    /// The terminals it shows.
    terminals: Vec<String>,
}

impl Work {
    fn lists(&self, item: &BackgroundWork) -> bool {
        self.listed.as_ref().is_some_and(|listed| listed.contains(item))
    }

    /// Whether tool call `id` is background work: listed, or showing a listed terminal.
    fn in_background(&self, id: &str) -> bool {
        self.lists(&BackgroundWork::ToolCall(id.to_owned()))
            || self.calls.get(id).is_some_and(|call| {
                call.terminals
                    .iter()
                    .any(|terminal| self.lists(&BackgroundWork::Terminal(terminal.clone())))
            })
    }

    /// A new list, or none: whether it is given on (it changes what was told).
    fn list(&mut self, session: &SessionId, listed: Option<&Vec<BackgroundWork>>) -> bool {
        match (self.reported, listed) {
            // Never reported: nothing to tell.
            (false, None) => return false,
            (true, listed) if self.listed.as_ref() == listed => return false,
            (true, None) => {
                tracing::warn!(%session, "the agent no longer lists its background work: not known until it does");
            }
            _ => {}
        }
        self.reported = true;
        self.listed = listed.cloned();
        match &self.listed {
            Some(listed) => self.ended.retain(|item| listed.contains(item)),
            None => self.ended.clear(),
        }
        true
    }

    /// Follows tool call `call`: what it allows and shows while not ended.
    fn tool_call(&mut self, call: &ToolCall) {
        if call.status.is_some_and(ToolStatus::is_final) {
            self.calls.remove(&call.id);
            let item = BackgroundWork::ToolCall(call.id.clone());
            if self.lists(&item) {
                self.ended.insert(item);
            }
            return;
        }
        let shows = |content: &[ToolContent]| -> Vec<String> {
            content
                .iter()
                .filter_map(|content| match content {
                    ToolContent::Terminal(id) => Some(id.clone()),
                    _ => None,
                })
                .collect()
        };
        if call.capabilities.is_none() && call.content.is_none() && call.appended.is_empty() {
            return;
        }
        let followed = self.calls.len();
        let entry = self.calls.entry(call.id.clone());
        let known = matches!(entry, std::collections::hash_map::Entry::Occupied(_));
        if !known && followed >= MAX_FOLLOWED {
            tracing::warn!(id = %call.id, "too many tool calls followed: this one cannot be cancelled here");
            return;
        }
        let followed = entry.or_default();
        if let Some(ToolCapabilities { cancel }) = call.capabilities {
            followed.cancel = cancel;
        }
        if let Some(content) = &call.content {
            followed.terminals = shows(content);
        }
        followed.terminals.extend(shows(&call.appended));
        if !followed.cancel && followed.terminals.is_empty() {
            self.calls.remove(&call.id);
        }
    }

    /// Follows terminal `terminal`: whether it may be stopped while it runs.
    fn terminal(&mut self, terminal: &TerminalUpdate) {
        let item = BackgroundWork::Terminal(terminal.id.clone());
        match &terminal.exit {
            Patch::Set(_) => {
                self.terminals.remove(&terminal.id);
                if self.lists(&item) {
                    self.ended.insert(item);
                }
                return;
            }
            Patch::Cleared => {
                self.ended.remove(&item);
            }
            Patch::Unchanged => {}
        }
        match &terminal.capabilities {
            Patch::Set(TerminalCapabilities { cancel: true }) => {
                if self.terminals.len() < MAX_FOLLOWED {
                    self.terminals.insert(terminal.id.clone());
                } else {
                    tracing::warn!(id = %terminal.id, "too many terminals followed: this one cannot be stopped here");
                }
            }
            Patch::Set(_) | Patch::Cleared => {
                self.terminals.remove(&terminal.id);
            }
            Patch::Unchanged => {}
        }
    }

    /// What the session listed and did not end, told stopped (its session closed): tool calls
    /// cancelled (those showing a listed terminal too), each once, terminals exited, nothing known
    /// of how; then the list emptied, when it was not.
    fn stopped<'a>(&'a self, session: &SessionId) -> Vec<Event> {
        let Some(listed) = &self.listed else {
            return Vec::new();
        };
        let on = |update| Event {
            session: Some(session.clone()),
            update,
        };
        // Each tool call told once: listed and showing a listed terminal, or showing several.
        let mut told: HashSet<&str> = HashSet::new();
        let mut cancelled = |id: &'a str| {
            told.insert(id).then(|| {
                on(Update::ToolCall(ToolCall {
                    id: id.to_owned(),
                    status: Some(ToolStatus::Cancelled),
                    capabilities: Some(ToolCapabilities::default()),
                    ..ToolCall::default()
                }))
            })
        };
        let mut events = Vec::new();
        for item in listed.iter().filter(|item| !self.ended.contains(*item)) {
            match item {
                BackgroundWork::ToolCall(id) => events.extend(cancelled(id)),
                BackgroundWork::Terminal(id) => {
                    events.push(on(Update::Terminal(TerminalUpdate {
                        id: id.clone(),
                        exit: Patch::Set(ExitStatus::default()),
                        capabilities: Patch::Set(TerminalCapabilities::default()),
                        ..TerminalUpdate::default()
                    })));
                    let mut showing: Vec<&String> = self
                        .calls
                        .iter()
                        .filter(|(_, call)| call.terminals.contains(id))
                        .map(|(call, _)| call)
                        .collect();
                    showing.sort();
                    events.extend(showing.into_iter().filter_map(|call| cancelled(call)));
                }
                // A child stops with its parent: its own list says what it ran.
                BackgroundWork::Subagent(_) | BackgroundWork::Other { .. } => {}
            }
        }
        // Already empty: not told again.
        if !listed.is_empty() {
            events.push(on(Update::Background(Some(Vec::new()))));
        }
        events
    }
}

/// A child session, as its parent last told.
struct Child {
    /// The session that announced it: never changes.
    parent: SessionId,
    /// It may be cancelled.
    cancel: bool,
}

impl Inner {
    /// Whether `outer`, a session opened here or a child of one, may announce `child`: not
    /// itself, not a session opened here, not one of its ancestors, not another's child; a new
    /// child only while fewer than [`MAX_SUBAGENTS`] are followed.
    fn may_announce(&self, outer: &SessionId, child: &SessionId) -> bool {
        if child == outer || self.roots.contains(child) {
            return false;
        }
        if let Some(known) = self.children.get(child) {
            return &known.parent == outer;
        }
        if self.children.len() >= MAX_SUBAGENTS {
            return false;
        }
        // Not an ancestor of `outer` (it would make a cycle). Parents are set once, before their
        // children: the walk ends.
        let mut at = outer;
        while let Some(Child { parent, .. }) = self.children.get(at) {
            if parent == child {
                return false;
            }
            at = parent;
        }
        true
    }

    /// `outer` announced `update`, accepted: what is followed of the child. Gives the child and
    /// whether its work was cancelled when its state ends it, and whether the list it mirrors is
    /// the same as before (not given on again).
    fn announced(&mut self, outer: &SessionId, update: &SubagentUpdate) -> (Option<(SessionId, bool)>, bool) {
        let child = self.children.entry(update.child.clone()).or_insert_with(|| Child {
            parent: outer.clone(),
            cancel: false,
        });
        match &update.capabilities {
            Patch::Set(capabilities) => child.cancel = capabilities.cancel,
            Patch::Cleared => child.cancel = false,
            Patch::Unchanged => {}
        }
        // Being cancelled until its work is done: a `running` or `requires_action` told meanwhile
        // was on its way before the cancel was read.
        let mut ended = None;
        match &update.state {
            Patch::Set(SubagentState::Idle { stop_reason }) => {
                self.cancelling.remove(&update.child);
                let cancelled = stop_reason == &Some(SubagentStop::Reason(StopReason::Cancelled));
                ended = Some((update.child.clone(), cancelled));
            }
            Patch::Set(SubagentState::Unknown) => {
                self.cancelling.remove(&update.child);
            }
            _ => {}
        }
        // Its list, mirrored: followed only now the announcement is accepted, and given on only
        // when it changes.
        let mirrored_again = update.background.as_ref().is_some_and(|listed| {
            !self
                .work
                .entry(update.child.clone())
                .or_default()
                .list(&update.child, Some(listed))
        });
        (ended, mirrored_again)
    }

    /// `session`'s descendants, children first.
    fn descendants(&self, session: &SessionId) -> Vec<SessionId> {
        let mut found: Vec<SessionId> = Vec::new();
        let mut next = 0;
        let mut parent = session.clone();
        loop {
            found.extend(
                self.children
                    .iter()
                    .filter(|(_, child)| child.parent == parent)
                    .map(|(id, _)| id.clone()),
            );
            let Some(following) = found.get(next) else {
                return found;
            };
            parent = following.clone();
            next += 1;
        }
    }
}

struct Pending {
    asked: Asked,
    reply: Reply,
    /// Dropped with the request: ends the adapter's watch for a withdrawal.
    _gone: oneshot::Sender<()>,
}

impl Asked {
    fn id(&self) -> RequestId {
        match self {
            Self::Permission(request) => request.id,
            Self::Question(question) => question.id,
        }
    }

    fn session(&self) -> Option<&SessionId> {
        match self {
            Self::Permission(request) => Some(&request.session),
            Self::Question(question) => question.session.as_ref(),
        }
    }

    /// The answer when the user did not give one: "cancelled".
    fn dismissed(&self) -> Answer {
        match self {
            Self::Permission(_) => Answer::Permission(PermissionAnswer::Cancelled),
            Self::Question(_) => Answer::Question(QuestionAnswer::Cancel),
        }
    }
}

/// A new id, unique in the process.
pub(crate) fn next_id() -> RequestId {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    RequestId(NEXT.fetch_add(1, Ordering::Relaxed))
}

impl Requests {
    pub(crate) fn new(on_event: OnEvent) -> Arc<Self> {
        Arc::new(Self {
            on_event,
            inner: Mutex::new(Inner::default()),
        })
    }

    /// The agent tells the sessions' states and withdraws its requests (ACP v2): from now on,
    /// nothing is inferred.
    pub(crate) fn told_by_the_agent(&self) {
        lock(&self.inner).told = true;
    }

    /// Gives `event` on, in order with the states; follows the config options and tool calls it
    /// tells. An announcement refused is not given on.
    pub(crate) fn emit(&self, mut event: Event) {
        let mut inner = lock(&self.inner);
        if let (Some(session), Update::State(state)) = (&event.session, &event.update)
            && inner.told
        {
            if matches!(state, SessionState::Running | SessionState::RequiresAction) {
                inner.active.insert(session.clone());
            } else {
                inner.active.remove(session);
            }
        }
        // Background work: a list given on only when it changes.
        if let Some(session) = &event.session {
            match &event.update {
                Update::Background(listed) => {
                    if !inner
                        .work
                        .entry(session.clone())
                        .or_default()
                        .list(session, listed.as_ref())
                    {
                        return;
                    }
                }
                Update::ToolCall(call) => inner.work.entry(session.clone()).or_default().tool_call(call),
                Update::Terminal(terminal) => inner.work.entry(session.clone()).or_default().terminal(terminal),
                _ => {}
            }
        }
        // What a child's state ends, once the event is given on.
        let mut ended = None;
        // The child's list mirrored in an accepted announcement is the same as before.
        let mut mirrored_again = false;
        if let Some(session) = &event.session {
            let known = inner.roots.contains(session) || inner.children.contains_key(session);
            match &event.update {
                // On a session not known here (yet: the one being opened, say): given on, not
                // followed; whoever listens decides.
                Update::Subagent(update) if !known => {
                    tracing::debug!(%session, child = %update.child, "a sub-agent announced on a session not followed");
                }
                Update::Subagent(update) if !inner.may_announce(session, &update.child) => {
                    tracing::warn!(%session, child = %update.child, "a sub-agent announcement refused");
                    return;
                }
                Update::Subagent(update) => (ended, mirrored_again) = inner.announced(session, update),
                Update::ConfigOptions(options) => {
                    inner.config.insert(session.clone(), options.clone());
                }
                Update::ToolCall(ToolCall {
                    id,
                    status: Some(status),
                    ..
                }) => {
                    let unfinished = inner.unfinished.entry(session.clone()).or_default();
                    let known = unfinished.iter().position(|other| other == id);
                    match (status.is_final(), known) {
                        (true, Some(at)) => {
                            unfinished.remove(at);
                        }
                        (false, None) => unfinished.push(id.clone()),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if mirrored_again && let Update::Subagent(update) = &mut event.update {
            update.background = None;
        }
        (self.on_event)(event);
        match ended {
            // Over v2 the agent withdraws what it asked: its tool calls only.
            Some((child, true)) if inner.told => self.cancel_tool_calls(&mut inner, &child),
            // As if cancelled here: what it asks answered "cancelled", its tool calls cancelled.
            Some((child, true)) => {
                self.close_where(
                    &mut inner,
                    |asked| asked.session() == Some(&child),
                    CloseReason::TurnCancelled,
                );
                self.cancel_tool_calls(&mut inner, &child);
            }
            Some((child, false)) => {
                inner.unfinished.remove(&child);
            }
            None => {}
        }
    }

    /// `session` is opened or resumed here: never anyone's child.
    pub(crate) fn root(&self, session: &SessionId) {
        lock(&self.inner).roots.insert(session.clone());
    }

    /// Whether `session` is a child announced here.
    pub(crate) fn is_child(&self, session: &SessionId) -> bool {
        lock(&self.inner).children.contains_key(session)
    }

    /// What `session`'s descendants allowed is forgotten (it is resumed): none may be cancelled
    /// until told again.
    pub(crate) fn forget_children(&self, session: &SessionId) {
        let mut inner = lock(&self.inner);
        for child in inner.descendants(session) {
            if let Some(child) = inner.children.get_mut(&child) {
                child.cancel = false;
            }
        }
    }

    /// Cancels the work of `child`, a child that may be cancelled, as [`Requests::cancel_turn`];
    /// refused otherwise, nothing sent.
    pub(crate) fn cancel_child(&self, child: &SessionId, send_cancel: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut inner = lock(&self.inner);
        if !inner.children.get(child).is_some_and(|known| known.cancel) {
            return Err(AgentFailure::Unsupported {
                what: format!("cancelling {child}: the agent does not allow it"),
            }
            .into());
        }
        self.cancel_locked(&mut inner, child, send_cancel)
    }

    /// `session`'s config options, as last told; `None` before any.
    pub(crate) fn config_options(&self, session: &SessionId) -> Option<Vec<ConfigOption>> {
        lock(&self.inner).config.get(session).cloned()
    }

    /// Cancels the turn of `session`, all under one lock: no request of it is shown meanwhile.
    /// Every request of it until the turn ends is answered "cancelled" unseen; `send_cancel`
    /// sends `session/cancel`; then each request of it waiting is answered "cancelled" and closed
    /// ([`CloseReason::TurnCancelled`]), and each of its tool calls not yet ended is told
    /// [`ToolStatus::Cancelled`]. What the agent tells about them afterwards still goes by.
    /// Gives what `send_cancel` gave.
    pub(crate) fn cancel_turn(&self, session: &SessionId, send_cancel: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut inner = lock(&self.inner);
        self.cancel_locked(&mut inner, session, send_cancel)
    }

    /// [`Requests::cancel_turn`], `inner` locked. A child's work counts as running until it is
    /// told a state again.
    fn cancel_locked(
        &self,
        inner: &mut Inner,
        session: &SessionId,
        send_cancel: impl FnOnce() -> Result<()>,
    ) -> Result<()> {
        if inner.told {
            let sent = send_cancel();
            self.cancel_tool_calls(inner, session);
            return sent;
        }
        if inner.running.contains(session) || inner.children.contains_key(session) {
            inner.cancelling.insert(session.clone());
        }
        let sent = send_cancel();
        self.close_where(
            inner,
            |asked| asked.session() == Some(session),
            CloseReason::TurnCancelled,
        );
        self.cancel_tool_calls(inner, session);
        sent
    }

    /// Each tool call of `session`'s turn not yet ended is told [`ToolStatus::Cancelled`], but its
    /// background work (ACP v2): listed, or showing a listed terminal, it keeps running. While the
    /// agent's list is not known (it stopped giving it), none is.
    fn cancel_tool_calls(&self, inner: &mut Inner, session: &SessionId) {
        if inner
            .work
            .get(session)
            .is_some_and(|work| work.reported && work.listed.is_none())
        {
            // Still not ended: a cancel once the list is known again marks them.
            tracing::debug!(%session, "background work not known: no tool call told cancelled");
            return;
        }
        let unfinished = inner.unfinished.remove(session).unwrap_or_default();
        let work = inner.work.get(session);
        for id in unfinished {
            if work.is_some_and(|work| work.in_background(&id)) {
                continue;
            }
            (self.on_event)(Event {
                session: Some(session.clone()),
                update: Update::ToolCall(ToolCall {
                    id,
                    status: Some(ToolStatus::Cancelled),
                    ..ToolCall::default()
                }),
            });
        }
    }

    /// `session` is closed or deleted, and its descendants with it: what they still ask is
    /// answered "cancelled" and closed ([`CloseReason::Stopped`]), and what is followed about them
    /// forgotten, but their background work: until the agent answered ([`Requests::work_stopped`],
    /// [`Requests::forget_work`]). The sessions of the tree, the session last.
    pub(crate) fn session_ended(&self, session: &SessionId) -> Vec<SessionId> {
        let mut inner = lock(&self.inner);
        let mut ended = inner.descendants(session);
        ended.push(session.clone());
        self.close_where(
            &mut inner,
            |asked| asked.session().is_some_and(|asked| ended.contains(asked)),
            CloseReason::Stopped,
        );
        for session in &ended {
            inner.config.remove(session);
            inner.unfinished.remove(session);
            inner.cancelling.remove(session);
            inner.children.remove(session);
            inner.active.remove(session);
        }
        inner.roots.remove(session);
        ended
    }

    /// The sessions of `session`'s tree, `session` last.
    pub(crate) fn tree(&self, session: &SessionId) -> Vec<SessionId> {
        let inner = lock(&self.inner);
        let mut tree = inner.descendants(session);
        tree.push(session.clone());
        tree
    }

    /// `sessions` were closed (the agent answered): what they listed and did not end is told
    /// stopped (see [`Work::stopped`]), and their background work forgotten.
    pub(crate) fn work_stopped(&self, sessions: &[SessionId]) {
        let mut inner = lock(&self.inner);
        for session in sessions {
            if let Some(work) = inner.work.remove(session) {
                for event in work.stopped(session) {
                    (self.on_event)(event);
                }
            }
        }
    }

    /// What is followed of `sessions`' background work is forgotten (deleted, or not closed).
    pub(crate) fn forget_work(&self, sessions: &[SessionId]) {
        let mut inner = lock(&self.inner);
        for session in sessions {
            inner.work.remove(session);
        }
    }

    /// Whether tool call `id` of `session` may be cancelled on its own now (it allows it and has
    /// not ended).
    pub(crate) fn may_cancel_tool_call(&self, session: &SessionId, id: &str) -> bool {
        lock(&self.inner)
            .work
            .get(session)
            .is_some_and(|work| work.calls.get(id).is_some_and(|call| call.cancel))
    }

    /// Whether terminal `id` of `session` may be stopped now (it allows it and has not exited).
    pub(crate) fn may_cancel_terminal(&self, session: &SessionId, id: &str) -> bool {
        lock(&self.inner)
            .work
            .get(session)
            .is_some_and(|work| work.terminals.contains(id))
    }

    /// A turn of `session` starts: `Running` (over v2, when the agent says).
    pub(crate) fn turn_started(&self, session: &SessionId) {
        let mut inner = lock(&self.inner);
        if inner.told {
            inner.unfinished.remove(session);
            return;
        }
        inner.running.insert(session.clone());
        inner.cancelling.remove(session);
        inner.unfinished.remove(session);
        self.state(session, SessionState::Running);
    }

    /// The turn of `session` ended: `Idle`, with what failed when it failed. A tool call it left
    /// unfinished is not the next turn's. Over v2 the agent told it, unless the turn failed while
    /// the agent last told it running (it stopped or crashed).
    pub(crate) fn turn_ended(&self, session: &SessionId, stop_reason: StopReason, error: Option<TurnError>) {
        let mut inner = lock(&self.inner);
        inner.unfinished.remove(session);
        if inner.told {
            if stop_reason == StopReason::Error && inner.active.remove(session) {
                self.state(session, SessionState::Idle { stop_reason, error });
            }
            return;
        }
        inner.running.remove(session);
        inner.cancelling.remove(session);
        self.state(session, SessionState::Idle { stop_reason, error });
    }

    /// Shows `asked` to the user, and its session `RequiresAction` during a turn; `reply` sends
    /// the answer. The receiver ends when the request closes: at once when its turn is cancelled
    /// or the agent stopped, answered "cancelled" without showing it.
    pub(crate) fn ask(&self, asked: Asked, reply: Reply) -> oneshot::Receiver<()> {
        let (gone, closed) = oneshot::channel();
        let mut inner = lock(&self.inner);
        let session = asked.session().cloned();
        let late = if inner.stopped {
            Some(CloseReason::Stopped)
        } else {
            session
                .as_ref()
                .filter(|session| inner.cancelling.contains(*session))
                .map(|_| CloseReason::TurnCancelled)
        };
        if let Some(why) = late {
            // Never shown: its session's state is unchanged.
            let id = asked.id();
            reply(asked.dismissed());
            (self.on_event)(Event {
                session,
                update: Update::RequestClosed { id, why },
            });
            return closed;
        }
        let update = match &asked {
            Asked::Permission(request) => Update::PermissionRequested(request.clone()),
            Asked::Question(question) => Update::QuestionAsked(question.clone()),
        };
        (self.on_event)(Event {
            session: session.clone(),
            update,
        });
        if let Some(session) = session.filter(|session| {
            !inner.told
                && inner.running.contains(session)
                && !inner
                    .pending
                    .values()
                    .any(|other| other.asked.session() == Some(session))
        }) {
            self.state(&session, SessionState::RequiresAction);
        }
        inner.pending.insert(
            asked.id(),
            Pending {
                asked,
                reply,
                _gone: gone,
            },
        );
        closed
    }

    /// Sends the user's `answer` to request `id`, once checked against what was asked: told
    /// ([`Update::RequestAnswered`]) before it is sent, under the lock, so before the request's
    /// close and anything the agent says after reading it. A refused answer is not told.
    pub(crate) fn answer(&self, id: RequestId, answer: Answer) -> Result<()> {
        let mut inner = lock(&self.inner);
        let pending = inner.pending.get(&id).ok_or(Error::UnknownRequest(id))?;
        match (&pending.asked, &answer) {
            (Asked::Permission(request), Answer::Permission(answer)) => {
                request.check(answer).map_err(|error| Error::Answer(vec![error]))?;
            }
            (Asked::Question(question), Answer::Question(answer)) => question.check(answer).map_err(Error::Answer)?,
            (Asked::Permission(_), Answer::Question(_)) => return Err(wrong_kind("a permission request")),
            (Asked::Question(_), Answer::Permission(_)) => return Err(wrong_kind("a question")),
        }
        if let Some(pending) = inner.pending.remove(&id) {
            (self.on_event)(Event {
                session: pending.asked.session().cloned(),
                update: Update::RequestAnswered {
                    id,
                    answer: answer.clone(),
                },
            });
            self.close(&inner, pending, answer, CloseReason::Answered);
        }
        Ok(())
    }

    /// Request `id` is not shown to the user (it names a session nobody follows): answered
    /// "cancelled" and closed ([`CloseReason::Refused`]).
    pub(crate) fn dismiss(&self, id: RequestId) {
        let mut inner = lock(&self.inner);
        if let Some(pending) = inner.pending.remove(&id) {
            let answer = pending.asked.dismissed();
            self.close(&inner, pending, answer, CloseReason::Refused);
        }
    }

    /// The agent no longer needs request `id`: answered "cancelled", as the protocol asks.
    pub(crate) fn withdraw(&self, id: RequestId) {
        let mut inner = lock(&self.inner);
        if let Some(pending) = inner.pending.remove(&id) {
            let answer = pending.asked.dismissed();
            self.close(&inner, pending, answer, CloseReason::Withdrawn);
        }
    }

    /// Answers every request "cancelled"; with [`CloseReason::Stopped`], every later one too.
    pub(crate) fn close_all(&self, why: CloseReason) {
        let mut inner = lock(&self.inner);
        if why == CloseReason::Stopped {
            inner.stopped = true;
        }
        self.close_where(&mut inner, |_| true, why);
    }

    fn close_where(&self, inner: &mut Inner, which: impl Fn(&Asked) -> bool, why: CloseReason) {
        let ids: Vec<RequestId> = inner
            .pending
            .iter()
            .filter(|(_, pending)| which(&pending.asked))
            .map(|(id, _)| *id)
            .collect();
        for id in ids {
            if let Some(pending) = inner.pending.remove(&id) {
                let answer = pending.asked.dismissed();
                self.close(inner, pending, answer, why);
            }
        }
    }

    /// Sends `answer`, tells the request closed, and its session `Running` again when its turn
    /// runs, nothing else waits and the agent is not stopping.
    fn close(&self, inner: &Inner, pending: Pending, answer: Answer, why: CloseReason) {
        let id = pending.asked.id();
        let session = pending.asked.session().cloned();
        (pending.reply)(answer);
        (self.on_event)(Event {
            session: session.clone(),
            update: Update::RequestClosed { id, why },
        });
        if let Some(session) = session
            && why != CloseReason::Stopped
            && !inner.told
            && inner.running.contains(&session)
            && !inner
                .pending
                .values()
                .any(|other| other.asked.session() == Some(&session))
        {
            self.state(&session, SessionState::Running);
        }
    }

    fn state(&self, session: &SessionId, state: SessionState) {
        (self.on_event)(Event {
            session: Some(session.clone()),
            update: Update::State(state),
        });
    }
}

fn wrong_kind(what: &str) -> Error {
    Error::Answer(vec![AnswerError {
        field: None,
        problem: format!("the request is {what}"),
    }])
}
