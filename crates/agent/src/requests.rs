//! What the agent asks the user, waiting for the answer, and the session states around it: a turn
//! is `Running`, `RequiresAction` while a request of its session waits, `Idle` once it ends.
//! Protocol-free: an adapter registers each request with how to answer it on the wire.
//!
//! A request closes when the user answers it, when the turn is cancelled or the session stops
//! (answered "cancelled"), or when the agent withdraws it; [`Update::RequestClosed`] tells which.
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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use gargouille_model::agent::{
    AgentFailure, AnswerError, CloseReason, ConfigOption, Event, MAX_SUBAGENTS, Patch, PermissionAnswer,
    PermissionRequest, Question, QuestionAnswer, RequestId, SessionId, SessionState, StopReason, SubagentState,
    SubagentStop, ToolCall, ToolStatus, TurnError, Update,
};
use tokio::sync::oneshot;

use crate::{Error, Result, lock};

/// Where what an agent streams goes.
pub(crate) type OnEvent = Arc<dyn Fn(Event) + Send + Sync>;

/// A request, as the user is asked it.
pub(crate) enum Asked {
    Permission(PermissionRequest),
    Question(Question),
}

/// An answer, as the adapter sends it.
pub(crate) enum Answer {
    Permission(PermissionAnswer),
    Question(QuestionAnswer),
}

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
    pub(crate) fn emit(&self, event: Event) {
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
        // What a child's state ends, once the event is given on.
        let mut ended = None;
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
                Update::Subagent(update) => {
                    let child = inner.children.entry(update.child.clone()).or_insert_with(|| Child {
                        parent: session.clone(),
                        cancel: false,
                    });
                    match &update.capabilities {
                        Patch::Set(capabilities) => child.cancel = capabilities.cancel,
                        Patch::Cleared => child.cancel = false,
                        Patch::Unchanged => {}
                    }
                    // Being cancelled until its work is done: a `running` or `requires_action` told
                    // meanwhile was on its way before the cancel was read.
                    match &update.state {
                        Patch::Set(SubagentState::Idle { stop_reason }) => {
                            inner.cancelling.remove(&update.child);
                            let cancelled = stop_reason == &Some(SubagentStop::Reason(StopReason::Cancelled));
                            ended = Some((update.child.clone(), cancelled));
                        }
                        Patch::Set(SubagentState::Unknown) => {
                            inner.cancelling.remove(&update.child);
                        }
                        _ => {}
                    }
                }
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

    /// Each tool call of `session` not yet ended is told [`ToolStatus::Cancelled`].
    fn cancel_tool_calls(&self, inner: &mut Inner, session: &SessionId) {
        for id in inner.unfinished.remove(session).unwrap_or_default() {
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
    /// forgotten.
    pub(crate) fn session_ended(&self, session: &SessionId) {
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

    /// Sends the user's `answer` to request `id`, once checked against what was asked.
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
