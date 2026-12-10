//! Views, in the Views place: its list of views in groups (the built-in ones, then each
//! connection's lists and boards) with their counts ([`ViewsPanel`]); a view chosen opens in its own tab
//! ([`OpenView`]), where its page ([`ViewPage`]) shows what it keeps as a list in groups, or as a
//! board in the columns of the board feed, a filter field as wide as either over it, and the
//! selected item previewed in the margin.
//!
//! What a view keeps is the engine's query ([`gargouille_engine::Engine::view`]), kept current
//! by the bridge as the inbox is; making and editing views is not here yet.

mod page;

use gargouille_engine::{ViewId, ViewInfo};
use gargouille_ui::{GroupedList, IconName, ListGroup, SidebarItem};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, ElementId, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Window, div};

pub use self::page::{ItemHandler, ViewPage};
use crate::state::{Bridge, ViewList};
use crate::text;

/// A view chosen in the list, to open in its tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenView(pub ViewId);

/// What view `info` is called: a built-in one's name, a list's or a board's feed's.
#[must_use]
pub fn name(info: &ViewInfo) -> SharedString {
    match (&info.id, &info.feed) {
        (ViewId::List(id) | ViewId::Board(id), feed) => feed
            .as_ref()
            .and_then(|feed| feed.name.clone())
            .unwrap_or_else(|| id.clone())
            .into(),
        (id, _) => text(&format!("views.built_in.{}", slug(id))),
    }
}

/// The icon of view `id`, in the list and on its tab.
#[must_use]
pub fn icon(id: &ViewId) -> IconName {
    match id {
        ViewId::ReviewRequests => IconName::Eye,
        ViewId::Authored => IconName::GitPullRequest,
        ViewId::Assigned => IconName::ListChecks,
        ViewId::List(_) => IconName::ListFilter,
        ViewId::Board(_) => IconName::LayoutDashboard,
    }
}

/// A name for view `id` in ids and translation keys.
fn slug(id: &ViewId) -> String {
    match id {
        ViewId::ReviewRequests => "review_requests".to_owned(),
        ViewId::Authored => "authored".to_owned(),
        ViewId::Assigned => "assigned".to_owned(),
        ViewId::List(feed) => format!("list-{feed}"),
        ViewId::Board(feed) => format!("board-{feed}"),
    }
}

/// The element id of view `id`'s entry in the list.
#[must_use]
pub fn entry_id(id: &ViewId) -> ElementId {
    ElementId::Name(format!("view-{}", slug(id)).into())
}

/// The list of views, in the Views place.
pub struct ViewsPanel {
    list: Entity<ViewList>,
    /// The view the active tab shows, if one.
    selected: Option<ViewId>,
    /// The list's: one tab stop whose arrows move through the views.
    focus: FocusHandle,
    _list: Subscription,
}

impl std::fmt::Debug for ViewsPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewsPanel")
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<OpenView> for ViewsPanel {}

impl ViewsPanel {
    /// The views of `bridge`.
    pub fn new(bridge: &Entity<Bridge>, cx: &mut Context<Self>) -> Self {
        let list = bridge.read(cx).views().clone();
        let observe = cx.observe(&list, |_, _, cx| cx.notify());
        Self {
            list,
            selected: None,
            focus: cx.focus_handle(),
            _list: observe,
        }
    }

    /// Chooses view `id`: it is selected, and opened in its tab ([`OpenView`]).
    pub fn select(&mut self, id: ViewId, cx: &mut Context<Self>) {
        self.set_selected(Some(id.clone()), cx);
        cx.emit(OpenView(id));
    }

    /// Selects view `id` without opening it: the list follows the active tab.
    pub fn set_selected(&mut self, id: Option<ViewId>, cx: &mut Context<Self>) {
        if self.selected != id {
            self.selected = id;
            cx.notify();
        }
    }

    /// How many views there are.
    #[must_use]
    pub fn count(&self, cx: &App) -> usize {
        self.list.read(cx).views().len()
    }

    /// The views in their groups, in order: the built-in ones, then each connection's lists and
    /// boards (titled by the connection).
    fn groups(views: &[ViewInfo]) -> Vec<(SharedString, Vec<&ViewInfo>)> {
        let mut groups: Vec<(SharedString, Vec<&ViewInfo>)> = vec![(text("views.group.built_in"), Vec::new())];
        for view in views {
            match &view.feed {
                None => groups[0].1.push(view),
                Some(feed) => {
                    let title: SharedString = feed.connection.clone().into();
                    match groups.iter_mut().skip(1).find(|(group, _)| *group == title) {
                        Some((_, members)) => members.push(view),
                        None => groups.push((title, vec![view])),
                    }
                }
            }
        }
        groups
    }

    /// The view at `place` (its group's, then its own), as the list holds it now.
    fn id_at(&self, (group, row): (usize, usize), cx: &App) -> Option<ViewId> {
        let groups = Self::groups(self.list.read(cx).views());
        groups
            .get(group)
            .and_then(|(_, members)| members.get(row))
            .map(|view| view.id.clone())
    }
}

impl Render for ViewsPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list.read(cx);
        let groups = Self::groups(list.views());
        let selected = groups.iter().enumerate().find_map(|(at, (_, members))| {
            members
                .iter()
                .position(|view| Some(&view.id) == self.selected.as_ref())
                .map(|row| (at, row))
        });
        let mut grouped = GroupedList::new("views-list", text("views.list"));
        for (at, (title, members)) in groups.iter().enumerate() {
            let members: Vec<_> = members.iter().map(|&view| view.clone()).collect();
            let (count, selected, panel) = (members.len(), self.selected.clone(), cx.entity());
            let row = move |at: usize, _: &mut Window, _: &mut App| {
                let view = &members[at];
                let (id, panel) = (view.id.clone(), panel.clone());
                SidebarItem::new(entry_id(&view.id), name(view))
                    .icon(icon(&view.id))
                    .count(view.count)
                    .active(selected.as_ref() == Some(&view.id))
                    .on_click(move |_, _, cx| panel.update(cx, |panel, cx| panel.select(id.clone(), cx)))
            };
            grouped = grouped.group(
                ListGroup::new(ElementId::Name(format!("views-group-{at}").into()), title.clone())
                    .open(true)
                    .rows(count, row),
            );
        }
        div().id("views").size_full().child(grouped.keys(
            &self.focus,
            selected,
            cx.listener(|panel, place: &(usize, usize), _, cx| {
                if let Some(id) = panel.id_at(*place, cx) {
                    panel.select(id, cx);
                }
            }),
        ))
    }
}
