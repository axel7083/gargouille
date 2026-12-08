//! The window's frame (frame H): a rail of places, the place's list, the open tabs over what is
//! open, the active tab's details on the right, the status bar under them. Assembled from
//! `gargouille-ui`'s navigation ([`AppFrame`]); switching places changes only the list.
//!
//! The list has one width for every place ([`SidePanelWidth`], stored in `ui.toml` by the
//! workspace), and the tabs are the same whatever the place: anything opened is a tab, a settings
//! page too. The settings' tabs outlive the engine: when it starts again after a change, or fails
//! to ([`Stopped`]), they are carried over ([`SettingsCarry`]).

mod stopped;
mod tabs;

use std::rc::Rc;
use std::sync::Arc;

use gargouille_model::agent::SessionKey;
use gargouille_model::{ItemKey, ItemRef, ItemState, ItemType, SourceIdentity};
use gargouille_ui::{
    AppFrame, Button, ButtonVariant, DocumentHead, Empty, IconName, Island, ItemIcon, ItemMark, LinkedItems,
    PanelHeader, Rail, RailItem, SidePanel, SourceMark, Tab, TabBar, TabVariant, tokens::ControlSize,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, Role, SharedString, Subscription, TestSupportExt as _, WeakEntity, Window, div,
};

pub use self::stopped::Stopped;
use self::tabs::Tabs;
use crate::inbox::{AddConnection, InboxView, OpenItem};
use crate::item::ItemPanel;
use crate::sessions::{
    About, OpenHandler, OpenSession, SessionDetails, SessionPanel, SessionsView, StartSession, StartedSession,
    linked_items, new_session,
};
use crate::settings::{OpenPage, Section, Settings, SettingsPage, SettingsTab, add_connection, sections_panel};
use crate::state::{Bridge, ItemModel, SessionModel, session_title};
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
    /// The settings: their sections in the list, each opening its tab.
    Settings,
}

impl Place {
    /// The places at the top of the rail, in its order; the settings are at its bottom.
    pub const ALL: [Self; 3] = [Self::Inbox, Self::Agents, Self::Views];

    fn id(self) -> &'static str {
        match self {
            Self::Inbox => "inbox",
            Self::Agents => "agents",
            Self::Views => "views",
            Self::Settings => "settings",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Inbox => IconName::Inbox,
            Self::Agents => IconName::Bot,
            Self::Views => IconName::LayoutDashboard,
            Self::Settings => IconName::Settings,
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

/// An open session: its tab (the conversation), shared model.
struct SessionTab {
    key: SessionKey,
    model: Entity<SessionModel>,
    panel: Entity<SessionPanel>,
    /// Its details, on the right: sub-agents, background work.
    details: Entity<SessionDetails>,
    _model: Subscription,
    /// Its panel and details open sessions too: a sub-agent, a parent; its panel an item (a pull
    /// request opened).
    _opens: [Subscription; 3],
}

/// Something open in a tab: an item, a session or a settings page. Views join them later.
enum OpenTab {
    Item(ItemTab),
    Session(SessionTab),
    Settings(SettingsTab),
}

/// What a tab shows, to find it again.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Opened {
    Item(ItemKey),
    Session(SessionKey),
    Settings(SettingsPage),
}

impl OpenTab {
    /// What it shows.
    fn opened(&self) -> Opened {
        match self {
            Self::Item(tab) => Opened::Item(tab.key.clone()),
            Self::Session(tab) => Opened::Session(tab.key),
            Self::Settings(tab) => Opened::Settings(tab.page().clone()),
        }
    }

    /// The item it shows, if it shows one.
    fn item(&self) -> Option<&ItemKey> {
        match self {
            Self::Item(tab) => Some(&tab.key),
            Self::Session(_) | Self::Settings(_) => None,
        }
    }

    /// The session it shows, if it shows one.
    fn session(&self) -> Option<SessionKey> {
        match self {
            Self::Item(_) | Self::Settings(_) => None,
            Self::Session(tab) => Some(tab.key),
        }
    }

    /// The settings page it shows, if it shows one.
    fn settings(&self) -> Option<&SettingsPage> {
        match self {
            Self::Settings(tab) => Some(tab.page()),
            Self::Item(_) | Self::Session(_) => None,
        }
    }
}

/// The settings' tabs and whether the Settings place is shown, carried from one frame to the
/// next when the engine starts again.
#[derive(Debug, Default)]
pub struct SettingsCarry {
    /// The Settings place is the one shown.
    pub showing: bool,
    /// The settings' tabs, in order.
    pub tabs: Vec<SettingsTab>,
    /// Which of them was the active tab, if one was.
    pub active: Option<usize>,
}

/// The frame of a running engine: the places, their lists, the tabs.
pub struct Shell {
    setup: Arc<Setup>,
    bridge: Entity<Bridge>,
    settings: Entity<Settings>,
    place: Place,
    inbox: Entity<InboxView>,
    sessions: Entity<SessionsView>,
    status: Entity<StatusBarView>,
    tabs: Tabs<OpenTab>,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for Shell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Shell")
            .field("place", &self.place)
            .field("tabs", &self.tabs.iter().map(OpenTab::opened).collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Shell {
    /// The frame on `bridge`'s engine, with `settings` and the settings' tabs `carry` brings
    /// (on the inbox, nothing open, when it brings none).
    pub fn new(
        setup: Arc<Setup>,
        bridge: Entity<Bridge>,
        settings: Entity<Settings>,
        carry: SettingsCarry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let sources: Vec<SourceIdentity> = setup.kinds.iter().map(|kind| kind.identity()).collect();
        let no_connections = settings.read(cx).connections().is_empty();
        let inbox = cx.new(|cx| InboxView::new(&bridge, sources.clone(), no_connections, cx));
        let sessions = cx.new(|cx| SessionsView::new(&bridge, sources, cx));
        let status = cx.new(|cx| StatusBarView::new(bridge.clone(), cx));
        let subscriptions = vec![
            cx.subscribe(&inbox, |shell, _, OpenItem(key), cx| shell.open_item(key.clone(), cx)),
            cx.subscribe_in(&inbox, window, |shell, _, AddConnection, window, cx| {
                shell.add_connection(window, cx);
            }),
            // A connection removed takes its tab with it; the tabs say what the settings say.
            cx.observe(&settings, |shell, settings, cx| {
                let gone: Vec<usize> = shell
                    .tabs
                    .iter()
                    .enumerate()
                    .filter_map(|(index, tab)| match tab.settings() {
                        Some(SettingsPage::Connection(id)) if settings.read(cx).connection(id).is_none() => Some(index),
                        _ => None,
                    })
                    .collect();
                for index in gone.into_iter().rev() {
                    shell.close(index, cx);
                }
                cx.notify();
            }),
            cx.subscribe_in(&sessions, window, |shell, _, OpenSession(key), window, cx| {
                shell.open_session(*key, window, cx);
            }),
            cx.subscribe_in(&sessions, window, |shell, _, StartSession, window, cx| {
                shell.new_session(None, window, cx);
            }),
            // Its count and whether something needs the user show in the frame.
            cx.observe(&inbox, |_, _, cx| cx.notify()),
            // The frame draws the status bar it says.
            cx.observe(&status, |_, _, cx| cx.notify()),
            cx.observe(&sessions, |_, _, cx| cx.notify()),
        ];
        let mut tabs = Tabs::default();
        let active = carry.active;
        for tab in carry.tabs {
            tabs.push(OpenTab::Settings(tab));
        }
        if let Some(active) = active {
            tabs.activate(active);
        }
        Self {
            setup,
            bridge,
            settings,
            place: if carry.showing { Place::Settings } else { Place::Inbox },
            inbox,
            sessions,
            status,
            tabs,
            _subscriptions: subscriptions,
        }
    }

    /// Takes the settings' tabs, to carry them to the next frame.
    pub fn take_settings(&mut self) -> SettingsCarry {
        let active = self.tabs.active_index();
        let (tabs, _) = std::mem::take(&mut self.tabs).into_parts();
        let mut carry = SettingsCarry {
            showing: self.place == Place::Settings,
            ..SettingsCarry::default()
        };
        for (index, tab) in tabs.into_iter().enumerate() {
            if let OpenTab::Settings(tab) = tab {
                if active == Some(index) {
                    carry.active = Some(carry.tabs.len());
                }
                carry.tabs.push(tab);
            }
        }
        carry
    }

    /// What opens a settings page in this frame, from a page or the side panel.
    fn opener(cx: &Context<Self>) -> OpenPage {
        let shell = cx.entity().downgrade();
        Rc::new(move |page, _, cx| {
            let _ = shell.update(cx, |shell, cx| shell.open_page(page, cx));
        })
    }

    /// Opens settings page `page` in a tab, or brings its tab forward when it is open.
    pub fn open_page(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if let Some(index) = self.tabs.find(|tab| tab.settings() == Some(&page)) {
            self.activate(index, cx);
            return;
        }
        let open = Self::opener(cx);
        let tab = SettingsTab::new(&self.settings, page, open, cx);
        self.tabs.push(OpenTab::Settings(tab));
        self.follow_active(cx);
    }

    /// Shows the Settings place; the Connections open in a tab when no settings page is.
    pub fn show_settings(&mut self, cx: &mut Context<Self>) {
        self.show(Place::Settings, cx);
        if self.tabs.find(|tab| tab.settings().is_some()).is_none() {
            self.open_page(SettingsPage::Section(Section::Connections), cx);
        }
    }

    /// Adds a connection: the Settings place, its Connections tab, the dialog over it.
    pub fn add_connection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.show(Place::Settings, cx);
        self.open_page(SettingsPage::Section(Section::Connections), cx);
        add_connection(&self.settings, window, cx);
    }

    /// The settings page the active tab shows, if it shows one.
    #[must_use]
    pub fn active_settings_page(&self) -> Option<&SettingsPage> {
        self.tabs.active().and_then(OpenTab::settings)
    }

    /// The inbox's list.
    #[must_use]
    pub fn inbox(&self) -> &Entity<InboxView> {
        &self.inbox
    }

    /// The Agents place's list.
    #[must_use]
    pub fn sessions(&self) -> &Entity<SessionsView> {
        &self.sessions
    }

    /// The tab of session `key`, when it is open.
    #[must_use]
    pub fn session_panel(&self, key: SessionKey) -> Option<&Entity<SessionPanel>> {
        self.tabs.iter().find_map(|tab| match tab {
            OpenTab::Session(tab) if tab.key == key => Some(&tab.panel),
            _ => None,
        })
    }

    /// The details of session `key`, when its tab is open.
    #[must_use]
    pub fn session_details(&self, key: SessionKey) -> Option<&Entity<SessionDetails>> {
        self.tabs.iter().find_map(|tab| match tab {
            OpenTab::Session(tab) if tab.key == key => Some(&tab.details),
            _ => None,
        })
    }

    /// The session the active tab shows, if it shows one.
    #[must_use]
    pub fn active_session(&self) -> Option<SessionKey> {
        self.tabs.active().and_then(OpenTab::session)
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
        if let Some(index) = self.tabs.find(|tab| tab.item() == Some(&key)) {
            self.activate(index, cx);
            return;
        }
        let model = self.bridge.update(cx, |bridge, cx| bridge.open(key.clone(), cx));
        let bridge = self.bridge.clone();
        let shell = cx.entity().downgrade();
        let panel = {
            let model = model.clone();
            cx.new(|cx| {
                ItemPanel::new(bridge, model, cx).on_work_with_agent(move |key, window, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.new_session(Some(key), window, cx));
                })
            })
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

    /// Opens session `key` in a tab, or brings its tab forward when it is open.
    pub fn open_session(&mut self, key: SessionKey, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab_of(key, None, window, cx);
    }

    /// Opens session `key` in a tab (`started` just now, when it was), or brings its tab forward.
    fn open_tab_of(
        &mut self,
        key: SessionKey,
        started: Option<StartedSession>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(index) = self.tabs.find(|tab| tab.session() == Some(key)) {
            self.activate(index, cx);
            return;
        }
        let model = self.bridge.update(cx, |bridge, cx| bridge.open_session(key, cx));
        // Just started: its agent and item are known before the session is read.
        let (agent, about) = match started {
            Some(started) => (started.agent, started.about),
            None => (self.agent_name(&model, cx), None),
        };
        let bridge = self.bridge.clone();
        let panel = {
            let model = model.clone();
            cx.new(|cx| SessionPanel::new(&bridge, model, agent, about, window, cx))
        };
        let details = {
            let (engine, model) = (Arc::clone(self.bridge.read(cx).engine()), model.clone());
            cx.new(|cx| SessionDetails::new(engine, model, cx))
        };
        let opens = [
            cx.subscribe_in(&panel, window, |shell, _, OpenSession(key), window, cx| {
                shell.open_session(*key, window, cx);
            }),
            cx.subscribe_in(&details, window, |shell, _, OpenSession(key), window, cx| {
                shell.open_session(*key, window, cx);
            }),
            cx.subscribe(&panel, |shell, _, OpenItem(key), cx| shell.open_item(key.clone(), cx)),
        ];
        // Its tab shows the session as it is now; a session deleted closes its tab.
        let observe = cx.observe(&model, |shell, model, cx| {
            if model.read(cx).deleted() {
                let key = model.read(cx).key();
                if let Some(index) = shell.tabs.find(|tab| tab.session() == Some(key)) {
                    shell.close(index, cx);
                }
                return;
            }
            shell.mark_read(cx);
            cx.notify();
        });
        self.tabs.push(OpenTab::Session(SessionTab {
            key,
            model,
            panel,
            details,
            _model: observe,
            _opens: opens,
        }));
        self.follow_active(cx);
    }

    /// Opens the form starting a session (about `about`); the session opens in a tab once it
    /// started.
    pub fn new_session(&mut self, about: Option<&ItemKey>, window: &mut Window, cx: &mut Context<Self>) {
        let shell: WeakEntity<Self> = cx.entity().downgrade();
        // In git when its connection's repositories are reached: the item's tab read it.
        let about = about.map(|key| {
            let connection = self.tabs.iter().find_map(|tab| match tab {
                OpenTab::Item(tab) if &tab.key == key => {
                    tab.model.read(cx).view().map(|view| view.row.item.connection.clone())
                }
                _ => None,
            });
            let engine = self.bridge.read(cx).engine();
            About {
                key: key.clone(),
                git: connection.filter(|connection| engine.reaches_with_git(connection)),
            }
        });
        new_session(
            &self.bridge,
            about,
            move |started, window, cx| {
                let _ = shell.update(cx, |shell, cx| {
                    shell.show(Place::Agents, cx);
                    shell.open_tab_of(started.key, Some(started), window, cx);
                });
            },
            window,
            cx,
        );
    }

    /// The name of the agent of `model`'s session.
    fn agent_name(&self, model: &Entity<SessionModel>, cx: &App) -> SharedString {
        let list = self.bridge.read(cx).sessions().read(cx);
        let id = model
            .read(cx)
            .summary()
            .map(|summary| summary.agent.clone())
            .or_else(|| list.summary(model.read(cx).key()).map(|summary| summary.agent.clone()))
            .unwrap_or_default();
        list.agents()
            .iter()
            .find(|agent| agent.id == id)
            .map_or_else(|| id.clone().into(), |agent| agent.name.clone().into())
    }

    /// The active session's agent replied while the user looks at it: it is read.
    fn mark_read(&self, cx: &mut Context<Self>) {
        let Some(OpenTab::Session(tab)) = self.tabs.active() else {
            return;
        };
        let model = tab.model.read(cx);
        if model.summary().is_some_and(|summary| summary.unread) {
            // One-shot: the change comes back through the bridge.
            drop(self.bridge.read(cx).engine().mark_session_read(model.key()));
        }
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
        let item = self.tabs.active().and_then(OpenTab::item).cloned();
        let session = self.tabs.active().and_then(OpenTab::session);
        self.inbox.update(cx, |inbox, cx| inbox.set_selected(item, cx));
        self.sessions
            .update(cx, |sessions, cx| sessions.set_selected(session, cx));
        self.mark_read(cx);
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
        let agents_need_me = self.sessions.read(cx).needs_me(cx) > 0;
        Place::ALL
            .into_iter()
            .fold(rail(), |rail, place| {
                rail.item(
                    RailItem::new(format!("place-{}", place.id()), place.icon(), place.name())
                        .active(place == self.place)
                        .dot((place == Place::Inbox && needs_me) || (place == Place::Agents && agents_need_me))
                        .on_click(cx.listener(move |shell, _: &ClickEvent, _, cx| shell.show(place, cx))),
                )
            })
            .bottom(settings_entry(self.place == Place::Settings))
    }

    fn render_list(&self, window: &Window, cx: &mut Context<Self>) -> SidePanel {
        let place = self.place;
        let header = PanelHeader::new(format!("{}-header", place.id()), place.name());
        let panel = SidePanel::new(format!("{}-panel", place.id()), place.name());
        match place {
            Place::Inbox => panel
                .header(header.count(self.inbox.read(cx).count()))
                .child(self.inbox.clone()),
            Place::Agents => panel
                .header(
                    header
                        .count(self.sessions.read(cx).count())
                        // The keyboard sees what the pointer does.
                        .show_actions(self.sessions.read(cx).has_focus(window, cx))
                        .action(
                            Button::icon("new-session", IconName::Plus, text("session.new.title"))
                                .variant(ButtonVariant::Ghost)
                                .size(ControlSize::Sm)
                                .on_click(cx.listener(|shell, _: &ClickEvent, window, cx| {
                                    shell.new_session(None, window, cx);
                                })),
                        ),
                )
                .child(self.sessions.clone()),
            Place::Views => panel.header(header).child(
                Empty::new("views-empty", IconName::LayoutDashboard, text("views.empty.title"))
                    .description(text("views.empty.description")),
            ),
            Place::Settings => {
                let active = self.active_settings_page().map(SettingsPage::section);
                sections_panel(active, &Self::opener(cx))
            }
        }
    }

    fn render_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut bar = TabBar::new("tabs")
            .variant(TabVariant::Editor)
            .label(text("tabs.label"))
            .selected(self.tabs.active_index().unwrap_or_default())
            .on_select(cx.listener(|shell, index: &usize, _, cx| shell.activate(*index, cx)));
        for (index, tab) in self.tabs.iter().enumerate() {
            let on_close = cx.listener(move |shell, _: &ClickEvent, _, cx| shell.close(index, cx));
            let view = match tab {
                OpenTab::Item(tab) => {
                    let name = self.bridge.read(cx).engine().reference(&tab.key);
                    let (item_type, state, source) = self.mark(tab, cx);
                    let close = rust_i18n::t!("tabs.close", tab = name).into_owned();
                    Tab::new(name)
                        .leading(move |_, _| match source {
                            Some(source) => ItemMark::new(item_type, state, source).into_any_element(),
                            None => ItemIcon::new(item_type, state).into_any_element(),
                        })
                        .on_close(close, on_close)
                }
                OpenTab::Session(tab) => {
                    let name = session_tab_name(self.bridge.read(cx).engine(), &tab.model, cx);
                    let close = rust_i18n::t!("tabs.close", tab = name).into_owned();
                    Tab::new(name).icon(IconName::Bot).on_close(close, on_close)
                }
                OpenTab::Settings(tab) => {
                    let settings = self.settings.read(cx);
                    let close = rust_i18n::t!("tabs.close", tab = tab.name(settings)).into_owned();
                    tab.tab(settings).on_close(close, on_close)
                }
            };
            bar = bar.tab(view);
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
            Some(OpenTab::Session(tab)) => tab.panel.clone().into_any_element(),
            Some(OpenTab::Settings(tab)) => tab.view().clone().into_any_element(),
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

    fn render_details(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let title = text("details.title");
        let panel = SidePanel::new("details", title.clone()).header(PanelHeader::new("details-header", title.clone()));
        let panel = match self.tabs.active() {
            // The linked items come first; the item's own details move here in #176.
            Some(OpenTab::Item(_)) => panel.child(
                div()
                    .p(gargouille_ui::tokens::Space::Xs)
                    .child(LinkedItems::new("linked", text("details.linked")).empty(text("details.linked.none"))),
            ),
            Some(OpenTab::Session(tab)) => {
                let shell = cx.entity().downgrade();
                let open: OpenHandler = std::rc::Rc::new(move |key, _, cx| {
                    let _ = shell.update(cx, |shell, cx| shell.open_item(key.clone(), cx));
                });
                let engine = Arc::clone(self.bridge.read(cx).engine());
                let (offered, linked) = linked_items(&engine, &tab.model, |key| self.source(key), &open, cx);
                panel.child(
                    div()
                        .p(gargouille_ui::tokens::Space::Xs)
                        .flex()
                        .flex_col()
                        .gap(gargouille_ui::tokens::Space::Md)
                        .children(offered)
                        .child(linked)
                        .child(tab.details.clone()),
                )
            }
            Some(OpenTab::Settings(_)) | None => {
                panel.child(Empty::new("details-none", IconName::PanelRight, text("details.none")))
            }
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let frame = AppFrame::new("window")
            .label(text("app.name"))
            .rail(self.render_rail(cx))
            .left(self.render_list(window, cx))
            .center(self.render_center(cx));
        // A settings page has no details: it takes the room.
        let frame = if self.active_settings_page().is_some() {
            frame
        } else {
            frame.right(self.render_details(cx))
        };
        frame.status(self.status.read(cx).bar("status", text("status.label"), cx))
    }
}

/// What a session's tab is called: its title, as stored (an item it is about as `engine`'s
/// sources write it).
fn session_tab_name(engine: &gargouille_engine::Engine, model: &Entity<SessionModel>, cx: &App) -> SharedString {
    let model = model.read(cx);
    match model.summary() {
        Some(summary) => session_title(engine, summary).into(),
        None => rust_i18n::t!("session.title.untitled", number = model.key().0)
            .into_owned()
            .into(),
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

/// The Settings place, at the bottom of the rail; `active` when it is the place shown.
fn settings_entry(active: bool) -> RailItem {
    RailItem::new("place-settings", Place::Settings.icon(), Place::Settings.name())
        .active(active)
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx))
}
