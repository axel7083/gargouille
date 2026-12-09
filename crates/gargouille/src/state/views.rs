//! The views, kept current by the bridge: the list the Views place shows, with counts
//! ([`ViewList`]), and each open view's items ([`ViewModel`]), read again in the change batch
//! that touches the inbox, as the inbox's own rows are.

use gargouille_engine::{BoardCard, Engine, InboxRow, ViewId, ViewInfo, ViewRow};
use gargouille_model::{ItemState, Timestamp};
use gpui_kit::{Context, SharedString};

use super::Row;
use crate::text;

/// The views, as the Views place lists them.
#[derive(Debug, Default)]
pub struct ViewList {
    views: Vec<ViewInfo>,
    loaded: bool,
}

impl ViewList {
    /// The views, in order: the built-in ones, then each board feed's.
    #[must_use]
    pub fn views(&self) -> &[ViewInfo] {
        &self.views
    }

    /// View `id`, when it is one.
    #[must_use]
    pub fn get(&self, id: &ViewId) -> Option<&ViewInfo> {
        self.views.iter().find(|view| &view.id == id)
    }

    /// Whether it was read once.
    #[must_use]
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    pub(super) fn set(&mut self, views: Vec<ViewInfo>, cx: &mut Context<Self>) {
        self.loaded = true;
        if self.views != views {
            self.views = views;
            cx.notify();
        }
    }
}

/// An item of a view, ready to draw: strings converted once, here, not in `render`.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewItem {
    /// The item as a list row shows it.
    pub row: Row,
    /// How its source writes it (`acme/widget#12`).
    pub reference: SharedString,
    /// Why it is here, as the texts name it: what its reviews say, or why its feeds brought it
    /// (the strongest reason).
    pub why: Option<&'static str>,
    /// Its labels, with their colours as the source writes them.
    pub labels: Vec<(SharedString, Option<String>)>,
    /// When it last changed: short, and in full.
    pub time: (SharedString, SharedString),
    /// Its card, in a board's view.
    pub card: Option<BoardCard>,
    /// What the engine knows of it, which the filter field's search matches.
    pub facts: InboxRow,
}

impl ViewItem {
    pub(super) fn new(engine: &Engine, row: &ViewRow, now: Timestamp) -> Self {
        let item = &row.row.item;
        let reference = engine.reference(&item.key);
        // Where it is, why the view has it, as a sentence; a draft says so.
        let mut meta = match row.row.why_name() {
            Some(why) => format!("{reference} · {}", text(&format!("views.reason.{why}"))),
            None => reference.clone(),
        };
        if item.state == ItemState::Draft {
            meta = format!("{meta} · {}", text("views.draft"));
        }
        Self {
            row: Row {
                meta: meta.into(),
                ..Row::from_inbox(engine, &row.row)
            },
            reference: reference.into(),
            why: row.row.why_name(),
            labels: item
                .labels
                .iter()
                .map(|label| (label.name.clone().into(), label.color.clone()))
                .collect(),
            time: (
                crate::item::short_time(item.updated_at, now),
                crate::item::full_time(item.updated_at),
            ),
            card: row.card.clone(),
            facts: row.row.clone(),
        }
    }
}

/// One open view: what it keeps, in its order. Shared by every tab showing it.
#[derive(Debug)]
pub struct ViewModel {
    id: ViewId,
    items: Vec<ViewItem>,
    loaded: bool,
    error: Option<SharedString>,
}

impl ViewModel {
    pub(super) fn new(id: ViewId) -> Self {
        Self {
            id,
            items: Vec::new(),
            loaded: false,
            error: None,
        }
    }

    /// Which view.
    #[must_use]
    pub fn id(&self) -> &ViewId {
        &self.id
    }

    /// What it keeps, in its order.
    #[must_use]
    pub fn items(&self) -> &[ViewItem] {
        &self.items
    }

    /// Whether it was read once (before that, it is loading, not empty).
    #[must_use]
    pub fn loaded(&self) -> bool {
        self.loaded
    }

    /// Why it could not be read.
    #[must_use]
    pub fn error(&self) -> Option<&SharedString> {
        self.error.as_ref()
    }

    /// Replaces what it keeps (the bridge, and tests).
    pub fn set(&mut self, items: Vec<ViewItem>, cx: &mut Context<Self>) {
        let first = !self.loaded;
        self.loaded = true;
        if first || self.items != items || self.error.is_some() {
            self.items = items;
            self.error = None;
            cx.notify();
        }
    }

    pub(super) fn set_error(&mut self, error: SharedString, cx: &mut Context<Self>) {
        self.loaded = true;
        self.error = Some(error);
        cx.notify();
    }
}
