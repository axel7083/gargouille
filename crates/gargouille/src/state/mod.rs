//! The bridge between the engine and the views: what the views read, kept current.
//!
//! The engine runs on its own threads and publishes what each write changed. One task here
//! drains those changes, asks the engine for the touched rows and items (off the main thread),
//! then applies them all in **one** update: every list and every open item a change touches is
//! notified in the same frame, so "done" in the item panel and the inbox row disappear together.
//!
//! Views never write data: they call the engine, and see the result through the bridge.
//!
//! Sessions with agents follow the same path ([`SessionList`], [`SessionModel`]): the list of sessions is read again
//! when one changed, and an open session reads only the entries from the first one that changed
//! on. What the agents are doing (running, waiting for the user, idle) is not stored: it comes
//! from the engine's agent events, as they say it.

mod sessions;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::future::Either;
use gargouille_engine::{Change, Changed, Engine, InboxQuery, InboxRow, ItemView, RecvError, Status, TryRecvError};
use gargouille_model::agent::{SessionKey, SessionState, Update, Window};
use gargouille_model::{Care, ItemKey, ItemRef, ItemState, ItemType};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task, WeakEntity};

pub use self::sessions::{SessionList, SessionModel, SessionRow, TRANSCRIPT_PAGE, title as session_title};

use crate::text;

/// One row of a list, ready to draw: strings converted once, here, not in `render`.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The item.
    pub key: ItemKey,
    /// Its title.
    pub title: SharedString,
    /// Pull request, issue, ticket…
    pub item_type: ItemType,
    /// Open, merged…
    pub state: ItemState,
    /// Whether it needs the user.
    pub care: Care,
    /// The line under the title: where it is, and why it is here.
    pub meta: SharedString,
    /// Marked done.
    pub done: bool,
}

impl Row {
    fn from_inbox(row: &InboxRow) -> Self {
        let item = &row.item;
        let place = reference(&item.key);
        let meta = match row.reason {
            Some(reason) => format!("{place} · {}", text(&format!("reason.{}", reason.as_str()))),
            None => place.clone(),
        };
        Self {
            key: item.key.clone(),
            title: item.title.clone().into(),
            item_type: item.item_type,
            state: item.state,
            care: row.care,
            meta: meta.into(),
            done: row.done,
        }
    }
}

/// How `key` is written where it is shown, without its source and host: `acme/widget#12`,
/// `acme/widget!7`, `KEY-7`.
#[must_use]
pub fn reference(key: &ItemKey) -> String {
    match key.item() {
        ItemRef::Issue(number) => format!("{}#{number}", key.path()),
        ItemRef::Change(number) => format!("{}!{number}", key.path()),
        ItemRef::Ticket(ticket) => ticket.clone(),
    }
}

/// A list kept current: the inbox, later saved views and searches. Views observe it.
#[derive(Debug)]
pub struct LiveQuery {
    query: InboxQuery,
    rows: Vec<Row>,
    loaded: bool,
}

impl LiveQuery {
    /// Its rows, in order.
    #[must_use]
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Whether it was read once (before that, it is loading, not empty).
    #[must_use]
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Replaces its rows (the bridge, and tests).
    pub fn set(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        self.loaded = true;
        if self.rows != rows {
            self.rows = rows;
            cx.notify();
        }
    }
}

/// An item open in a panel: shared by every panel showing it, kept current by the bridge.
#[derive(Debug)]
pub struct ItemModel {
    key: ItemKey,
    view: Option<ItemView>,
    error: Option<SharedString>,
}

impl ItemModel {
    /// The item.
    #[must_use]
    pub fn key(&self) -> &ItemKey {
        &self.key
    }

    /// What the engine knows of it; `None` until read, or when it is gone.
    #[must_use]
    pub fn view(&self) -> Option<&ItemView> {
        self.view.as_ref()
    }

    /// Why its details could not be read.
    #[must_use]
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    fn set(&mut self, view: Option<ItemView>, cx: &mut Context<Self>) {
        if self.view != view {
            self.view = view;
            cx.notify();
        }
    }

    fn set_error(&mut self, error: Option<SharedString>, cx: &mut Context<Self>) {
        if self.error != error {
            self.error = error;
            cx.notify();
        }
    }
}

/// Where syncing stands, for the status bar.
#[derive(Debug, Default)]
pub struct SyncStatus {
    status: Status,
}

impl SyncStatus {
    /// The engine's status.
    #[must_use]
    pub fn get(&self) -> &Status {
        &self.status
    }
}

/// Keeps the lists, the open items and the open sessions current. One per window's engine.
pub struct Bridge {
    engine: Arc<Engine>,
    inbox: Entity<LiveQuery>,
    status: Entity<SyncStatus>,
    /// Open items; an entry leaves when its last panel releases the model.
    items: HashMap<ItemKey, WeakEntity<ItemModel>>,
    /// The sessions with agents.
    sessions: Entity<SessionList>,
    /// Open sessions; an entry leaves when its last view releases the model.
    open_sessions: HashMap<SessionKey, WeakEntity<SessionModel>>,
    /// Open sessions whose transcript was not read yet.
    unread_windows: HashSet<SessionKey>,
    /// What each session's agent last said it is doing.
    states: HashMap<SessionKey, SessionState>,
    /// Wakes the task applying changes: a session was opened.
    wake: mpsc::UnboundedSender<()>,
    _changes: Task<()>,
    _status: Task<()>,
    _interrupts: Task<()>,
    _agent_events: Task<()>,
}

/// Something that needs the user now: a new item that needs them, told once per version (the
/// engine dedupes, across restarts).
#[derive(Debug, Clone, PartialEq)]
pub struct Interrupt {
    /// The item.
    pub key: ItemKey,
    /// Its title (untrusted text).
    pub title: SharedString,
}

impl gpui_kit::EventEmitter<Interrupt> for Bridge {}

impl std::fmt::Debug for Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bridge")
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

impl Bridge {
    /// Starts following `engine`.
    pub fn new(engine: Arc<Engine>, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| {
            let inbox = cx.new(|_| LiveQuery {
                query: InboxQuery::default(),
                rows: Vec::new(),
                loaded: false,
            });
            let status = cx.new(|_| SyncStatus::default());
            let sessions = cx.new(|_| SessionList::default());
            let (wake, woken) = mpsc::unbounded();
            let changes = follow_changes(Arc::clone(&engine), woken, cx);
            let status_task = follow_status(&engine, cx);
            let interrupts = follow_interrupts(&engine, cx);
            let agent_events = follow_agent_events(&engine, cx);
            // Listening to changes and notifications now: what the feeds bring reaches us.
            engine.sync_in_background();
            Self {
                engine,
                inbox,
                status,
                items: HashMap::new(),
                sessions,
                open_sessions: HashMap::new(),
                unread_windows: HashSet::new(),
                states: HashMap::new(),
                wake,
                _changes: changes,
                _status: status_task,
                _interrupts: interrupts,
                _agent_events: agent_events,
            }
        })
    }

    /// The engine, to call.
    #[must_use]
    pub fn engine(&self) -> &Arc<Engine> {
        &self.engine
    }

    /// The inbox: what is not done.
    #[must_use]
    pub fn inbox(&self) -> &Entity<LiveQuery> {
        &self.inbox
    }

    /// Where syncing stands.
    #[must_use]
    pub fn status(&self) -> &Entity<SyncStatus> {
        &self.status
    }

    /// The sessions with agents, and the configured agents.
    #[must_use]
    pub fn sessions(&self) -> &Entity<SessionList> {
        &self.sessions
    }

    /// The model of session `key`, shared with every other view showing it; its last entries are
    /// read now, by the task applying changes (so no change is missed meanwhile).
    pub fn open_session(&mut self, key: SessionKey, cx: &mut Context<Self>) -> Entity<SessionModel> {
        if let Some(model) = self.open_sessions.get(&key).and_then(WeakEntity::upgrade) {
            return model;
        }
        let summary = self.sessions.read(cx).summary(key).cloned();
        let state = self.states.get(&key).cloned();
        let engine = Arc::clone(&self.engine);
        let model = cx.new(|cx| {
            let mut model = SessionModel::new(key, engine, summary);
            model.set_state(state, cx);
            model
        });
        cx.observe_release(&model, move |bridge, _, _| {
            bridge.open_sessions.remove(&key);
            bridge.unread_windows.remove(&key);
        })
        .detach();
        self.open_sessions.insert(key, model.downgrade());
        self.unread_windows.insert(key);
        // The task may be waiting for changes: it reads the window now.
        let _ = self.wake.unbounded_send(());
        model
    }

    /// The model of `key`, shared with every other panel showing it; read now, and its details
    /// fetched from the source.
    pub fn open(&mut self, key: ItemKey, cx: &mut Context<Self>) -> Entity<ItemModel> {
        if let Some(model) = self.items.get(&key).and_then(WeakEntity::upgrade) {
            return model;
        }
        let model = cx.new(|_| ItemModel {
            key: key.clone(),
            view: None,
            error: None,
        });
        let released = key.clone();
        cx.observe_release(&model, move |bridge, _, _| {
            bridge.items.remove(&released);
        })
        .detach();
        self.items.insert(key.clone(), model.downgrade());

        let engine = Arc::clone(&self.engine);
        let weak = model.downgrade();
        // One-shot: it ends with its answers, and does nothing once the model is gone.
        #[allow(clippy::disallowed_methods, reason = "one-shot read; the model holds no task")]
        cx.spawn(async move |_, cx| {
            let view = engine.item(key.clone()).await;
            let _ = weak.update(cx, |model, cx| match view {
                Ok(view) => model.set(view, cx),
                Err(error) => model.set_error(Some(error.to_string().into()), cx),
            });
            // The fresh details arrive as a change, through the bridge.
            let refreshed = engine.refresh_details(key).await;
            let _ = weak.update(cx, |model, cx| {
                model.set_error(refreshed.err().map(|error| error.to_string().into()), cx);
            });
        })
        .detach();
        model
    }
}

/// What one round reads for an open session.
#[derive(Debug, Clone, Copy)]
enum SessionRead {
    /// Its first read: its last entries.
    Last,
    /// The entries from this one on, after a change.
    From(i64),
}

/// The entities a change of `entity` touches in the inbox's list.
fn touches_inbox(entity: Changed) -> bool {
    // Details are only shown by open items; sessions have their own list.
    !matches!(entity, Changed::Details | Changed::Session | Changed::Transcript)
}

/// An open session, as a round reads it: its key, whether its first read is due, whether it
/// was read, the first entry it holds.
type OpenSession = (SessionKey, bool, bool, Option<i64>);

/// What to read for each open session in this round: its first read, or the entries from the
/// first one a change touched (from the first it holds when that is later: it shows nothing
/// before; all it holds when changes were missed).
fn session_reads(open: &[OpenSession], touched: &[Change], everything: bool) -> Vec<(SessionKey, SessionRead)> {
    open.iter()
        .filter_map(|&(key, due, loaded, first)| {
            if due {
                return Some((key, SessionRead::Last));
            }
            if !loaded {
                return None;
            }
            if everything {
                return Some((key, first.map_or(SessionRead::Last, SessionRead::From)));
            }
            let name = key.0.to_string();
            let from = touched
                .iter()
                .filter(|change| change.entity == Changed::Transcript && change.key == name)
                .filter_map(|change| change.from_seq)
                .min()?;
            Some((key, SessionRead::From(first.map_or(from, |first| from.max(first)))))
        })
        .collect()
}

/// Applies the engine's changes, a batch at a time; reads the window of a session opened
/// (`woken`) in the same task, so that no change is applied before it, nor missed.
fn follow_changes(engine: Arc<Engine>, mut woken: mpsc::UnboundedReceiver<()>, cx: &mut Context<Bridge>) -> Task<()> {
    let mut changes = engine.changes();
    cx.spawn(async move |bridge, cx| {
        // The first round reads everything: the lists start empty.
        let mut everything = true;
        let mut first_round = true;
        loop {
            let mut touched: Vec<Change> = Vec::new();
            if !everything {
                let next = {
                    let recv = std::pin::pin!(changes.recv());
                    let wake = woken.next();
                    match futures::future::select(recv, wake).await {
                        Either::Left((received, _)) => Either::Left(received),
                        Either::Right((opened, _)) => Either::Right(opened),
                    }
                };
                match next {
                    Either::Left(Ok(commit)) => touched.extend(commit.changes),
                    // Some were missed: read everything again.
                    Either::Left(Err(RecvError::Lagged(_))) => everything = true,
                    Either::Left(Err(RecvError::Closed)) | Either::Right(None) => return,
                    // A session was opened: its window is read below.
                    Either::Right(Some(())) => {}
                }
            }
            // Everything that arrived meanwhile is the same batch.
            loop {
                match changes.try_recv() {
                    Ok(commit) => touched.extend(commit.changes),
                    Err(TryRecvError::Lagged(_)) => everything = true,
                    Err(_) => break,
                }
            }
            while woken.try_recv().is_ok() {}
            let Ok((query, open, open_sessions)) = bridge.read_with(cx, |bridge, cx| {
                let open_sessions: Vec<_> = bridge
                    .open_sessions
                    .iter()
                    .filter_map(|(key, model)| {
                        let model = model.upgrade()?;
                        let model = model.read(cx);
                        let due = bridge.unread_windows.contains(key);
                        Some((*key, due, model.loaded(), model.first_seq()))
                    })
                    .collect();
                (
                    bridge.inbox.read(cx).query,
                    bridge.items.keys().cloned().collect::<Vec<_>>(),
                    open_sessions,
                )
            }) else {
                return;
            };
            let inbox_touched = everything || touched.iter().any(|change| touches_inbox(change.entity));
            let rows = if inbox_touched {
                Some(engine.inbox(query).await)
            } else {
                None
            };
            let mut items = Vec::new();
            for key in open {
                let name = key.to_string();
                if everything || touched.iter().any(|change| change.key == name) {
                    items.push((key.clone(), engine.item(key).await));
                }
            }
            let sessions_touched = everything || touched.iter().any(|change| change.entity == Changed::Session);
            let summaries = if sessions_touched {
                Some(engine.sessions().await)
            } else {
                None
            };
            let agents = if first_round { Some(engine.agents().await) } else { None };
            let mut windows = Vec::new();
            for (key, read) in session_reads(&open_sessions, &touched, everything) {
                let window = match read {
                    SessionRead::Last => Window::Last(TRANSCRIPT_PAGE),
                    SessionRead::From(seq) => Window::From(seq),
                };
                windows.push((key, read, window, engine.session_window(key, window).await));
            }
            everything = false;
            first_round = false;
            let applied = bridge.update(cx, |bridge, cx| {
                if let Some(Ok(rows)) = rows {
                    let rows = rows.iter().map(Row::from_inbox).collect();
                    bridge.inbox.update(cx, |inbox, cx| inbox.set(rows, cx));
                }
                for (key, view) in items {
                    let Some(model) = bridge.items.get(&key).and_then(WeakEntity::upgrade) else {
                        continue;
                    };
                    model.update(cx, |model, cx| match view {
                        Ok(view) => model.set(view, cx),
                        Err(error) => model.set_error(Some(error.to_string().into()), cx),
                    });
                }
                bridge.apply_sessions(agents, summaries, windows, cx);
            });
            if applied.is_err() {
                return;
            }
        }
    })
}

impl Bridge {
    /// Applies what a round read of the sessions: the agents, the list, the open sessions'
    /// windows.
    fn apply_sessions(
        &mut self,
        agents: Option<gargouille_engine::Result<Vec<gargouille_model::agent::ConfiguredAgent>>>,
        summaries: Option<gargouille_engine::Result<Vec<gargouille_model::agent::SessionSummary>>>,
        windows: Vec<(
            SessionKey,
            SessionRead,
            Window,
            gargouille_engine::Result<Option<gargouille_model::agent::Transcript>>,
        )>,
        cx: &mut Context<Self>,
    ) {
        let states = &self.states;
        if let Some(Ok(agents)) = agents {
            self.sessions.update(cx, |list, cx| list.set_agents(agents, states, cx));
        }
        if let Some(summaries) = summaries {
            match summaries {
                Ok(summaries) => {
                    for (key, model) in &self.open_sessions {
                        let Some(model) = model.upgrade() else { continue };
                        let summary = summaries.iter().find(|summary| summary.key == *key);
                        model.update(cx, |model, cx| model.set_summary(summary, cx));
                    }
                    self.sessions.update(cx, |list, cx| list.set(summaries, states, cx));
                }
                Err(error) => tracing::warn!("cannot read the sessions: {error}"),
            }
        }
        for (key, read, window, transcript) in windows {
            let Some(model) = self.open_sessions.get(&key).and_then(WeakEntity::upgrade) else {
                continue;
            };
            let loaded = model.update(cx, |model, cx| {
                model.read(window);
                match read {
                    SessionRead::Last => model.apply_last(transcript, cx),
                    SessionRead::From(seq) => model.apply_from(seq, transcript, cx),
                }
                model.loaded()
            });
            // A first read that failed is tried again next round.
            if loaded {
                self.unread_windows.remove(&key);
            }
        }
    }

    /// What `session`'s agent says it is doing now.
    fn set_state(&mut self, session: SessionKey, state: SessionState, cx: &mut Context<Self>) {
        self.states.insert(session, state.clone());
        if let Some(model) = self.open_sessions.get(&session).and_then(WeakEntity::upgrade) {
            model.update(cx, |model, cx| model.set_state(Some(state), cx));
        }
    }
}

/// Follows what the agents say they are doing: the sessions' rows and open sessions show it.
/// When some of what they said was missed, what the sessions said to run or wait is read again.
fn follow_agent_events(engine: &Engine, cx: &mut Context<Bridge>) -> Task<()> {
    let mut events = engine.agent_events();
    cx.spawn(async move |bridge, cx| {
        loop {
            let mut states = Vec::new();
            let mut take = |event: gargouille_model::agent::SessionEvent| {
                if let (Some(session), Update::State(state)) = (event.session, &*event.update) {
                    states.push((session, state.clone()));
                }
            };
            let mut missed = false;
            match events.recv().await {
                Ok(event) => take(event),
                Err(RecvError::Lagged(_)) => missed = true,
                Err(RecvError::Closed) => return,
            }
            // What arrived meanwhile is applied together.
            loop {
                match events.try_recv() {
                    Ok(event) => take(event),
                    Err(TryRecvError::Lagged(_)) => missed = true,
                    Err(_) => break,
                }
            }
            if states.is_empty() && !missed {
                continue;
            }
            let applied = bridge.update(cx, |bridge, cx| {
                let told: HashSet<SessionKey> = states.iter().map(|(session, _)| *session).collect();
                for (session, state) in states {
                    bridge.set_state(session, state, cx);
                }
                let states = &bridge.states;
                bridge.sessions.update(cx, |list, cx| list.states_changed(states, cx));
                // A turn's end may be among what was missed: the sessions still said to run or
                // wait, and told nothing since, are read again.
                let stale: Vec<(SessionKey, SessionState)> = if missed {
                    bridge
                        .states
                        .iter()
                        .filter(|(session, state)| {
                            !told.contains(session)
                                && matches!(state, SessionState::Running | SessionState::RequiresAction)
                        })
                        .map(|(session, state)| (*session, state.clone()))
                        .collect()
                } else {
                    Vec::new()
                };
                (stale, Arc::clone(&bridge.engine))
            });
            let Ok((stale, engine)) = applied else { return };
            for (session, was) in stale {
                let Ok(read) = bridge.update(cx, |_, cx| resync_state(&engine, session, was, cx)) else {
                    return;
                };
                read.await;
            }
        }
    })
}

/// Reads again what session `session`, said to be `was`, is doing, after its events were missed:
/// its transcript says whether it waits for the user; otherwise what it does is not known (a turn
/// that still runs says so with its next event). Nothing changes when the session told something
/// meanwhile.
fn resync_state(engine: &Engine, session: SessionKey, was: SessionState, cx: &mut Context<Bridge>) -> Task<()> {
    let read = engine.session_window(session, Window::Last(TRANSCRIPT_PAGE));
    cx.spawn(async move |bridge, cx| {
        let Ok(Some(transcript)) = read.await else { return };
        let waits = transcript.entries.iter().any(|entry| {
            matches!(
                entry.entry,
                gargouille_model::agent::Entry::Permission {
                    answer: None,
                    closed: None,
                    ..
                } | gargouille_model::agent::Entry::Question {
                    answer: None,
                    closed: None,
                    ..
                }
            )
        });
        let state = if waits {
            SessionState::RequiresAction
        } else {
            SessionState::Unknown
        };
        let _ = bridge.update(cx, |bridge, cx| {
            if bridge.states.get(&session) == Some(&was) {
                bridge.set_state(session, state, cx);
                let states = &bridge.states;
                bridge.sessions.update(cx, |list, cx| list.states_changed(states, cx));
            }
        });
    })
}

/// Emits each new item that needs the user, for the window to tell them.
fn follow_interrupts(engine: &Engine, cx: &mut Context<Bridge>) -> Task<()> {
    let mut notifications = engine.notifications();
    cx.spawn(async move |bridge, cx| {
        loop {
            let notification = match notifications.recv().await {
                Ok(notification) => notification,
                // Missed ones are still in the inbox; telling them late is worse than not.
                Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            };
            let interrupt = Interrupt {
                key: notification.key,
                title: notification.title.into(),
            };
            if bridge.update(cx, |_, cx| cx.emit(interrupt)).is_err() {
                return;
            }
        }
    })
}

/// Mirrors the engine's status.
fn follow_status(engine: &Engine, cx: &mut Context<Bridge>) -> Task<()> {
    let mut status = engine.status();
    cx.spawn(async move |bridge, cx| {
        loop {
            let current = status.borrow_and_update().clone();
            let applied = bridge.update(cx, |bridge, cx| {
                bridge.status.update(cx, |sync, cx| {
                    sync.status = current;
                    cx.notify();
                });
            });
            if applied.is_err() || status.changed().await.is_err() {
                return;
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transcript(key: i64, from_seq: Option<i64>) -> Change {
        Change {
            entity: Changed::Transcript,
            key: key.to_string(),
            from_seq,
        }
    }

    #[test]
    fn an_open_session_reads_only_from_the_first_entry_changed() {
        let (one, two, three) = (SessionKey(1), SessionKey(2), SessionKey(3));
        let open = [
            (one, false, true, Some(40)),
            (two, true, false, None),
            (three, false, false, None),
        ];
        let touched = [
            transcript(1, Some(52)),
            transcript(1, Some(47)),
            transcript(1, None),
            transcript(3, Some(1)),
        ];
        let mut reads = session_reads(&open, &touched, false);
        reads.sort_by_key(|(key, _)| *key);
        assert!(
            matches!(reads[0], (key, SessionRead::From(47)) if key == one),
            "{reads:?}"
        );
        assert!(
            matches!(reads[1], (key, SessionRead::Last) if key == two),
            "its first read"
        );
        assert_eq!(reads.len(), 2, "not read yet, and not due: nothing");
        // Before what it holds: from what it holds; missed changes: all it holds.
        let reads = session_reads(&open[..1], &[transcript(1, Some(3))], false);
        assert!(matches!(reads[0].1, SessionRead::From(40)));
        let reads = session_reads(&open[..1], &[], true);
        assert!(matches!(reads[0].1, SessionRead::From(40)));
        assert!(session_reads(&open[..1], &[], false).is_empty());
    }
}
