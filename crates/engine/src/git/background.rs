//! Snapshots when background work ends (ACP v2): a session working in a worktree whose agent
//! reports its background work is snapshotted, while idle, once an item of its list ends (a tool
//! call's final status, a terminal's exit status, a child told idle, an item leaving the list,
//! the list emptying), as at a turn's end.
//!
//! What its agent tells about the session ([`Background::observed`], from the engine's `Publish`,
//! in order) is followed per session: its latest list, whether a turn of Gargouille's runs, and
//! whether the agent says it works (a follow-up of its own). An ending while a turn of
//! Gargouille's runs is left to the turn's end; one while the agent works, to when it tells idle.
//! Otherwise it starts a batch, which the endings that follow join: one snapshot per batch,
//! [`DEBOUNCE`] after its first ending, under the session's git lock (never with a turn's end or
//! the next turn). A turn starting cancels the batch: its end snapshots the worktree. Nothing for
//! an agent that never listed its work, nor while its list is not known (left out after being
//! reported): what ends then cannot be told apart.
//!
//! Only the sessions working in a worktree are followed, from when their agent is attached
//! ([`Background::attached`]: its connection's epoch, so a former agent's events are ignored)
//! until it ends ([`Background::detached`]) and its batch is done, or the session is deleted.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gargouille_model::agent::{BackgroundWork, Patch, SessionKey, SessionState, SubagentState, ToolStatus, Update};

/// How long a batch waits after its first ending before its snapshot: endings close together
/// give one, and a chatty agent at most one per session this often.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(500);

/// The sessions followed.
#[derive(Default)]
pub(crate) struct Background {
    sessions: Mutex<HashMap<SessionKey, Watch>>,
    /// Numbers connections' epochs and batches.
    next: AtomicU64,
    /// Tests hold the batches until they release them, instead of [`DEBOUNCE`].
    #[cfg(test)]
    held: tokio::sync::watch::Sender<bool>,
    /// How many snapshots the batches attempted.
    attempts: std::sync::atomic::AtomicUsize,
}

/// One session, as its agent told.
#[derive(Default)]
struct Watch {
    /// Its agent's connection; `None` once it ended.
    epoch: Option<u64>,
    /// Its latest list; `None`: never reported, or not known.
    listed: Option<Vec<BackgroundWork>>,
    /// Gargouille's turns running (a turn's end snapshots the worktree).
    turns: u32,
    /// The agent says it works (`running`, `requires_action`) outside Gargouille's turns.
    busy: bool,
    /// Something ended while the agent worked: a batch when it tells idle.
    deferred: bool,
    /// The batch waiting, by number.
    pending: Option<u64>,
    /// Batches whose task has not returned yet.
    tasks: u32,
}

impl Watch {
    fn lists(&self, item: &BackgroundWork) -> bool {
        self.listed.as_ref().is_some_and(|listed| listed.contains(item))
    }

    /// Nothing more to follow: its agent ended, no turn, no batch.
    fn done(&self) -> bool {
        self.epoch.is_none() && self.turns == 0 && self.pending.is_none() && self.tasks == 0
    }
}

impl Background {
    fn lock(&self) -> MutexGuard<'_, HashMap<SessionKey, Watch>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Session `key`, working in a worktree, has a new agent: followed from now on, nothing known
    /// of its list. Its connection's epoch.
    pub(crate) fn attached(&self, key: SessionKey) -> u64 {
        let epoch = self.next.fetch_add(1, Ordering::Relaxed);
        let mut sessions = self.lock();
        let watch = sessions.entry(key).or_default();
        watch.epoch = Some(epoch);
        watch.listed = None;
        watch.busy = false;
        watch.deferred = false;
        epoch
    }

    /// Session `key`'s agent of `epoch` ended: what it listed is not known any more. Forgotten
    /// once its batch is done.
    pub(crate) fn detached(&self, key: SessionKey, epoch: u64) {
        let mut sessions = self.lock();
        let Some(watch) = sessions.get_mut(&key) else {
            return;
        };
        if watch.epoch != Some(epoch) {
            return;
        }
        watch.epoch = None;
        watch.listed = None;
        watch.busy = false;
        watch.deferred = false;
        if watch.done() {
            sessions.remove(&key);
        }
    }

    /// Session `key` was deleted: forgotten, its batch cancelled.
    pub(crate) fn forget(&self, key: SessionKey) {
        self.lock().remove(&key);
    }

    /// Its agent of `epoch` told `update` about session `key`, in order: the batch to start, when
    /// it is the first ending of one.
    pub(crate) fn observed(&self, key: SessionKey, epoch: u64, update: &Update) -> Option<u64> {
        let mut sessions = self.lock();
        let watch = sessions.get_mut(&key).filter(|watch| watch.epoch == Some(epoch))?;
        let ended = match update {
            Update::Background(listed) => {
                // An item leaving the list ended (the list emptying too).
                let left = match (&watch.listed, listed) {
                    (Some(before), Some(now)) => {
                        let now: HashSet<&BackgroundWork> = now.iter().collect();
                        before.iter().any(|item| !now.contains(item))
                    }
                    _ => false,
                };
                watch.listed.clone_from(listed);
                left
            }
            Update::ToolCall(call) if call.status.is_some_and(ToolStatus::is_final) => {
                watch.lists(&BackgroundWork::ToolCall(call.id.clone()))
            }
            Update::Terminal(terminal) if matches!(terminal.exit, Patch::Set(_)) => {
                watch.lists(&BackgroundWork::Terminal(terminal.id.clone()))
            }
            Update::Subagent(child) if matches!(child.state, Patch::Set(SubagentState::Idle { .. })) => {
                watch.lists(&BackgroundWork::Subagent(child.child.clone()))
            }
            Update::State(state) => {
                watch.busy = matches!(state, SessionState::Running | SessionState::RequiresAction);
                !watch.busy && std::mem::take(&mut watch.deferred)
            }
            _ => false,
        };
        if !ended || watch.turns > 0 {
            return None;
        }
        if watch.busy {
            watch.deferred = true;
            return None;
        }
        if watch.pending.is_some() {
            return None;
        }
        let batch = self.next.fetch_add(1, Ordering::Relaxed);
        watch.pending = Some(batch);
        watch.tasks += 1;
        Some(batch)
    }

    /// A task of session `key`'s batches returned (or never ran).
    pub(crate) fn task_done(&self, key: SessionKey) {
        let mut sessions = self.lock();
        if let Some(watch) = sessions.get_mut(&key) {
            watch.tasks = watch.tasks.saturating_sub(1);
            if watch.done() {
                sessions.remove(&key);
            }
        }
    }

    /// A turn of Gargouille's starts in session `key`: its batch cancelled (the turn's end
    /// snapshots the worktree).
    pub(crate) fn turn_starts(&self, key: SessionKey) {
        if let Some(watch) = self.lock().get_mut(&key) {
            watch.turns += 1;
            watch.pending = None;
            watch.deferred = false;
        }
    }

    /// That turn ended (its end's snapshot to come, under the lock).
    pub(crate) fn turn_ended(&self, key: SessionKey) {
        let mut sessions = self.lock();
        if let Some(watch) = sessions.get_mut(&key) {
            watch.turns = watch.turns.saturating_sub(1);
            if watch.done() {
                sessions.remove(&key);
            }
        }
    }

    /// Whether batch `batch` of session `key` still waits; then `then` (taking the session's git
    /// lock, say) while that holds.
    pub(crate) fn waiting<T>(&self, key: SessionKey, batch: u64, then: impl FnOnce() -> T) -> Option<T> {
        let sessions = self.lock();
        let waits = sessions.get(&key).is_some_and(|watch| watch.pending == Some(batch));
        waits.then(then)
    }

    /// Batch `batch` of session `key` is due, the session's git lock held: whether its snapshot
    /// is taken now (not cancelled; the session idle). The agent working, it waits until it tells
    /// idle.
    pub(crate) fn due(&self, key: SessionKey, batch: u64) -> bool {
        let mut sessions = self.lock();
        let Some(watch) = sessions.get_mut(&key) else {
            return false;
        };
        if watch.pending != Some(batch) {
            return false;
        }
        watch.pending = None;
        if watch.turns > 0 {
            return false;
        }
        if watch.busy {
            watch.deferred = true;
            return false;
        }
        true
    }

    /// Waits [`DEBOUNCE`] (in tests, while held, until released).
    pub(crate) async fn debounce(&self) {
        #[cfg(test)]
        {
            let mut held = self.held.subscribe();
            if *held.borrow() {
                let _ = held.wait_for(|held| !*held).await;
                return;
            }
        }
        tokio::time::sleep(DEBOUNCE).await;
    }

    /// A batch attempts its snapshot.
    pub(crate) fn attempt(&self) {
        self.attempts.fetch_add(1, Ordering::Relaxed);
    }

    /// Batches wait until [`Background::release`] instead of [`DEBOUNCE`].
    #[cfg(test)]
    pub(crate) fn hold(&self) {
        self.held.send_replace(true);
    }

    /// The batches held go.
    #[cfg(test)]
    pub(crate) fn release(&self) {
        self.held.send_replace(false);
    }

    /// No batch waits, nor runs.
    #[cfg(test)]
    pub(crate) fn settled(&self) -> bool {
        self.lock()
            .values()
            .all(|watch| watch.pending.is_none() && watch.tasks == 0)
    }

    /// How many snapshots the batches attempted.
    #[cfg(test)]
    pub(crate) fn attempts(&self) -> usize {
        self.attempts.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use gargouille_model::agent::{
        ExitStatus, SessionId, StopReason, SubagentUpdate, TerminalUpdate, ToolCall, ToolStatus,
    };

    use super::*;

    const KEY: SessionKey = SessionKey(7);

    fn terminal(id: &str) -> BackgroundWork {
        BackgroundWork::Terminal(id.into())
    }

    fn listed(items: &[BackgroundWork]) -> Update {
        Update::Background(Some(items.to_vec()))
    }

    fn exited(id: &str) -> Update {
        Update::Terminal(TerminalUpdate {
            id: id.into(),
            exit: Patch::Set(ExitStatus::default()),
            ..TerminalUpdate::default()
        })
    }

    fn state(state: SessionState) -> Update {
        Update::State(state)
    }

    fn idle() -> Update {
        state(SessionState::Idle {
            stop_reason: StopReason::EndTurn,
            error: None,
        })
    }

    #[test]
    fn an_item_ending_starts_one_batch_that_the_next_ones_join() {
        let background = Background::default();
        let epoch = background.attached(KEY);
        let items = [terminal("a"), terminal("b"), BackgroundWork::ToolCall("c".into())];
        assert_eq!(background.observed(KEY, epoch, &listed(&items)), None);
        let batch = background.observed(KEY, epoch, &exited("a")).expect("a batch");
        // Joined.
        assert_eq!(background.observed(KEY, epoch, &listed(&items[1..])), None);
        let ended = Update::ToolCall(ToolCall {
            id: "c".into(),
            status: Some(ToolStatus::Completed),
            ..ToolCall::default()
        });
        assert_eq!(background.observed(KEY, epoch, &ended), None);
        assert!(background.due(KEY, batch));
        assert!(!background.due(KEY, batch), "taken once");
        // The next ending, a new batch: the list emptying.
        assert!(background.observed(KEY, epoch, &listed(&[])).is_some());
    }

    #[test]
    fn nothing_starts_a_batch_without_a_known_list() {
        let background = Background::default();
        let epoch = background.attached(KEY);
        // Never listed.
        assert_eq!(background.observed(KEY, epoch, &exited("a")), None);
        assert_eq!(background.observed(KEY, epoch, &listed(&[])), None);
        // Listed, then not known: what ends, and the list coming back shorter, start nothing.
        background.observed(KEY, epoch, &listed(&[terminal("a"), terminal("b")]));
        background.observed(KEY, epoch, &Update::Background(None));
        assert_eq!(background.observed(KEY, epoch, &exited("a")), None);
        assert_eq!(background.observed(KEY, epoch, &listed(&[terminal("b")])), None);
        // What is not listed ending starts nothing either.
        assert_eq!(background.observed(KEY, epoch, &exited("z")), None);
    }

    #[test]
    fn a_child_told_idle_ends_its_item() {
        let background = Background::default();
        let epoch = background.attached(KEY);
        let child = SessionId("child".into());
        background.observed(KEY, epoch, &listed(&[BackgroundWork::Subagent(child.clone())]));
        let told = |state| {
            Update::Subagent(SubagentUpdate {
                child: child.clone(),
                title: Patch::Unchanged,
                description: Patch::Unchanged,
                cwd: Patch::Unchanged,
                additional_directories: Patch::Unchanged,
                capabilities: Patch::Unchanged,
                state: Patch::Set(state),
                background: None,
            })
        };
        assert_eq!(background.observed(KEY, epoch, &told(SubagentState::Running)), None);
        assert!(
            background
                .observed(KEY, epoch, &told(SubagentState::Idle { stop_reason: None }))
                .is_some()
        );
    }

    #[test]
    fn a_turn_cancels_the_batch_and_what_ends_during_it_is_its_ends() {
        let background = Background::default();
        let epoch = background.attached(KEY);
        background.observed(KEY, epoch, &listed(&[terminal("a"), terminal("b")]));
        let batch = background.observed(KEY, epoch, &exited("a")).unwrap();
        background.turn_starts(KEY);
        assert_eq!(background.observed(KEY, epoch, &exited("b")), None);
        background.turn_ended(KEY);
        assert!(!background.due(KEY, batch), "cancelled");
    }

    #[test]
    fn what_ends_while_the_agent_works_waits_until_it_tells_idle() {
        let background = Background::default();
        let epoch = background.attached(KEY);
        background.observed(KEY, epoch, &listed(&[terminal("a"), terminal("b")]));
        // A batch that comes due while the agent works (a follow-up of its own) waits too.
        let batch = background.observed(KEY, epoch, &exited("a")).unwrap();
        background.observed(KEY, epoch, &state(SessionState::Running));
        assert!(!background.due(KEY, batch));
        assert_eq!(background.observed(KEY, epoch, &exited("b")), None);
        let again = background.observed(KEY, epoch, &idle()).expect("once idle");
        assert!(background.due(KEY, again));
        // Idle again, nothing ended: nothing.
        assert_eq!(background.observed(KEY, epoch, &idle()), None);
    }

    #[test]
    fn a_former_agent_is_not_followed_and_a_session_is_forgotten_once_done() {
        let background = Background::default();
        let former = background.attached(KEY);
        let epoch = background.attached(KEY);
        background.observed(KEY, epoch, &listed(&[terminal("a")]));
        assert_eq!(background.observed(KEY, former, &listed(&[])), None);
        background.detached(KEY, former);
        let batch = background.observed(KEY, epoch, &exited("a")).unwrap();
        // Its agent ended, its batch still goes; then it is forgotten.
        background.detached(KEY, epoch);
        assert!(background.due(KEY, batch));
        background.task_done(KEY);
        assert!(background.lock().is_empty());
        // Deleted: forgotten at once, its batch cancelled.
        let epoch = background.attached(KEY);
        background.observed(KEY, epoch, &listed(&[terminal("a")]));
        let batch = background.observed(KEY, epoch, &exited("a")).unwrap();
        background.forget(KEY);
        assert_eq!(background.waiting(KEY, batch, || ()), None);
        assert!(!background.due(KEY, batch));
    }
}
