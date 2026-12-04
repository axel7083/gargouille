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

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use gargouille_model::agent::{
    AnswerError, CloseReason, ConfigOption, Event, PermissionAnswer, PermissionRequest, Question, QuestionAnswer,
    RequestId, SessionId, SessionState, StopReason, ToolCall, ToolStatus, Update,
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
    /// when a turn starts or ends.
    unfinished: HashMap<SessionId, Vec<String>>,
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

    /// Gives `event` on, in order with the states; follows the config options and tool calls it
    /// tells.
    pub(crate) fn emit(&self, event: Event) {
        let mut inner = lock(&self.inner);
        if let Some(session) = &event.session {
            match &event.update {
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
        if inner.running.contains(session) {
            inner.cancelling.insert(session.clone());
        }
        let sent = send_cancel();
        self.close_where(
            &mut inner,
            |asked| asked.session() == Some(session),
            CloseReason::TurnCancelled,
        );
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
        sent
    }

    /// `session` is closed or deleted: what it still asks is answered "cancelled" and closed
    /// ([`CloseReason::Stopped`]), and what is followed about it forgotten.
    pub(crate) fn session_ended(&self, session: &SessionId) {
        let mut inner = lock(&self.inner);
        self.close_where(
            &mut inner,
            |asked| asked.session() == Some(session),
            CloseReason::Stopped,
        );
        inner.config.remove(session);
        inner.unfinished.remove(session);
    }

    /// A turn of `session` starts: `Running`.
    pub(crate) fn turn_started(&self, session: &SessionId) {
        let mut inner = lock(&self.inner);
        inner.running.insert(session.clone());
        inner.cancelling.remove(session);
        inner.unfinished.remove(session);
        self.state(session, SessionState::Running);
    }

    /// The turn of `session` ended: `Idle`. A tool call it left unfinished is not the next
    /// turn's.
    pub(crate) fn turn_ended(&self, session: &SessionId, stop_reason: StopReason) {
        let mut inner = lock(&self.inner);
        inner.running.remove(session);
        inner.cancelling.remove(session);
        inner.unfinished.remove(session);
        self.state(session, SessionState::Idle { stop_reason });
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
            inner.running.contains(session)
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
