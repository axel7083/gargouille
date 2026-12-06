//! The bridge between the engine and the views: what the views read, kept current.
//!
//! The engine runs on its own threads and publishes what each write changed. One task here
//! drains those changes, asks the engine for the touched rows and items (off the main thread),
//! then applies them all in **one** update: every list and every open item a change touches is
//! notified in the same frame, so "done" in the item panel and the inbox row disappear together.
//!
//! Views never write data: they call the engine, and see the result through the bridge.

use std::collections::HashMap;
use std::sync::Arc;

use gargouille_engine::{Change, Changed, Engine, InboxQuery, InboxRow, ItemView, RecvError, Status, TryRecvError};
use gargouille_model::{Care, ItemKey, ItemRef, ItemState, ItemType};
use gpui_kit::{App, AppContext as _, Context, Entity, SharedString, Task, WeakEntity};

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

/// Keeps the lists and the open items current. One per window's engine.
pub struct Bridge {
    engine: Arc<Engine>,
    inbox: Entity<LiveQuery>,
    status: Entity<SyncStatus>,
    /// Open items; an entry leaves when its last panel releases the model.
    items: HashMap<ItemKey, WeakEntity<ItemModel>>,
    _changes: Task<()>,
    _status: Task<()>,
    _interrupts: Task<()>,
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
            let changes = follow_changes(Arc::clone(&engine), cx);
            let status_task = follow_status(&engine, cx);
            let interrupts = follow_interrupts(&engine, cx);
            // Listening to changes and notifications now: what the feeds bring reaches us.
            engine.sync_in_background();
            Self {
                engine,
                inbox,
                status,
                items: HashMap::new(),
                _changes: changes,
                _status: status_task,
                _interrupts: interrupts,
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

/// Applies the engine's changes, a batch at a time.
fn follow_changes(engine: Arc<Engine>, cx: &mut Context<Bridge>) -> Task<()> {
    let mut changes = engine.changes();
    cx.spawn(async move |bridge, cx| {
        // The first round reads everything: the lists start empty.
        let mut everything = true;
        loop {
            let mut touched: Vec<Change> = Vec::new();
            if !everything {
                match changes.recv().await {
                    Ok(commit) => touched.extend(commit.changes),
                    // Some were missed: read everything again.
                    Err(RecvError::Lagged(_)) => everything = true,
                    Err(RecvError::Closed) => return,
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
            let Ok((query, open)) = bridge.read_with(cx, |bridge, cx| {
                (
                    bridge.inbox.read(cx).query,
                    bridge.items.keys().cloned().collect::<Vec<_>>(),
                )
            }) else {
                return;
            };
            // Details are only shown by open items.
            let lists_touched = everything || touched.iter().any(|change| change.entity != Changed::Details);
            let rows = if lists_touched {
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
            everything = false;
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
            });
            if applied.is_err() {
                return;
            }
        }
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
