//! Sessions' transcripts written to the store as their agents' events arrive: one queue, in the
//! order the events were published, written by one task in batches, each batch in one transaction
//! and its changes published like the inbox's.
//!
//! **Coalescing.** An agent streams a message token by token, a tool call's output patch by
//! patch: written one by one, each would be a transaction (and a change published). So the queue
//! folds what it takes as it takes it, and the writer waits a little before writing:
//!
//! - after the first record wakes it, the writer collects for [`WINDOW`], then writes all that
//!   came; at once, without waiting, when a record cannot wait: a flush ([`Queue::flush`], a turn's
//!   prompt resolving), the drain on drop, a permission request, a question, a turn ending
//!   (`SessionState::Idle`);
//! - a session's record folds into its last one: a chunk of the same message (role and id) is
//!   appended to it, a patch of the same tool call merged into it (the patches written at once,
//!   one write of the entry), a piece of the same compaction's summary added to it;
//! - the session's latest config options, commands, usage and each plan (per id) replace the
//!   one queued, where it is: only the last is written. A plan removed meanwhile is not replaced;
//! - a message to or from another session folds its patches and chunks (same id), written once;
//! - a terminal's output (same terminal) is one record, written as one piece; beyond the bytes
//!   the store keeps of a terminal ([`TERMINAL_OUTPUT_KEPT`]), the oldest chunks are let go as
//!   they come, only counted: the queue never holds more of a terminal's output than is kept;
//! - the session's latest background list replaces the one queued, where it is;
//! - updates that change nothing stored (`SessionState::Running` and `Unknown`, `Update::Other`,
//!   an agent's `Update::SignInStatus`, about no session and never stored)
//!   are not queued: they wake nothing.
//!
//! **Sub-agents.** A sub-agent's announcement creates its session under its parent's, in order
//! with the parent's records ([`Queue::subagent`]); it cannot wait, and once written the
//! announcement's caller learns the child's key (none when it is refused). What that releases
//! (the child's events, held until then) is queued then: a flush waiting meanwhile waits for it
//! too. A sub-agent's records are its own session's: they fold as any session's.
//!
//! Folding never reorders: what is folded is what the store would have made of the records one by
//! one, in order, within a session; sessions are independent. An entry first seen in a folded
//! record is stamped with the time of the record's last update.
//!
//! **Memory.** The queue is unbounded, so the agent's dispatch thread that publishes never waits
//! on it; folding at the time a record is taken keeps it small: a burst of chunks of a message is
//! one record (its text), a tool call patched again and again one record holding only the patches
//! still needed (a patch every field of which a later one sets is dropped). It grows with the
//! distinct entries an agent makes while a write runs, not with its updates. An update is shared
//! with the published event ([`Arc`]), never copied.
//!
//! When the engine is dropped (the app quits), the queue takes nothing more (but the events a
//! sub-agent's announcement being written releases: published before), and everything it holds is
//! written before the runtime stops ([`Queue::drain`]): the dropping thread waits for the batch
//! the writer is writing, if any, then writes the rest itself, in one transaction. Nothing is
//! lost however loaded the machine is: the drain depends on no runtime and on no clock. Its upper
//! bound is work, not time: one batch in flight ([`BATCH`] records at most) and one transaction
//! of what is left, folded (see **Memory**); each transaction waits for the database
//! [`Store`]'s busy timeout at most when another connection holds it. The waits are plain thread
//! waits, never a runtime's: a drop inside async code does not panic.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gargouille_model::Timestamp;
use gargouille_model::agent::{
    MessageRole, Patch, PermissionAnswer, PromptContent, QuestionAnswer, RequestId, SessionKey, SessionState, ToolCall,
    Update,
};
use gargouille_store::{Commit, Store, TERMINAL_OUTPUT_KEPT};
use tokio::sync::{Notify, broadcast, oneshot};

/// How many records one transaction writes at most.
const BATCH: usize = 1024;

/// How long the writer collects records after the first one woke it, unless one cannot wait: a
/// model streams a token every 10 to 30 ms, so a message is written a few times a second rather
/// than at each token.
pub(crate) const WINDOW: Duration = Duration::from_millis(50);

thread_local! {
    /// The writer tells the announcements' callers their sub-agents' keys, on this thread: what
    /// they queue then is taken even while draining (see [`Queue::drain`]).
    static RELEASING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// [`RELEASING`] while it lives: unset however the callers return.
struct Releasing;

impl Releasing {
    fn start() -> Self {
        RELEASING.set(true);
        Self
    }
}

impl Drop for Releasing {
    fn drop(&mut self) {
        RELEASING.set(false);
    }
}

/// Told the key of a sub-agent's session once its announcement is written; `None` when it is
/// refused (or could not be written).
pub(crate) type Stored = Box<dyn FnOnce(Option<SessionKey>) + Send>;

/// Something to write about a session.
enum Record {
    /// What its agent told, shared with the published event.
    Update(SessionKey, Arc<Update>, Timestamp),
    /// Chunks of one message, folded: their text, in order; replacing the message's when one of
    /// them is a whole message (the text from the last one on).
    Message {
        session: SessionKey,
        role: MessageRole,
        id: Option<String>,
        text: String,
        replaces: bool,
        at: Timestamp,
    },
    /// Patches of one tool call ([`Update::ToolCall`]), folded: in order.
    ToolCall(SessionKey, Vec<Arc<Update>>, Timestamp),
    /// Pieces of one compaction's summary ([`Update::CompactionSummary`]), folded: in order.
    CompactionSummary(SessionKey, Vec<Arc<Update>>, Timestamp),
    /// Patches and chunks of one message to or from another session, folded: in order.
    SessionMessage(SessionKey, Vec<Arc<Update>>, Timestamp),
    /// Output of one terminal ([`Update::TerminalOutput`]), folded: its last chunks in order,
    /// holding at least the bytes kept, and how many bytes before them were let go.
    TerminalOutput {
        session: SessionKey,
        chunks: VecDeque<Arc<Update>>,
        /// The bytes `chunks` hold.
        bytes: usize,
        skipped: u64,
        at: Timestamp,
    },
    /// A sub-agent announced or patched by its parent ([`Update::Subagent`]): who to tell its key,
    /// for an announcement.
    Subagent {
        parent: SessionKey,
        update: Arc<Update>,
        at: Timestamp,
        stored: Option<Stored>,
    },
    /// The user's prompt, shared with what is sent to the agent.
    UserMessage(SessionKey, Arc<[PromptContent]>, Timestamp),
    /// The user's answer to a permission request.
    PermissionAnswer(SessionKey, RequestId, PermissionAnswer, Timestamp),
    /// The user's answer to a question.
    QuestionAnswer(SessionKey, RequestId, QuestionAnswer, Timestamp),
}

impl Record {
    fn session(&self) -> SessionKey {
        match self {
            Self::Update(session, ..)
            | Self::Message { session, .. }
            | Self::ToolCall(session, ..)
            | Self::CompactionSummary(session, ..)
            | Self::SessionMessage(session, ..)
            | Self::TerminalOutput { session, .. }
            | Self::Subagent { parent: session, .. }
            | Self::UserMessage(session, ..)
            | Self::PermissionAnswer(session, ..)
            | Self::QuestionAnswer(session, ..) => *session,
        }
    }

    /// The user waits for it: written without waiting for more.
    fn is_urgent(&self) -> bool {
        match self {
            Self::Update(_, update, _) => matches!(
                **update,
                Update::PermissionRequested(_) | Update::QuestionAsked(_) | Update::State(SessionState::Idle { .. })
            ),
            // A sub-agent's events wait for it.
            Self::Subagent { stored, .. } => stored.is_some(),
            _ => false,
        }
    }
}

/// A task waiting until what was queued before is written ([`Queue::flush`]).
struct Waiter(oneshot::Sender<()>);

impl Waiter {
    fn done(self) {
        let _ = self.0.send(());
    }
}

/// A record, and how many updates it holds (folded ones count).
struct Queued {
    record: Record,
    updates: usize,
}

/// Where a session's records that later ones fold into are, by place (see [`Pending::taken`]).
#[derive(Default)]
struct Places {
    /// Its last record.
    last: Option<u64>,
    config_options: Option<u64>,
    commands: Option<u64>,
    usage: Option<u64>,
    background: Option<u64>,
    /// Per plan id.
    plans: HashMap<String, u64>,
}

/// What is queued.
#[derive(Default)]
struct Pending {
    records: VecDeque<Queued>,
    /// How many records the writer took so far: a record's place is this plus its index.
    taken: u64,
    /// Per session, the records later ones fold into.
    sessions: HashMap<SessionKey, Places>,
    /// Each waits until every record before its place is written.
    waiters: Vec<(u64, Waiter)>,
    /// A record queued cannot wait.
    urgent: bool,
    /// Where the queue is in its life.
    phase: Phase,
    /// The writer writes a batch it took: the drain waits until it is done ([`State::idle`]).
    writing: bool,
}

/// Where a queue is in its life: open, then closed or draining, then gone.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Open,
    /// No queue is left: the writer ends once everything is written.
    Closed,
    /// The engine is dropped: the drain writes what is left, the writer takes nothing more.
    Draining,
    /// The writer stopped (or the drain is done): nothing is taken any more.
    Gone,
}

impl Pending {
    /// Folds `record` into a record queued when it can (see the module), else queues it.
    fn push(&mut self, record: Record) {
        let Self {
            records,
            taken,
            sessions,
            ..
        } = self;
        let taken = *taken;
        let places = sessions.entry(record.session()).or_default();
        let index = |place: Option<u64>| {
            place
                .and_then(|place| place.checked_sub(taken))
                .and_then(|index| usize::try_from(index).ok())
        };
        let folded = match &record {
            Record::Update(_, update, at) => match &**update {
                Update::Message(_)
                | Update::ToolCall(_)
                | Update::CompactionSummary { .. }
                | Update::SessionMessage(_)
                | Update::SessionMessageChunk { .. }
                | Update::TerminalOutput { .. } => index(places.last)
                    .and_then(|last| records.get_mut(last))
                    .is_some_and(|last| fold(last, update, *at)),
                Update::ConfigOptions(_) => replace(records, index(places.config_options), &record),
                Update::Background(_) => replace(records, index(places.background), &record),
                Update::Commands(_) => replace(records, index(places.commands), &record),
                Update::Usage { .. } => replace_usage(records, index(places.usage), &record),
                Update::Plan { id, .. } => replace(records, index(places.plans.get(id).copied()), &record),
                Update::PlanRemoved { id } => {
                    places.plans.remove(id);
                    false
                }
                _ => false,
            },
            _ => false,
        };
        if folded {
            return;
        }
        let place = taken + records.len() as u64;
        if let Record::Update(_, update, _) = &record {
            match &**update {
                Update::ConfigOptions(_) => places.config_options = Some(place),
                Update::Commands(_) => places.commands = Some(place),
                Update::Usage { .. } => places.usage = Some(place),
                Update::Background(_) => places.background = Some(place),
                Update::Plan { id, .. } => {
                    places.plans.insert(id.clone(), place);
                }
                _ => {}
            }
        }
        places.last = Some(place);
        records.push_back(Queued { record, updates: 1 });
    }

    /// The records to write next (`most` at most), how many updates they hold, and the place up
    /// to which they go.
    fn take(&mut self, most: usize) -> (Vec<Record>, usize, u64) {
        let count = self.records.len().min(most);
        let batch: Vec<Queued> = self.records.drain(..count).collect();
        self.taken += count as u64;
        if self.records.is_empty() {
            self.sessions.clear();
            self.urgent = false;
        }
        let updates = batch.iter().map(|queued| queued.updates).sum();
        (
            batch.into_iter().map(|queued| queued.record).collect(),
            updates,
            self.taken,
        )
    }

    /// What was just queued (the events a sub-agent's announcement released) belongs before
    /// every waiter: published before any of them waited, it is waited for too.
    fn defer(&mut self) {
        let end = self.taken + self.records.len() as u64;
        for (place, _) in &mut self.waiters {
            *place = end;
        }
    }

    /// The waiters whose records are written, up to `written`.
    fn ready(&mut self, written: u64) -> Vec<Waiter> {
        let (ready, waiting) = std::mem::take(&mut self.waiters)
            .into_iter()
            .partition::<Vec<_>, _>(|(place, _)| *place <= written);
        self.waiters = waiting;
        ready.into_iter().map(|(_, waiter)| waiter).collect()
    }
}

/// `update` folded into `last`, the last record of its session, when it continues it.
fn fold(last: &mut Queued, update: &Arc<Update>, at: Timestamp) -> bool {
    let folded = match (&mut last.record, &**update) {
        (
            Record::Message {
                role,
                id,
                text,
                replaces,
                at: last_at,
                ..
            },
            Update::Message(chunk),
        ) if *role == chunk.role && *id == chunk.id => {
            if chunk.replaces {
                text.clone_from(&chunk.text);
                *replaces = true;
            } else {
                text.push_str(&chunk.text);
            }
            *last_at = at;
            true
        }
        (Record::Update(session, first, _), Update::Message(chunk)) => match &**first {
            Update::Message(first) if first.role == chunk.role && first.id == chunk.id => {
                last.record = Record::Message {
                    session: *session,
                    role: chunk.role,
                    id: chunk.id.clone(),
                    text: if chunk.replaces {
                        chunk.text.clone()
                    } else {
                        format!("{}{}", first.text, chunk.text)
                    },
                    replaces: first.replaces || chunk.replaces,
                    at,
                };
                true
            }
            _ => false,
        },
        (Record::ToolCall(_, patches, last_at), Update::ToolCall(call)) if tool_call(&patches[0]).id == call.id => {
            // A patch whose every field this one sets again is not needed.
            patches.retain(|patch| !covers(call, tool_call(patch)));
            patches.push(Arc::clone(update));
            *last_at = at;
            true
        }
        (Record::Update(session, first, _), Update::ToolCall(call)) => match &**first {
            Update::ToolCall(first_call) if first_call.id == call.id => {
                let patches = if covers(call, first_call) {
                    vec![Arc::clone(update)]
                } else {
                    vec![Arc::clone(first), Arc::clone(update)]
                };
                last.record = Record::ToolCall(*session, patches, at);
                true
            }
            _ => false,
        },
        (Record::CompactionSummary(_, pieces, last_at), Update::CompactionSummary { id, .. })
            if compaction_id(&pieces[0]) == id =>
        {
            pieces.push(Arc::clone(update));
            *last_at = at;
            true
        }
        (Record::Update(session, first, _), Update::CompactionSummary { id, .. }) => match &**first {
            Update::CompactionSummary { id: first_id, .. } if first_id == id => {
                last.record = Record::CompactionSummary(*session, vec![Arc::clone(first), Arc::clone(update)], at);
                true
            }
            _ => false,
        },
        (Record::TerminalOutput { .. } | Record::Update(..), Update::TerminalOutput { .. }) => {
            return fold_output(last, update, at);
        }
        (Record::SessionMessage(_, parts, last_at), message)
            if session_message_id(message).is_some()
                && session_message_id(message) == session_message_id(&parts[0]) =>
        {
            parts.push(Arc::clone(update));
            *last_at = at;
            true
        }
        (Record::Update(session, first, _), message)
            if session_message_id(message).is_some() && session_message_id(message) == session_message_id(first) =>
        {
            last.record = Record::SessionMessage(*session, vec![Arc::clone(first), Arc::clone(update)], at);
            true
        }
        _ => false,
    };
    if folded {
        last.updates += 1;
    }
    folded
}

/// `update`, a terminal's output, folded into `last`, the last record of its session, when it is
/// the same terminal's: the oldest chunks let go (counted) while what is left holds the bytes the
/// store keeps.
fn fold_output(last: &mut Queued, update: &Arc<Update>, at: Timestamp) -> bool {
    let Update::TerminalOutput { id, data } = &**update else {
        return false;
    };
    match &mut last.record {
        Record::TerminalOutput {
            chunks,
            bytes,
            skipped,
            at: last_at,
            ..
        } if terminal_id(&chunks[0]) == id => {
            chunks.push_back(Arc::clone(update));
            *bytes += data.len();
            while let Some(oldest) = chunks.front().map(|oldest| terminal_bytes(oldest))
                && chunks.len() > 1
                && *bytes - oldest >= TERMINAL_OUTPUT_KEPT
            {
                chunks.pop_front();
                *bytes -= oldest;
                *skipped += oldest as u64;
            }
            *last_at = at;
        }
        Record::Update(session, first, _) => match &**first {
            Update::TerminalOutput {
                id: first_id,
                data: first_data,
            } if first_id == id => {
                let session = *session;
                let first = Arc::clone(first);
                let bytes = first_data.len();
                last.record = Record::TerminalOutput {
                    session,
                    chunks: VecDeque::from([first]),
                    bytes,
                    skipped: 0,
                    at,
                };
                return fold_output(last, update, at);
            }
            _ => return false,
        },
        _ => return false,
    }
    last.updates += 1;
    true
}

/// `record` (the latest config options, commands, usage or a plan) replaces the one queued at
/// `index`, if any, where it is.
fn replace(records: &mut VecDeque<Queued>, index: Option<usize>, record: &Record) -> bool {
    let (Some(queued), Record::Update(session, update, at)) = (index.and_then(|index| records.get_mut(index)), record)
    else {
        return false;
    };
    queued.record = Record::Update(*session, Arc::clone(update), *at);
    queued.updates += 1;
    true
}

/// `record`, a usage, replaces the one queued at `index`, if any, where it is; a cost it leaves
/// unchanged (a v2 patch) is the queued one's.
fn replace_usage(records: &mut VecDeque<Queued>, index: Option<usize>, record: &Record) -> bool {
    let Record::Update(session, update, at) = record else {
        return false;
    };
    let Update::Usage {
        used,
        size,
        cost: Patch::Unchanged,
    } = &**update
    else {
        return replace(records, index, record);
    };
    let Some(queued) = index.and_then(|index| records.get_mut(index)) else {
        return false;
    };
    let cost = match &queued.record {
        Record::Update(_, queued, _) => match &**queued {
            Update::Usage { cost, .. } => cost.clone(),
            _ => Patch::Unchanged,
        },
        _ => Patch::Unchanged,
    };
    let merged = Update::Usage {
        used: *used,
        size: *size,
        cost,
    };
    queued.record = Record::Update(*session, Arc::new(merged), *at);
    queued.updates += 1;
    true
}

/// Whether `later` sets every field `earlier` sets: `earlier` changes nothing after it.
fn covers(later: &ToolCall, earlier: &ToolCall) -> bool {
    (earlier.title.is_none() || later.title.is_some())
        && (earlier.kind.is_none() || later.kind.is_some())
        && (earlier.status.is_none() || later.status.is_some())
        && (earlier.content.is_none() || later.content.is_some())
        && (earlier.locations.is_none() || later.locations.is_some())
        && (earlier.raw_input.is_none() || later.raw_input.is_some())
        && (earlier.capabilities.is_none() || later.capabilities.is_some())
        && (earlier.appended.is_empty() || later.content.is_some())
}

/// The terminal of a [`Record::TerminalOutput`]'s update.
fn terminal_id(update: &Update) -> &str {
    match update {
        Update::TerminalOutput { id, .. } => id,
        _ => unreachable!("a terminal output record holds terminal output only"),
    }
}

/// The bytes of a [`Record::TerminalOutput`]'s update.
fn terminal_bytes(update: &Update) -> usize {
    match update {
        Update::TerminalOutput { data, .. } => data.len(),
        _ => unreachable!("a terminal output record holds terminal output only"),
    }
}

/// The tool call of a [`Record::ToolCall`]'s update.
fn tool_call(update: &Update) -> &ToolCall {
    match update {
        Update::ToolCall(call) => call,
        _ => unreachable!("a tool call record holds tool calls only"),
    }
}

/// The message to or from another session `update` patches or grows, if it does.
fn session_message_id(update: &Update) -> Option<&str> {
    match update {
        Update::SessionMessage(message) => Some(&message.id),
        Update::SessionMessageChunk { id, .. } => Some(id),
        _ => None,
    }
}

/// The compaction of a [`Record::CompactionSummary`]'s update.
fn compaction_id(update: &Update) -> &str {
    match update {
        Update::CompactionSummary { id, .. } => id,
        _ => unreachable!("a compaction record holds compaction summaries only"),
    }
}

/// The queue's state, shared by the queues and the writer.
#[derive(Default)]
struct State {
    pending: Mutex<Pending>,
    /// Something was queued, or the queue closed, or the drain began.
    wake: Notify,
    /// The writer is done with the batch it took ([`Pending::writing`]).
    idle: Condvar,
    /// Tests run this each time the drain let go of the lock between its steps.
    #[cfg(test)]
    unlocked: Mutex<Option<Box<dyn FnMut() + Send>>>,
}

impl State {
    fn lock(&self) -> MutexGuard<'_, Pending> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The drain let go of the lock between its steps (tests act then).
    #[cfg(test)]
    fn unlocked(&self) {
        if let Some(unlocked) = self.unlocked.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            unlocked();
        }
    }
}

/// Where records are written, and how many updates are taken and not written yet (folded ones
/// count).
struct Sink {
    store: Arc<Store>,
    changes: broadcast::Sender<Commit>,
    pending: AtomicUsize,
}

impl Sink {
    /// Writes `records` (holding `updates`), publishes the changes, then tells the announcements'
    /// callers their sub-agents' keys: what that queues is waited for as if queued before, and
    /// taken even while draining (it was published before the drain began).
    fn commit(&self, state: &State, records: Vec<Record>, updates: usize) {
        let (commits, keys) = written(&self.store, &records);
        self.pending.fetch_sub(updates, Ordering::AcqRel);
        for commit in commits {
            if !commit.changes.is_empty() {
                let _ = self.changes.send(commit);
            }
        }
        let mut told = false;
        let releasing = Releasing::start();
        for (index, record) in records.into_iter().enumerate() {
            if let Record::Subagent {
                stored: Some(stored), ..
            } = record
            {
                stored(keys.get(&index).copied().flatten());
                told = true;
            }
        }
        drop(releasing);
        if told {
            state.lock().defer();
        }
    }
}

/// The writer writes a batch while it lives: done however it ends (written, panicking, or its
/// task dropped unrun), and the drain is told.
struct Writing(Arc<State>);

impl Drop for Writing {
    fn drop(&mut self) {
        self.0.lock().writing = false;
        self.0.idle.notify_all();
    }
}

/// Closes the queue when the last [`Queue`] goes: the writer ends once it wrote everything.
struct Senders(Arc<State>);

impl Drop for Senders {
    fn drop(&mut self) {
        {
            let mut pending = self.0.lock();
            if pending.phase == Phase::Open {
                pending.phase = Phase::Closed;
            }
        }
        self.0.wake.notify_one();
    }
}

/// The writer stopped (ended, or dropped with the runtime): nothing is taken any more, and whoever
/// waits is let go.
struct Stopped(Arc<State>);

impl Drop for Stopped {
    fn drop(&mut self) {
        let waiters = {
            let mut pending = self.0.lock();
            // Draining: the drain writes what is left (released events too), and tells.
            if pending.phase == Phase::Draining {
                return;
            }
            pending.phase = Phase::Gone;
            std::mem::take(&mut pending.waiters)
        };
        // Dropped unanswered: a flush resolves.
        drop(waiters);
    }
}

/// Where what is written about sessions goes.
#[derive(Clone)]
pub(crate) struct Queue {
    state: Arc<State>,
    _senders: Arc<Senders>,
    /// Records are taken: until the engine is dropped.
    open: Arc<AtomicBool>,
    sink: Arc<Sink>,
}

impl Queue {
    /// The queue, and its writer: run it on the engine's runtime. It ends with the last queue.
    pub(crate) fn new(
        store: Arc<Store>,
        changes: broadcast::Sender<Commit>,
    ) -> (Self, impl Future<Output = ()> + Send + 'static) {
        let state = Arc::new(State::default());
        let sink = Arc::new(Sink {
            store,
            changes,
            pending: AtomicUsize::new(0),
        });
        let queue = Self {
            state: Arc::clone(&state),
            _senders: Arc::new(Senders(Arc::clone(&state))),
            open: Arc::new(AtomicBool::new(true)),
            sink: Arc::clone(&sink),
        };
        (queue, write(state, sink))
    }

    /// What session `session`'s agent told, shared with the event published: not queued when it
    /// changes nothing stored.
    pub(crate) fn update(&self, session: SessionKey, update: Arc<Update>) {
        if matches!(
            *update,
            Update::State(SessionState::Running | SessionState::Unknown) | Update::Other | Update::SignInStatus(_)
        ) {
            return;
        }
        if matches!(*update, Update::Subagent(_)) {
            self.send(Record::Subagent {
                parent: session,
                update,
                at: Timestamp::now(),
                stored: None,
            });
            return;
        }
        self.send(Record::Update(session, update, Timestamp::now()));
    }

    /// Session `parent` announces a sub-agent (`update`, an [`Update::Subagent`], shared with the
    /// event published): its session is created (or found, its parent's), and `stored` told its key
    /// once written, without waiting for the window; `None` when it is refused.
    pub(crate) fn subagent(&self, parent: SessionKey, update: Arc<Update>, stored: Stored) {
        self.send(Record::Subagent {
            parent,
            update,
            at: Timestamp::now(),
            stored: Some(stored),
        });
    }

    pub(crate) fn user_message(&self, session: SessionKey, prompt: Arc<[PromptContent]>) {
        self.send(Record::UserMessage(session, prompt, Timestamp::now()));
    }

    pub(crate) fn permission_answer(&self, session: SessionKey, request: RequestId, answer: PermissionAnswer) {
        self.send(Record::PermissionAnswer(session, request, answer, Timestamp::now()));
    }

    pub(crate) fn question_answer(&self, session: SessionKey, request: RequestId, answer: QuestionAnswer) {
        self.send(Record::QuestionAnswer(session, request, answer, Timestamp::now()));
    }

    /// Resolves once everything queued before is written (or the writer stopped), at once: it
    /// does not wait for the writer's window.
    pub(crate) async fn flush(&self) {
        let (done, written) = oneshot::channel();
        if self.open.load(Ordering::Acquire) {
            self.wait(Waiter(done));
        }
        let _ = written.await;
    }

    /// Updates taken and not written yet.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> usize {
        self.sink.pending.load(Ordering::Acquire)
    }

    /// The engine is dropped: takes nothing more from outside (what a sub-agent's announcement
    /// written releases still is: it was published before), waits on this thread (never a
    /// runtime's) for the batch the writer is writing, if any, then writes everything left
    /// itself, in one transaction (and what that releases, after). Returns once all that was
    /// taken is written: bounded by that work, never by a clock, so a loaded machine loses
    /// nothing (see the module). Whoever flushes is let go.
    pub(crate) fn drain(&self) {
        self.open.store(false, Ordering::Release);
        let mut pending = self.state.lock();
        pending.phase = Phase::Draining;
        // The writer, waiting for records or for its window, ends.
        self.state.wake.notify_one();
        while pending.writing {
            pending = self.state.idle.wait(pending).unwrap_or_else(PoisonError::into_inner);
        }
        // Found empty and closed under one lock: a record queued meanwhile (by a send that found
        // the queue open just before) is either taken by the next round or refused, never lost.
        let waiters = loop {
            let (records, updates, _) = pending.take(usize::MAX);
            if records.is_empty() {
                pending.phase = Phase::Gone;
                break std::mem::take(&mut pending.waiters);
            }
            drop(pending);
            #[cfg(test)]
            self.state.unlocked();
            self.sink.commit(&self.state, records, updates);
            pending = self.state.lock();
        };
        drop(pending);
        for (_, waiter) in waiters {
            waiter.done();
        }
    }

    /// `waiter` is told once what is queued now is written; false when the writer stopped (it is
    /// dropped: told at once).
    fn wait(&self, waiter: Waiter) -> bool {
        {
            let mut pending = self.state.lock();
            if pending.phase == Phase::Gone {
                return false;
            }
            let place = pending.taken + pending.records.len() as u64;
            pending.waiters.push((place, waiter));
        }
        self.state.wake.notify_one();
        true
    }

    fn send(&self, record: Record) {
        if !self.open.load(Ordering::Acquire) && !RELEASING.get() {
            // Dropping: nothing more is taken, but what an announcement written releases.
            tracing::debug!("the engine is stopping: an update of an agent session is not written");
            return;
        }
        self.push(record);
    }

    /// Queues `record`, past the check that the queue is open: refused once the writer stopped
    /// (or the drain is done).
    fn push(&self, record: Record) {
        let urgent = record.is_urgent();
        {
            let mut pending = self.state.lock();
            // The writer stops with the runtime only: then nothing is written any more.
            if pending.phase == Phase::Gone {
                return;
            }
            self.sink.pending.fetch_add(1, Ordering::AcqRel);
            pending.push(record);
            pending.urgent |= urgent;
        }
        self.state.wake.notify_one();
    }

    /// How many records are queued (folded ones are one).
    #[cfg(test)]
    pub(crate) fn queued(&self) -> usize {
        self.state.lock().records.len()
    }

    /// The updates queued, as shared.
    #[cfg(test)]
    pub(crate) fn queued_updates(&self) -> Vec<Arc<Update>> {
        self.state
            .lock()
            .records
            .iter()
            .flat_map(|queued| match &queued.record {
                Record::Update(_, update, _) | Record::Subagent { update, .. } => vec![Arc::clone(update)],
                Record::ToolCall(_, updates, _)
                | Record::CompactionSummary(_, updates, _)
                | Record::SessionMessage(_, updates, _) => updates.clone(),
                Record::TerminalOutput { chunks, .. } => chunks.iter().cloned().collect(),
                _ => Vec::new(),
            })
            .collect()
    }
}

async fn write(state: Arc<State>, sink: Arc<Sink>) {
    let _stopped = Stopped(Arc::clone(&state));
    loop {
        // Something to write, or someone waiting.
        loop {
            {
                let queued = state.lock();
                // The drain writes what is left, or is done already.
                if matches!(queued.phase, Phase::Draining | Phase::Gone) {
                    return;
                }
                if !queued.records.is_empty() || !queued.waiters.is_empty() {
                    break;
                }
                if queued.phase == Phase::Closed {
                    return;
                }
            }
            state.wake.notified().await;
        }
        // What comes meanwhile is written with it, unless something cannot wait.
        let deadline = tokio::time::Instant::now() + WINDOW;
        loop {
            {
                let queued = state.lock();
                if queued.urgent
                    || !queued.waiters.is_empty()
                    || queued.phase != Phase::Open
                    || queued.records.len() >= BATCH
                {
                    break;
                }
            }
            tokio::select! {
                () = tokio::time::sleep_until(deadline) => break,
                () = state.wake.notified() => {}
            }
        }
        let (records, updates, end) = {
            let mut queued = state.lock();
            // The drain writes what is left, or is done already.
            if matches!(queued.phase, Phase::Draining | Phase::Gone) {
                return;
            }
            let taken = queued.take(BATCH);
            queued.writing = !taken.0.is_empty();
            taken
        };
        if records.is_empty() {
            let ready = state.lock().ready(end);
            for waiter in ready {
                waiter.done();
            }
            continue;
        }
        // All of it on the blocking thread, the runtime not needed past here: the drain waits
        // for this batch, whatever the runtime does meanwhile.
        let writing = Writing(Arc::clone(&state));
        let (state_, sink) = (Arc::clone(&state), Arc::clone(&sink));
        let done = tokio::task::spawn_blocking(move || {
            let _writing = writing;
            sink.commit(&state_, records, updates);
            let ready = state_.lock().ready(end);
            for waiter in ready {
                waiter.done();
            }
        })
        .await;
        if done.is_err() {
            return;
        }
    }
}

/// The keys of the sub-agents' sessions announcements wrote, by the record's index: `None` when
/// refused.
type Keys = HashMap<usize, Option<SessionKey>>;

/// Writes `records` in one transaction; when it fails, one at a time, so that one that cannot be
/// written loses only itself. With the sub-agents' keys the announcements wrote.
fn written(store: &Store, records: &[Record]) -> (Vec<Commit>, Keys) {
    let mut keys = Keys::new();
    match store.write(|w| apply(w, records, 0, &mut keys)) {
        Ok(((), commit)) => (vec![commit], keys),
        Err(error) => {
            tracing::warn!("cannot store what agents told at once, one at a time: {error}");
            let mut keys = Keys::new();
            let commits = records
                .iter()
                .enumerate()
                .filter_map(|(index, record)| {
                    let mut key = Keys::new();
                    match store.write(|w| apply(w, std::slice::from_ref(record), index, &mut key)) {
                        Ok(((), commit)) => {
                            keys.extend(key);
                            Some(commit)
                        }
                        Err(error) => {
                            tracing::warn!("cannot store what an agent told: {error}");
                            None
                        }
                    }
                })
                .collect();
            (commits, keys)
        }
    }
}

/// Applies `records`, the first at index `first` of the batch; the announcements' keys go to
/// `keys`.
fn apply(
    writer: &mut gargouille_store::Writer<'_>,
    records: &[Record],
    first: usize,
    keys: &mut Keys,
) -> gargouille_store::Result<()> {
    for (index, record) in records.iter().enumerate() {
        match record {
            Record::Subagent { parent, update, at, .. } => {
                if let Update::Subagent(announced) = &**update {
                    let key = writer.announce_subagent(*parent, announced, *at)?;
                    keys.insert(first + index, key);
                }
            }
            Record::SessionMessage(session, parts, at) => {
                if let Some(id) = session_message_id(&parts[0]) {
                    let parts: Vec<&Update> = parts.iter().map(|part| &**part).collect();
                    writer.patch_session_message(*session, id, &parts, *at)?;
                }
            }
            Record::Update(session, update, at) => writer.apply_update(*session, update, *at)?,
            Record::Message {
                session,
                role,
                id,
                text,
                replaces,
                at,
            } => writer.append_message(*session, *role, id.as_deref(), text, *replaces, *at)?,
            Record::ToolCall(session, patches, at) => {
                let patches: Vec<&ToolCall> = patches.iter().map(|patch| tool_call(patch)).collect();
                writer.patch_tool_call(*session, &patches, *at)?;
            }
            Record::TerminalOutput {
                session,
                chunks,
                skipped,
                at,
                ..
            } => {
                let pieces: Vec<&[u8]> = chunks
                    .iter()
                    .filter_map(|chunk| match &**chunk {
                        Update::TerminalOutput { data, .. } => Some(data.as_bytes()),
                        _ => None,
                    })
                    .collect();
                writer.append_terminal_output(*session, terminal_id(&chunks[0]), *skipped, &pieces, *at)?;
            }
            Record::CompactionSummary(session, pieces, at) => {
                let id = compaction_id(&pieces[0]);
                let pieces = pieces.iter().filter_map(|piece| match &**piece {
                    Update::CompactionSummary { content, .. } => Some(content),
                    _ => None,
                });
                writer.append_compaction_summary(*session, id, pieces, *at)?;
            }
            Record::UserMessage(session, prompt, at) => writer.add_user_prompt(*session, prompt, *at)?,
            Record::PermissionAnswer(session, request, answer, at) => {
                writer.record_permission_answer(*session, *request, answer, *at)?;
            }
            Record::QuestionAnswer(session, request, answer, at) => {
                writer.record_question_answer(*session, *request, answer, *at)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use gargouille_model::agent::{
        Cost, Entry, MessageChunk, Patch, Plan, PlanEntry, PlanPriority, PlanStatus, SessionId, SessionState,
        SessionStatus, SummaryContent, ToolContent, ToolKind, ToolStatus, Update,
    };
    use gargouille_store::NewSession;

    use super::*;
    use crate::tests::TempDir;

    /// A queue on a store of its own with one session, its writer not running yet.
    struct Idle {
        store: Arc<Store>,
        key: SessionKey,
        queue: Queue,
        writer: std::pin::Pin<Box<dyn Future<Output = ()> + Send>>,
        changes: broadcast::Receiver<Commit>,
    }

    fn idle(dir: &TempDir) -> Idle {
        let store = Arc::new(Store::open(&dir.0.join("gargouille.db")).unwrap());
        let (key, _) = store
            .write(|w| {
                w.create_session(&NewSession {
                    agent: "fake",
                    agent_session: &SessionId("s".into()),
                    folder: &dir.0,
                    additional_directories: &[],
                    about: None,
                    agent_title: None,
                    system_prompt: None,
                    system_prompt_sent: None,
                    status: SessionStatus::Open,
                    created_at: Timestamp(1),
                    updated_at: Timestamp(1),
                })
            })
            .unwrap();
        let (sender, changes) = broadcast::channel(256);
        let (queue, writer) = Queue::new(Arc::clone(&store), sender);
        Idle {
            store,
            key,
            queue,
            writer: Box::pin(writer),
            changes,
        }
    }

    impl Idle {
        /// Runs the writer until what is queued is written; how many transactions it took.
        fn write(self) -> (Arc<Store>, SessionKey, usize) {
            let Self {
                store,
                key,
                queue,
                writer,
                mut changes,
            } = self;
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(1)
                .enable_all()
                .build()
                .unwrap();
            runtime.spawn(writer);
            runtime.block_on(queue.flush());
            (store, key, std::iter::from_fn(|| changes.try_recv().ok()).count())
        }
    }

    fn chunk(id: &str, text: &str) -> Arc<Update> {
        Arc::new(Update::Message(MessageChunk {
            role: MessageRole::Agent,
            id: Some(id.into()),
            text: text.into(),
            replaces: false,
        }))
    }

    fn entries(store: &Store, key: SessionKey) -> Vec<Entry> {
        store
            .read(|r| r.transcript(key))
            .unwrap()
            .unwrap()
            .entries
            .into_iter()
            .map(|entry| entry.entry)
            .collect()
    }

    /// A runtime whose clock is paused: it moves only when every task waits, to the next timer.
    fn paused() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap()
    }

    /// The writer waits for [`WINDOW`] after the first record: what comes meanwhile is folded
    /// into it and written with it, in one transaction.
    #[test]
    fn the_writer_collects_for_a_window_after_the_first_record() {
        let dir = TempDir::new();
        let Idle {
            store,
            key,
            queue,
            writer,
            mut changes,
        } = idle(&dir);
        paused().block_on(async {
            tokio::spawn(writer);
            queue.update(key, chunk("m", "Good "));
            tokio::time::sleep(WINDOW / 5).await;
            // Not taken yet: the writer waits for more.
            assert_eq!(queue.queued(), 1);
            queue.update(key, chunk("m", "day"));
            tokio::time::sleep(WINDOW / 5).await;
            assert_eq!(queue.queued(), 1);
            tokio::time::sleep(WINDOW).await;
            queue.flush().await;
        });
        assert_eq!(std::iter::from_fn(|| changes.try_recv().ok()).count(), 1);
        assert_eq!(
            entries(&store, key),
            [Entry::Message {
                role: MessageRole::Agent,
                id: Some("m".into()),
                text: "Good day".into(),
                content: Vec::new(),
            }]
        );
    }

    /// What the user waits for is taken at once, without waiting for the window: a permission
    /// request, a question, a turn ending, a flush.
    #[test]
    fn what_cannot_wait_is_written_without_waiting_for_the_window() {
        use gargouille_model::agent::{PermissionRequest, Question, StopReason};

        let urgent = [
            Update::PermissionRequested(PermissionRequest {
                id: RequestId(1),
                session: SessionId("s".into()),
                tool_call: Some(ToolCall {
                    id: "call-1".into(),
                    ..ToolCall::default()
                }),
                options: Vec::new(),
                title: None,
                description: None,
                command: None,
            }),
            Update::QuestionAsked(Question {
                id: RequestId(2),
                session: Some(SessionId("s".into())),
                tool_call: None,
                message: "Name?".into(),
                fields: Vec::new(),
            }),
            Update::State(SessionState::Idle {
                stop_reason: StopReason::EndTurn,
                error: None,
            }),
        ];
        for update in urgent {
            let dir = TempDir::new();
            let Idle { queue, key, writer, .. } = idle(&dir);
            paused().block_on(async {
                tokio::spawn(writer);
                queue.update(key, chunk("m", "Hello"));
                tokio::task::yield_now().await;
                assert_eq!(queue.queued(), 1, "the writer waits");
                queue.update(key, Arc::new(update));
                tokio::task::yield_now().await;
                assert_eq!(queue.queued(), 0, "taken at once");
            });
        }

        let dir = TempDir::new();
        let Idle { queue, key, writer, .. } = idle(&dir);
        paused().block_on(async {
            tokio::spawn(writer);
            let start = tokio::time::Instant::now();
            queue.update(key, chunk("m", "Hello"));
            queue.flush().await;
            assert!(start.elapsed() < WINDOW, "a flush waited for the window");
        });
    }

    #[test]
    fn updates_that_change_nothing_stored_are_not_queued() {
        let dir = TempDir::new();
        let Idle { key, queue, .. } = idle(&dir);
        queue.update(key, Arc::new(Update::State(SessionState::Running)));
        queue.update(key, Arc::new(Update::State(SessionState::Unknown)));
        queue.update(key, Arc::new(Update::Other));
        assert_eq!(queue.pending(), 0);
        assert_eq!(queue.queued(), 0);
    }

    /// A burst of chunks of a message is one record however long (the queue does not grow with
    /// them); written, one entry in one transaction.
    #[test]
    fn a_burst_of_chunks_is_one_record_then_one_entry_in_one_transaction() {
        const CHUNKS: usize = 10_000;
        let dir = TempDir::new();
        let idle = idle(&dir);
        for number in 0..CHUNKS {
            idle.queue.update(idle.key, chunk("m", &format!("{number} ")));
            assert_eq!(idle.queue.queued(), 1);
        }
        assert_eq!(idle.queue.pending(), CHUNKS);

        let (store, key, transactions) = idle.write();
        assert_eq!(transactions, 1);
        let text = (0..CHUNKS).fold(String::new(), |mut text, number| {
            use std::fmt::Write as _;
            let _ = write!(text, "{number} ");
            text
        });
        assert_eq!(
            entries(&store, key),
            [Entry::Message {
                role: MessageRole::Agent,
                id: Some("m".into()),
                text,
                content: Vec::new(),
            }]
        );
    }

    /// A tool call patched K times while queued is one record holding only the patches still
    /// needed, written once.
    #[test]
    fn a_tool_call_patched_many_times_is_written_once() {
        const PATCHES: usize = 500;
        let dir = TempDir::new();
        let idle = idle(&dir);
        let patch = |number: usize| {
            Arc::new(Update::ToolCall(ToolCall {
                id: "call-1".into(),
                status: Some(ToolStatus::InProgress),
                content: Some(vec![ToolContent::Text(format!("line {number}"))]),
                ..ToolCall::default()
            }))
        };
        idle.queue.update(
            idle.key,
            Arc::new(Update::ToolCall(ToolCall {
                id: "call-1".into(),
                title: Some("Run".into()),
                kind: Some(ToolKind::Execute),
                ..ToolCall::default()
            })),
        );
        for number in 0..PATCHES {
            idle.queue.update(idle.key, patch(number));
        }
        assert_eq!(idle.queue.queued(), 1);
        // The first (its title and kind) and the last: every other one is set again after it.
        assert_eq!(idle.queue.queued_updates().len(), 2);

        let (store, key, transactions) = idle.write();
        assert_eq!(transactions, 1);
        assert_eq!(
            entries(&store, key),
            [Entry::ToolCall(ToolCall {
                id: "call-1".into(),
                title: Some("Run".into()),
                kind: Some(ToolKind::Execute),
                status: Some(ToolStatus::InProgress),
                content: Some(vec![ToolContent::Text(format!("line {}", PATCHES - 1))]),
                ..ToolCall::default()
            })]
        );
    }

    /// A tool call's capabilities are a field of their own: a later patch that does not set
    /// them keeps the earlier one that does.
    #[test]
    fn a_tool_calls_capabilities_survive_folding() {
        use gargouille_model::agent::ToolCapabilities;

        let dir = TempDir::new();
        let idle = idle(&dir);
        idle.queue.update(
            idle.key,
            Arc::new(Update::ToolCall(ToolCall {
                id: "watch".into(),
                status: Some(ToolStatus::InProgress),
                capabilities: Some(ToolCapabilities { cancel: true }),
                ..ToolCall::default()
            })),
        );
        idle.queue.update(
            idle.key,
            Arc::new(Update::ToolCall(ToolCall {
                id: "watch".into(),
                status: Some(ToolStatus::Paused),
                ..ToolCall::default()
            })),
        );
        assert_eq!(idle.queue.queued_updates().len(), 2);
        let (store, key, _) = idle.write();
        assert_eq!(
            entries(&store, key),
            [Entry::ToolCall(ToolCall {
                id: "watch".into(),
                status: Some(ToolStatus::Paused),
                capabilities: Some(ToolCapabilities { cancel: true }),
                ..ToolCall::default()
            })]
        );
    }

    /// A terminal's output streamed while queued is one record (the queue does not grow with
    /// it), written in one transaction.
    #[test]
    fn a_terminals_output_is_one_record_then_one_piece() {
        const CHUNKS: usize = 2_000;
        let dir = TempDir::new();
        let idle = idle(&dir);
        let mut all = Vec::new();
        for number in 0..CHUNKS {
            let bytes = format!("{number}\n").into_bytes();
            all.extend_from_slice(&bytes);
            idle.queue.update(
                idle.key,
                Arc::new(Update::TerminalOutput {
                    id: "term".into(),
                    data: bytes.into(),
                }),
            );
            assert_eq!(idle.queue.queued(), 1);
        }
        assert_eq!(idle.queue.pending(), CHUNKS);
        let (store, key, transactions) = idle.write();
        assert_eq!(transactions, 1);
        let [Entry::Terminal(terminal)] = &entries(&store, key)[..] else {
            panic!("not one terminal");
        };
        assert_eq!(terminal.output_bytes, all.len() as u64);
        assert_eq!(store.read(|r| r.terminal_output(key, 1)).unwrap().unwrap(), all);
    }

    /// A terminal writing more than the store keeps while a write runs: the queue holds no more
    /// than is kept (the oldest chunks let go as they come), and what was let go is counted.
    #[test]
    fn a_terminals_output_queued_holds_no_more_than_is_kept() {
        const CHUNK: usize = 1024;
        let dir = TempDir::new();
        let idle = idle(&dir);
        let chunks = 3 * TERMINAL_OUTPUT_KEPT / CHUNK;
        let mut all = Vec::new();
        for number in 0..chunks {
            let bytes = vec![u8::try_from(number % 251).unwrap(); CHUNK];
            all.extend_from_slice(&bytes);
            idle.queue.update(
                idle.key,
                Arc::new(Update::TerminalOutput {
                    id: "term".into(),
                    data: bytes.into(),
                }),
            );
        }
        let held: usize = idle
            .queue
            .queued_updates()
            .iter()
            .map(|update| terminal_bytes(update))
            .sum();
        assert!(held < TERMINAL_OUTPUT_KEPT + CHUNK, "{held} bytes held");
        let (store, key, _) = idle.write();
        let [Entry::Terminal(terminal)] = &entries(&store, key)[..] else {
            panic!("not one terminal");
        };
        assert_eq!(terminal.output_bytes, TERMINAL_OUTPUT_KEPT as u64);
        assert_eq!(terminal.output_dropped, (all.len() - TERMINAL_OUTPUT_KEPT) as u64);
        assert_eq!(
            store.read(|r| r.terminal_output(key, 1)).unwrap().unwrap(),
            &all[all.len() - TERMINAL_OUTPUT_KEPT..]
        );
    }

    /// Only the session's latest background list is written: a later one replaces the one
    /// queued, where it is.
    #[test]
    fn only_the_latest_background_list_is_written() {
        use gargouille_model::agent::BackgroundWork;

        let dir = TempDir::new();
        let idle = idle(&dir);
        for listed in [
            Some(vec![BackgroundWork::ToolCall("a".into())]),
            None,
            Some(vec![BackgroundWork::Terminal("t".into())]),
        ] {
            idle.queue.update(idle.key, Arc::new(Update::Background(listed)));
        }
        assert_eq!(idle.queue.queued(), 1);
        let (store, key, _) = idle.write();
        assert_eq!(
            store.read(|r| r.session(key)).unwrap().unwrap().background,
            Some(vec![BackgroundWork::Terminal("t".into())])
        );
    }

    #[test]
    fn folded_records_are_written_as_their_updates_one_by_one_would_be() {
        let call = |status, content: Option<&str>| {
            Arc::new(Update::ToolCall(ToolCall {
                id: "call-1".into(),
                title: Some("Run".into()),
                kind: Some(ToolKind::Execute),
                status: Some(status),
                content: content.map(|text| vec![ToolContent::Text(text.into())]),
                ..ToolCall::default()
            }))
        };
        let plan = |id: &str, status| {
            Arc::new(Update::Plan {
                id: id.into(),
                plan: Plan::Items(vec![PlanEntry {
                    content: "Step".into(),
                    priority: PlanPriority::High,
                    status,
                }]),
            })
        };
        let summary = |text: &str| {
            Arc::new(Update::CompactionSummary {
                id: "cmp-1".into(),
                content: SummaryContent::Text(text.into()),
            })
        };
        // The second usage leaves the first one's cost (a v2 patch): folded, it keeps it.
        let usage = |used, cost| Arc::new(Update::Usage { used, size: 100, cost });
        let thought = Arc::new(Update::Message(MessageChunk {
            role: MessageRole::Thought,
            id: None,
            text: "hmm".into(),
            replaces: false,
        }));
        let updates = [
            chunk("m-1", "Good "),
            chunk("m-1", "day"),
            plan("plan-1", PlanStatus::Pending),
            plan("plan-2", PlanStatus::Pending),
            usage(
                1,
                Patch::Set(Cost {
                    amount: 0.5,
                    currency: "USD".into(),
                }),
            ),
            call(ToolStatus::Pending, None),
            call(ToolStatus::InProgress, Some("out")),
            call(ToolStatus::Completed, Some("output")),
            usage(2, Patch::Unchanged),
            plan("plan-1", PlanStatus::InProgress),
            Arc::new(Update::PlanRemoved { id: "plan-2".into() }),
            plan("plan-2", PlanStatus::Completed),
            summary("One"),
            summary("Two"),
            thought.clone(),
            thought,
            chunk("m-1", "again"),
            plan("plan-1", PlanStatus::Completed),
        ];
        // One by one, in a store of their own.
        let one_by_one = TempDir::new();
        let expected = idle(&one_by_one);
        for update in &updates {
            expected
                .store
                .write(|w| w.apply_update(expected.key, update, Timestamp(2)))
                .unwrap();
        }

        let dir = TempDir::new();
        let idle = idle(&dir);
        for update in &updates {
            idle.queue.update(idle.key, Arc::clone(update));
        }
        // The first message, plan-1, plan-2, the usage, the tool call, plan-2 removed, then again
        // (not folded across its removal), the compaction, the thought, the message again.
        assert_eq!(idle.queue.queued(), 10);
        assert_eq!(idle.queue.pending(), updates.len());

        let (store, key, transactions) = idle.write();
        assert_eq!(transactions, 1);
        let read = |store: &Store, key| store.read(|r| r.transcript(key)).unwrap().unwrap();
        let (folded, one_by_one) = (read(&store, key), read(&expected.store, expected.key));
        assert_eq!(
            folded.entries.iter().map(|entry| &entry.entry).collect::<Vec<_>>(),
            one_by_one.entries.iter().map(|entry| &entry.entry).collect::<Vec<_>>()
        );
        assert_eq!(folded.usage, one_by_one.usage);
        assert_eq!(
            folded.usage.and_then(|usage| usage.cost).map(|cost| cost.amount),
            Some(0.5)
        );
    }

    /// ACP v2's whole messages and content appended to a tool call fold too, as written one by one.
    #[test]
    fn whole_messages_and_appended_tool_content_fold_as_written_one_by_one() {
        let message = |text: &str, replaces| {
            Arc::new(Update::Message(MessageChunk {
                role: MessageRole::Agent,
                id: Some("m-1".into()),
                text: text.into(),
                replaces,
            }))
        };
        let text = |text: &str| ToolContent::Text(text.into());
        let call = |content: Option<&str>, appended: &[&str]| {
            Arc::new(Update::ToolCall(ToolCall {
                id: "call-1".into(),
                content: content.map(|content| vec![text(content)]),
                appended: appended.iter().map(|piece| text(piece)).collect(),
                ..ToolCall::default()
            }))
        };
        let updates = [
            message("Good", false),
            message("Hello", true),
            message(", world", false),
            call(Some("a"), &[]),
            call(None, &["b"]),
            call(None, &["c", "d"]),
            message("", true),
            message("Bye", false),
            call(Some("x"), &["y"]),
            call(None, &["z"]),
        ];
        let one_by_one = TempDir::new();
        let expected = idle(&one_by_one);
        for update in &updates {
            expected
                .store
                .write(|w| w.apply_update(expected.key, update, Timestamp(2)))
                .unwrap();
        }
        let dir = TempDir::new();
        let idle = idle(&dir);
        for update in &updates {
            idle.queue.update(idle.key, Arc::clone(update));
        }
        let (store, key, _) = idle.write();
        let read = |store: &Store, key| store.read(|r| r.transcript(key)).unwrap().unwrap();
        let (folded, one_by_one) = (read(&store, key), read(&expected.store, expected.key));
        let entries = |transcript: &gargouille_model::agent::Transcript| {
            transcript
                .entries
                .iter()
                .map(|entry| entry.entry.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(entries(&folded), entries(&one_by_one));
        let Entry::ToolCall(call) = &entries(&folded)[1] else {
            panic!("{folded:?}");
        };
        assert_eq!(call.content, Some(vec![text("x"), text("y"), text("z")]));
    }

    /// A message between sessions streamed piece by piece is one record, written once, as its
    /// updates one by one would be.
    #[test]
    fn a_message_between_sessions_is_folded_and_written_once() {
        use gargouille_model::agent::{Patch, SessionContent, SessionMessage};

        let dir = TempDir::new();
        let idle = idle(&dir);
        let key = idle.key;
        let piece = |text: &str| {
            Arc::new(Update::SessionMessageChunk {
                id: "from-parent".into(),
                content: SessionContent::Text(text.into()),
            })
        };
        idle.queue.update(
            key,
            Arc::new(Update::SessionMessage(SessionMessage {
                id: "from-parent".into(),
                sender: Patch::Set(SessionId("s".into())),
                ..SessionMessage::default()
            })),
        );
        for text in ["Find ", "out ", "why."] {
            idle.queue.update(key, piece(text));
        }
        assert_eq!(idle.queue.queued(), 1);
        let (store, key, transactions) = idle.write();

        assert_eq!(transactions, 1);
        assert_eq!(
            entries(&store, key),
            [Entry::SessionMessage {
                id: "from-parent".into(),
                sender: Some(SessionId("s".into())),
                recipient: None,
                sender_message: None,
                recipient_message: None,
                content: vec![SessionContent::Text("Find out why.".into())],
            }]
        );
    }

    /// A sub-agent's announcement is written without waiting, its caller told the child's key;
    /// a flush waiting meanwhile waits for what the caller queues then.
    #[test]
    fn an_announcement_tells_its_caller_the_key_of_the_child_and_a_flush_waits_for_what_follows() {
        use gargouille_model::agent::{Patch, SubagentUpdate};

        let dir = TempDir::new();
        let Idle {
            store,
            key: parent,
            queue,
            writer,
            ..
        } = idle(&dir);
        let announce = Arc::new(Update::Subagent(SubagentUpdate {
            child: SessionId("c".into()),
            title: Patch::Set("Child".into()),
            description: Patch::Unchanged,
            cwd: Patch::Unchanged,
            additional_directories: Patch::Unchanged,
            capabilities: Patch::Unchanged,
            state: Patch::Unchanged,
            background: None,
        }));
        let told = Arc::new(Mutex::new(None));
        let (on_stored, then) = (Arc::clone(&told), queue.clone());
        queue.subagent(
            parent,
            announce,
            Box::new(move |key| {
                *on_stored.lock().unwrap() = Some(key);
                if let Some(child) = key {
                    then.update(child, chunk("m-1", "held"));
                }
            }),
        );
        let runtime = paused();
        runtime.spawn(writer);
        // No window: urgent. The flush waits for the child's message the callback queued.
        runtime.block_on(queue.flush());

        let child = told.lock().unwrap().unwrap().unwrap();
        assert_eq!(store.read(|r| r.session(child)).unwrap().unwrap().parent, Some(parent));
        assert!(matches!(&entries(&store, child)[..], [Entry::Message { text, .. }] if text == "held"));
    }

    /// The engine dropped while a sub-agent's announcement is written: the events it releases
    /// (queued by its caller once told the child's key) are still taken, and the drain waits for
    /// them. Deterministic: the caller is told only once the drain began.
    #[test]
    fn a_drain_waits_for_the_events_an_announcement_in_flight_releases() {
        use gargouille_model::agent::{Patch, SubagentUpdate};

        let dir = TempDir::new();
        let Idle {
            store,
            key: parent,
            queue,
            writer,
            ..
        } = idle(&dir);
        let announce = Arc::new(Update::Subagent(SubagentUpdate {
            child: SessionId("c".into()),
            title: Patch::Set("Child".into()),
            description: Patch::Unchanged,
            cwd: Patch::Unchanged,
            additional_directories: Patch::Unchanged,
            capabilities: Patch::Unchanged,
            state: Patch::Unchanged,
            background: None,
        }));
        let told = Arc::new(Mutex::new(None));
        let (on_stored, then) = (Arc::clone(&told), queue.clone());
        queue.subagent(
            parent,
            announce,
            Box::new(move |key| {
                // Written, and the engine is being dropped: what was held is released now.
                while then.open.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(1));
                }
                *on_stored.lock().unwrap() = Some(key);
                if let Some(child) = key {
                    then.update(child, chunk("m-1", "held"));
                }
            }),
        );
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        runtime.spawn(writer);

        queue.drain();
        drop(runtime);
        drop(store);

        let child = told.lock().unwrap().unwrap().unwrap();
        let store = Store::open(&dir.0.join("gargouille.db")).unwrap();
        assert!(
            matches!(&entries(&store, child)[..], [Entry::Message { text, .. }] if text == "held"),
            "{:?}",
            entries(&store, child)
        );
    }

    /// The engine dropped while its writer gets no time at all (a loaded machine): what was
    /// queued is written all the same, whatever the time it takes. Deterministic: the writer
    /// never runs, the drain writes it all.
    #[test]
    fn a_drain_writes_what_its_writer_never_got_to() {
        let dir = TempDir::new();
        let Idle {
            store,
            key,
            queue,
            writer,
            mut changes,
        } = idle(&dir);
        let count = BATCH * 2 + 3;
        for number in 0..count {
            queue.update(key, chunk(&format!("m-{number}"), &number.to_string()));
        }

        queue.drain();
        drop(writer);

        let entries = entries(&store, key);
        assert_eq!(entries.len(), count);
        assert!(matches!(&entries[count - 1], Entry::Message { text, .. } if *text == (count - 1).to_string()));
        assert_eq!(queue.pending(), 0);
        // In one transaction, published.
        assert_eq!(std::iter::from_fn(|| changes.try_recv().ok()).count(), 1);
    }

    /// A record queued while the drain is between its steps (by a send that found the queue
    /// still open just before the drain closed it) is written too, or refused: never taken and
    /// then lost. Deterministic: queued when the drain lets go of the lock the second time.
    #[test]
    fn a_record_queued_while_the_drain_is_between_its_steps_is_written() {
        let dir = TempDir::new();
        let Idle {
            store,
            key,
            queue,
            writer,
            ..
        } = idle(&dir);
        queue.update(key, chunk("m-0", "0"));
        let (late, calls) = (queue.clone(), Arc::new(AtomicUsize::new(0)));
        *queue.state.unlocked.lock().unwrap() = Some(Box::new(move || {
            if calls.fetch_add(1, Ordering::AcqRel) == 1 {
                // Past the open check already, as a send racing the drain is.
                late.push(Record::Update(key, chunk("m-1", "1"), Timestamp::now()));
            }
        }));

        queue.drain();
        drop(writer);

        // Taken, so written; refused, nothing was taken.
        assert_eq!(queue.pending(), 0);
        let texts: Vec<String> = entries(&store, key)
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Message { text, .. } => Some(text),
                _ => None,
            })
            .collect();
        assert!(texts == ["0"] || texts == ["0", "1"], "{texts:?}");
    }

    /// The drain done before the writer ever ran (a starved runtime): the writer ends at once
    /// when it does run, instead of waiting for a record forever. Deterministic: a paused clock
    /// moves to the timeout only when every task waits.
    #[test]
    fn a_writer_first_polled_after_the_drain_ends() {
        let dir = TempDir::new();
        let Idle { queue, writer, .. } = idle(&dir);
        queue.drain();

        let ended = paused().block_on(async { tokio::time::timeout(Duration::from_secs(60), writer).await });
        assert!(ended.is_ok(), "the writer waits forever");
        drop(queue);
    }
}
