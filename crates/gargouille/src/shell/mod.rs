//! The window's frame (frame H): a rail of places, the place's list, the open tabs over what is
//! open, the active tab's details on the right, the status bar under them. Assembled from
//! `gargouille-ui`'s navigation ([`AppFrame`]); switching places changes only the list.
//!
//! The list has one width for every place ([`SidePanelWidth`], stored in `ui.toml` by the
//! workspace), and the tabs are the same whatever the place: anything opened is a tab.

mod tabs;

use std::sync::Arc;

use gargouille_model::{ItemKey, ItemRef, ItemState, ItemType, SourceIdentity};
use gargouille_ui::{
    AppFrame, Button, ButtonVariant, DocumentHead, Empty, IconName, Island, ItemIcon, ItemMark, LinkedItems,
    PanelHeader, Rail, RailItem, SidePanel, SourceMark, Tab, TabBar, TabVariant,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, Context, Entity, Role, SharedString, Subscription, TestSupportExt as _, Window, div};

use self::tabs::Tabs;
use crate::inbox::{InboxView, OpenItem};
use crate::item::ItemPanel;
use crate::state::{Bridge, ItemModel, reference};
use crate::status::StatusBarView;
use crate::{OpenSettings, Setup, text};

#[cfg(doc)]
use gargouille_ui::SidePanelWidth;

/// A place of the rail: what the list beside it shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The items that need the user, or can wait.
    Inbox,
    /// Sessions with coding agents.
    Agents,
    /// Saved views of items.
    Views,
}

impl Place {
    /// Every place, in the rail's order.
    pub const ALL: [Self; 3] = [Self::Inbox, Self::Agents, Self::Views];

    fn id(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Agents => "agents",
            Self::Views => "views",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Inbox => IconName::Inbox,
            Self::Agents => IconName::Bot,
            Self::Views => IconName::LayoutDashboard,
        }
    }

    fn name(self) -> SharedString {
        text(&format!("place.{}", self.id()))
    }
}

/// An open item: its panel (today's item view), and what its tab shows until the item is read.
struct ItemTab {
    key: ItemKey,
    model: Entity<ItemModel>,
    panel: Entity<ItemPanel>,
    /// What the inbox said it was, when it was opened.
    known: Option<(ItemType, ItemState)>,
    _model: Subscription,
}

/// Something open in a tab. Sessions and views join items later (#177).
enum OpenTab {
    Item(ItemTab),
}

impl OpenTab {
    /// The item it shows.
    fn item(&self) -> &ItemKey {
        match self {
            Self::Item(tab) => &tab.key,
        }
    }
}

/// The frame of a running engine: the places, their lists, the tabs.
pub struct Shell {
    setup: Arc<Setup>,
    bridge: Entity<Bridge>,
    place: Place,
    inbox: Entity<InboxView>,
    status: Entity<StatusBarView>,
    tabs: Tabs<OpenTab>,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("place", &self.place)
            .field("tabs", &self.tabs.iter().map(OpenTab::item).collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Shell {
    /// The frame on `bridge`'s engine, on the inbox, nothing open.
    pub fn new(setup: Arc<Setup>, bridge: Entity<Bridge>, cx: &mut Context<Self>) -> Self {
        let sources = setup.kinds.iter().map(|kind| kind.identity()).collect();
        let inbox = cx.new(|cx| InboxView::new(&bridge, sources, cx));
        let status = cx.new(|cx| StatusBarView::new(bridge.clone(), cx));
        let subscriptions = vec![
            cx.subscribe(&inbox, |shell, _, OpenItem(key), cx| shell.open_item(key.clone(), cx)),
            // Its count and whether something needs the user show in the frame.
            cx.observe(&inbox, |_, _, cx| cx.notify()),
            // The frame draws the status bar it says.
            cx.observe(&status, |_, _, cx| cx.notify()),
        ];
        Self {
            setup,
            bridge,
            place: Place::Inbox,
            inbox,
            status,
            tabs: Tabs::default(),
            _subscriptions: subscriptions,
        }
    }

    /// The inbox's list.
    #[must_use]
    pub fn inbox(&self) -> &Entity<InboxView> {
        &self.inbox
    }

    /// The place shown.
    #[must_use]
    pub fn place(&self) -> Place {
        self.place
    }

    /// Shows `place`: its list; the tabs stay.
    pub fn show(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.place != place {
            self.place = place;
            cx.notify();
        }
    }

    /// Opens `key` in a tab, or brings its tab forward when it is open.
    pub fn open_item(&mut self, key: ItemKey, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.find(|tab| tab.item() == &key) {
            self.activate(index, cx);
            return;
        }
        let model = self.bridge.update(cx, |bridge, cx| bridge.open(key.clone(), cx));
        let bridge = self.bridge.clone();
        let panel = {
            let model = model.clone();
            cx.new(|cx| ItemPanel::new(bridge, model, cx))
        };
        let known = {
            let inbox = self.inbox.read(cx).live_query().read(cx);
            inbox
                .rows()
                .iter()
                .find(|row| row.key == key)
                .map(|row| (row.item_type, row.state))
        };
        // Its tab shows the item as it is now.
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        self.tabs.push(OpenTab::Item(ItemTab {
            key,
            model,
            panel,
            known,
            _model: observe,
        }));
        self.follow_active(cx);
    }

    /// Makes the tab at `index` the active one.
    pub fn activate(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tabs.activate(index) {
            self.follow_active(cx);
        }
    }

    /// Closes the tab at `index`.
    pub fn close(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.tabs.close(index).is_some() {
            self.follow_active(cx);
        }
    }

    /// Closes the active tab.
    pub fn close_active(&mut self, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.active_index() {
            self.close(index, cx);
        }
    }

    /// Activates the next tab (`forward`) or the previous one, round from the ends.
    pub fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        self.tabs.step(forward);
        self.follow_active(cx);
    }

    /// The list selects what the active tab shows.
    fn follow_active(&mut self, cx: &mut Context<Self>) {
        let key = self.tabs.active().map(OpenTab::item).cloned();
        self.inbox.update(cx, |inbox, cx| inbox.set_selected(key, cx));
        cx.notify();
    }

    fn source(&self, key: &ItemKey) -> Option<SourceIdentity> {
        self.setup.kind(key.kind()).map(|kind| kind.identity())
    }

    /// What an item tab shows: its kind and state (as read, or as the inbox said), its source.
    fn mark(&self, tab: &ItemTab, cx: &App) -> (ItemType, ItemState, Option<SourceIdentity>) {
        let (item_type, state) = tab
            .model
            .read(cx)
            .view()
            .map(|view| (view.row.item.item_type, view.row.item.state))
            .or(tab.known)
            .unwrap_or_else(|| (kind_of(&tab.key), ItemState::Unknown));
        (item_type, state, self.source(&tab.key))
    }

    fn render_rail(&self, cx: &mut Context<Self>) -> Rail {
        let needs_me = self.inbox.read(cx).needs_me() > 0;
        Place::ALL
            .into_iter()
            .fold(rail(), |rail, place| {
                rail.item(
                    RailItem::new(format!("place-{}", place.id()), place.icon(), place.name())
                        .active(place == self.place)
                        .dot(place == Place::Inbox && needs_me)
                        .on_click(cx.listener(move |shell, _: &ClickEvent, _, cx| shell.show(place, cx))),
                )
            })
            .bottom(settings_entry())
    }

    fn render_list(&self, cx: &mut Context<Self>) -> SidePanel {
        let place = self.place;
        let header = PanelHeader::new(format!("{}-header", place.id()), place.name());
        let panel = SidePanel::new(format!("{}-panel", place.id()), place.name());
        match place {
            Place::Inbox => panel
                .header(header.count(self.inbox.read(cx).count()))
                .child(self.inbox.clone()),
            Place::Agents => panel.header(header).child(
                Empty::new("agents-empty", IconName::Bot, text("agents.empty.title"))
                    .description(text("agents.empty.description")),
            ),
            Place::Views => panel.header(header).child(
                Empty::new("views-empty", IconName::LayoutDashboard, text("views.empty.title"))
                    .description(text("views.empty.description")),
            ),
        }
    }

    fn render_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = TabBar::new("tabs")
            .variant(TabVariant::Editor)
            .label(text("tabs.label"))
            .selected(self.tabs.active_index().unwrap_or_default())
            .on_select(cx.listener(|shell, index: &usize, _, cx| shell.activate(*index, cx)));
        for (index, tab) in self.tabs.iter().enumerate() {
            let OpenTab::Item(tab) = tab;
            let name = reference(&tab.key);
            let (item_type, state, source) = self.mark(tab, cx);
            let close = rust_i18n::t!("tabs.close", tab = name).into_owned();
            bar = bar.tab(
                Tab::new(name)
                    .leading(move |_, _| match source {
                        Some(source) => ItemMark::new(item_type, state, source).into_any_element(),
                        None => ItemIcon::new(item_type, state).into_any_element(),
                    })
                    .on_close(
                        close,
                        cx.listener(move |shell, _: &ClickEvent, _, cx| shell.close(index, cx)),
                    ),
            );
        }
        let mut head = DocumentHead::new("head", bar);
        let content = match self.tabs.active() {
            Some(OpenTab::Item(tab)) => {
                let key = &tab.key;
                if let Some(source) = self.source(key) {
                    // Tickets live on a host, not in a container.
                    let place = if key.path().is_empty() { key.host() } else { key.path() };
                    head = head.part(SourceMark::new("head-source", source), place.to_owned());
                }
                tab.panel.clone().into_any_element()
            }
            None => Empty::new("center-none", IconName::Inbox, text("center.none.title"))
                .description(text("center.none.description"))
                .into_any_element(),
        };
        div()
            .id("center")
            .test_support()
            .role(Role::Main)
            .aria_label(text("center.label"))
            .size_full()
            .child(
                Island::new("document", text("center.label"))
                    .size_full()
                    .child(head)
                    .child(div().flex_1().min_h_0().child(content)),
            )
    }

    fn render_details(&self) -> impl IntoElement {
        let title = text("details.title");
        let panel = SidePanel::new("details", title.clone()).header(PanelHeader::new("details-header", title.clone()));
        let panel = match self.tabs.active() {
            // The linked items come first; the item's own details move here in #176.
            Some(OpenTab::Item(_)) => panel.child(
                div()
                    .p(gargouille_ui::tokens::Space::Xs)
                    .child(LinkedItems::new("linked", text("details.linked")).empty(text("details.linked.none"))),
            ),
            None => panel.child(Empty::new("details-none", IconName::PanelRight, text("details.none"))),
        };
        div()
            .id("details-region")
            .test_support()
            .role(Role::Complementary)
            .aria_label(title)
            .size_full()
            .child(panel)
    }
}

impl Render for Shell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        AppFrame::new("window")
            .label(text("app.name"))
            .rail(self.render_rail(cx))
            .left(self.render_list(cx))
            .center(self.render_center(cx))
            .right(self.render_details())
            .status(self.status.read(cx).bar("status", text("status.label"), cx))
    }
}

/// The kind an item's key says, before the item is read.
fn kind_of(key: &ItemKey) -> ItemType {
    match key.item() {
        ItemRef::Issue(_) => ItemType::Issue,
        ItemRef::Change(_) => ItemType::PullRequest,
        ItemRef::Ticket(_) => ItemType::Ticket,
    }
}

/// The rail, without its places.
fn rail() -> Rail {
    Rail::new("rail", text("rail.label"))
}

/// The settings, at the bottom of the rail.
fn settings_entry() -> RailItem {
    RailItem::new("place-settings", IconName::Settings, text("place.settings"))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx))
}

/// The frame when the engine could not start: why, and the settings, which may fix it.
pub(crate) fn failed(error: SharedString) -> AppFrame {
    let center = Island::new("document", text("engine.failed")).size_full().child(
        Empty::new("engine-failed", IconName::CircleAlert, text("engine.failed"))
            .description(error)
            .action(
                Button::new("engine-failed-settings", text("menu.settings"))
                    .variant(ButtonVariant::Primary)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx)),
            ),
    );
    AppFrame::new("window")
        .label(text("app.name"))
        .rail(rail().bottom(settings_entry()))
        .center(
            div()
                .id("center")
                .test_support()
                .role(Role::Main)
                .aria_label(text("engine.failed"))
                .size_full()
                .child(center),
        )
}
