//! The inbox: buckets of items on the left, the selected item on the right.

use std::ops::Range;

use gargouille_model::{Care, ItemKey};
use gargouille_ui::tokens::Width;
use gargouille_ui::{Empty, ItemIcon, ListRow, StateBadge};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{ActiveTheme as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, ElementId, Entity, Role, SharedString, Subscription, TestSupportExt as _,
    UniformListScrollHandle, Window, div, uniform_list,
};

use crate::item::ItemPanel;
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

/// The inbox view.
pub struct InboxView {
    bridge: Entity<Bridge>,
    inbox: Entity<LiveQuery>,
    bucket: Bucket,
    /// The rows of the current bucket, as indices into the inbox's rows; computed when the inbox
    /// changes, never in `render`.
    visible: Vec<usize>,
    counts: [usize; 3],
    selected: Option<ItemKey>,
    panel: Option<Entity<ItemPanel>>,
    scroll: UniformListScrollHandle,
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

impl InboxView {
    /// The inbox of `bridge`.
    pub fn new(bridge: Entity<Bridge>, cx: &mut Context<Self>) -> Self {
        let inbox = bridge.read(cx).inbox().clone();
        let observe = cx.observe(&inbox, |view, _, cx| {
            view.refilter(cx);
            cx.notify();
        });
        let mut view = Self {
            bridge,
            inbox,
            bucket: Bucket::NeedsMe,
            visible: Vec::new(),
            counts: [0; 3],
            selected: None,
            panel: None,
            scroll: UniformListScrollHandle::new(),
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

    /// Opens `key` in the item panel.
    pub fn select(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        if self.selected.as_ref() == Some(&key) {
            return;
        }
        let model = self.bridge.update(cx, |bridge, cx| bridge.open(key.clone(), cx));
        let bridge = self.bridge.clone();
        self.panel = Some(cx.new(|cx| ItemPanel::new(bridge, model, cx)));
        self.selected = Some(key);
        cx.notify();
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

    fn render_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows = self.inbox.read(cx).rows();
        range
            .filter_map(|ix| self.visible.get(ix).and_then(|&row| rows.get(row)))
            .map(|row| {
                let key = row.key.clone();
                let id: SharedString = format!("row-{}", row.key).into();
                ListRow::new(ElementId::Name(id.clone()))
                    .leading(ItemIcon::new(row.item_type, row.state))
                    .title(row.title.clone())
                    .meta(row.meta.clone())
                    .selected(self.selected.as_ref() == Some(&row.key))
                    .muted(row.done)
                    .trailing(StateBadge::new(
                        ElementId::Name(format!("{id}-state").into()),
                        row.state,
                        text(&format!("state.{}", row.state.as_str())),
                    ))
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
            return uniform_list(
                "inbox-list",
                self.visible.len(),
                cx.processor(|view, range, _window, cx| view.render_rows(range, cx)),
            )
            .flex_1()
            .track_scroll(&self.scroll)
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
        let theme = cx.theme();
        let (border, background) = (theme.border, theme.background);
        let panel = match &self.panel {
            Some(panel) => panel.clone().into_any_element(),
            None => Empty::new("item-none", IconName::Inbox, text("item.none")).into_any_element(),
        };
        div()
            .id("inbox")
            .test_support()
            .role(Role::Main)
            .size_full()
            .flex()
            .bg(background)
            .child(
                div()
                    .id("inbox-column")
                    .w(Width::ListPane)
                    .h_full()
                    .flex()
                    .flex_col()
                    .border_r_1()
                    .border_color(border)
                    .child(self.render_buckets(cx))
                    .child(self.render_list(cx)),
            )
            .child(div().flex_1().h_full().min_w_0().child(panel))
    }
}
