//! The inbox's list, in the Inbox place: buckets of items; choosing one opens it in a tab
//! ([`OpenItem`]).

use std::ops::Range;

use gargouille_model::{Care, ItemKey, SourceIdentity};
use gargouille_ui::{Empty, ItemRow, ListBox};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, ElementId, Entity, EventEmitter, FocusHandle, ScrollStrategy, SharedString, Subscription,
    UniformListScrollHandle, Window, div, uniform_list,
};

use crate::state::{Bridge, LiveQuery, Row};
use crate::text;

/// A part of the inbox.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bucket {
    /// What needs the user.
    NeedsMe,
    /// What can wait.
    Later,
    /// Everything not done.
    All,
}

impl Bucket {
    const ALL: [Self; 3] = [Self::NeedsMe, Self::Later, Self::All];

    fn holds(self, row: &Row) -> bool {
        match self {
            Self::NeedsMe => row.care == Care::NeedsMe,
            Self::Later => row.care == Care::Later,
            Self::All => true,
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::NeedsMe => "needs-me",
            Self::Later => "later",
            Self::All => "all",
        }
    }
}

/// An item chosen in the list, to open in its tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenItem(pub ItemKey);

/// The inbox's list.
pub struct InboxView {
    inbox: Entity<LiveQuery>,
    /// The sources' marks, by kind, for the rows.
    sources: Vec<SourceIdentity>,
    bucket: Bucket,
    /// The rows of the current bucket, as indices into the inbox's rows; computed when the inbox
    /// changes, never in `render`.
    visible: Vec<usize>,
    counts: [usize; 3],
    selected: Option<ItemKey>,
    scroll: UniformListScrollHandle,
    /// The list's: a tab stop whose arrows move the selection.
    list_focus: FocusHandle,
    _inbox: Subscription,
}

impl std::fmt::Debug for InboxView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InboxView")
            .field("bucket", &self.bucket)
            .field("visible", &self.visible.len())
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<OpenItem> for InboxView {}

impl InboxView {
    /// The inbox of `bridge`; its rows show the mark of their source among `sources`.
    pub fn new(bridge: &Entity<Bridge>, sources: Vec<SourceIdentity>, cx: &mut Context<Self>) -> Self {
        let inbox = bridge.read(cx).inbox().clone();
        let observe = cx.observe(&inbox, |view, _, cx| {
            view.refilter(cx);
            cx.notify();
        });
        let mut view = Self {
            inbox,
            sources,
            bucket: Bucket::NeedsMe,
            visible: Vec::new(),
            counts: [0; 3],
            selected: None,
            scroll: UniformListScrollHandle::new(),
            list_focus: cx.focus_handle(),
            _inbox: observe,
        };
        view.refilter(cx);
        view
    }

    /// The list it shows.
    #[must_use]
    pub fn live_query(&self) -> &Entity<LiveQuery> {
        &self.inbox
    }

    /// The bucket shown.
    #[must_use]
    pub fn bucket(&self) -> Bucket {
        self.bucket
    }

    /// Shows `bucket`.
    pub fn show(&mut self, bucket: Bucket, cx: &mut Context<Self>) {
        if self.bucket != bucket {
            self.bucket = bucket;
            self.refilter(cx);
            cx.notify();
        }
    }

    /// Chooses `key`: it is selected, and opened in its tab ([`OpenItem`]).
    pub fn select(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        self.set_selected(Some(key.clone()), cx);
        cx.emit(OpenItem(key));
    }

    /// Selects `key` without opening it: the list follows the active tab.
    pub fn set_selected(&mut self, key: Option<ItemKey>, cx: &mut Context<Self>) {
        if self.selected != key {
            self.selected = key;
            cx.notify();
        }
    }

    /// How many items the bucket shown holds.
    #[must_use]
    pub fn count(&self) -> usize {
        self.visible.len()
    }

    /// How many items need the user.
    #[must_use]
    pub fn needs_me(&self) -> usize {
        self.counts[0]
    }

    /// Opens the row at `at` of the bucket, and scrolls the list to it.
    fn select_at(&mut self, at: usize, cx: &mut Context<Self>) {
        let key = self
            .visible
            .get(at)
            .and_then(|&row| self.inbox.read(cx).rows().get(row))
            .map(|row| row.key.clone());
        if let Some(key) = key {
            self.scroll.scroll_to_item(at, ScrollStrategy::Nearest);
            self.select(key, cx);
        }
    }

    /// Where the selected item is in the bucket, if it is in it.
    fn selected_at(&self, cx: &Context<Self>) -> Option<usize> {
        let selected = self.selected.as_ref()?;
        let rows = self.inbox.read(cx).rows();
        self.visible
            .iter()
            .position(|&row| rows.get(row).is_some_and(|row| &row.key == selected))
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let rows = self.inbox.read(cx).rows();
        let bucket = self.bucket;
        self.visible = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| bucket.holds(row))
            .map(|(ix, _)| ix)
            .collect();
        self.counts = Bucket::ALL.map(|bucket| rows.iter().filter(|row| bucket.holds(row)).count());
    }

    fn render_rows(&mut self, range: Range<usize>, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let keyboard = ListBox::shows_focus(&self.list_focus, window);
        let rows = self.inbox.read(cx).rows();
        range
            .filter_map(|ix| self.visible.get(ix).and_then(|&row| rows.get(row)))
            .map(|row| {
                let key = row.key.clone();
                let id: SharedString = format!("row-{}", row.key).into();
                let selected = self.selected.as_ref() == Some(&row.key);
                let source = self.sources.iter().find(|source| source.id == row.key.kind()).copied();
                ItemRow::new(ElementId::Name(id), row.item_type, row.state, row.title.clone())
                    .when_some(source, ItemRow::source)
                    .meta(row.meta.clone())
                    .selected(selected)
                    .highlighted(selected && keyboard)
                    .muted(row.done)
                    .on_click(cx.listener(move |view, _, _, cx| view.select(key.clone(), cx)))
                    .into_any_element()
            })
            .collect()
    }

    fn render_buckets(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .gap_1()
            .p_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .children(Bucket::ALL.iter().zip(self.counts).map(|(&bucket, count)| {
                let label = format!("{} {count}", text(&format!("inbox.bucket.{}", bucket.id())));
                let button = Button::new(ElementId::Name(format!("bucket-{}", bucket.id()).into()))
                    .label(label)
                    .small()
                    .on_click(cx.listener(move |view, _, _, cx| view.show(bucket, cx)));
                if bucket == self.bucket {
                    button.primary()
                } else {
                    button.ghost()
                }
            }))
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        if !self.visible.is_empty() {
            let list = uniform_list(
                "inbox-list",
                self.visible.len(),
                cx.processor(|view, range, window, cx| view.render_rows(range, window, cx)),
            )
            .flex_1()
            .track_scroll(&self.scroll);
            return ListBox::new("inbox-rows", text("inbox.list"))
                .focus(&self.list_focus)
                .count(self.visible.len())
                .selected(self.selected_at(cx))
                .on_select(cx.listener(|view, at, _, cx| view.select_at(*at, cx)))
                .flex_1()
                .flex()
                .flex_col()
                .child(list)
                .into_any_element();
        }
        let loaded = self.inbox.read(cx).loaded();
        let (title, description) = if loaded {
            (text("inbox.empty.title"), text("inbox.empty.description"))
        } else {
            (text("inbox.loading"), SharedString::default())
        };
        Empty::new("inbox-empty", IconName::Inbox, title)
            .description(description)
            .into_any_element()
    }
}

impl Render for InboxView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("inbox")
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_buckets(cx))
            .child(self.render_list(cx))
    }
}
