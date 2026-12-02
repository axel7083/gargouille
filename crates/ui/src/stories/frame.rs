//! Mockups, round 1: the frame of the window (#111). Four layouts to compare, on fake data.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Window, div, rems, size};

use super::Story;
use super::fake::{self, column, tool};
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{
    Avatar, Badge, Breadcrumb, Button, ButtonVariant, IconName, Input, InputState, Kbd, Label, Menu, MenuItem,
    Resizable, Sidebar, SidebarGroup, SidebarItem, StatusBar, Tab, TabBar, TabVariant, WorkspaceSwitcher,
};

/// A whole window, 1288 × 798 px at the base: a laptop's screen.
fn window_size() -> gpui_kit::Size<gpui_kit::Rems> {
    size(rems(92.), rems(57.))
}

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Mockup",
            name: "frame-a-ide",
            size: window_size(),
            render: ide,
        },
        Story {
            component: "Mockup",
            name: "frame-b-inbox",
            size: window_size(),
            render: inbox_first,
        },
        Story {
            component: "Mockup",
            name: "frame-c-minimal",
            size: window_size(),
            render: minimal,
        },
        Story {
            component: "Mockup",
            name: "frame-d-rail",
            size: window_size(),
            render: workspace_rail,
        },
    ]
}

/// The window: its body over the status bar.
fn window(body: impl IntoElement, cx: &App) -> AnyElement {
    let theme = cx.theme();
    column()
        .size_full()
        .bg(theme.background)
        .text_color(theme.foreground)
        .border_1()
        .border_color(theme.border)
        .child(div().flex_1().min_h_0().flex().child(body))
        .child(status_bar())
        .into_any_element()
}

fn status_bar() -> StatusBar {
    StatusBar::new("status", "Status")
        .start(Label::secondary("Synced 2 minutes ago"))
        .start(Label::secondary("GitHub · GitLab · Jira"))
        .end(Label::secondary("2 need you"))
        .end(Label::secondary("1 agent working"))
}

/// A region with a border on its right.
fn pane(width: Width, cx: &App) -> Div {
    column()
        .w(width)
        .flex_shrink_0()
        .h_full()
        .border_r_1()
        .border_color(cx.theme().border)
}

fn workspaces(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .header("Workspaces")
        .item(MenuItem::new("Work").checked(true))
        .item(MenuItem::new("Personal").checked(false))
        .item(MenuItem::new("Open source").checked(false))
        .separator()
        .item(MenuItem::new("Add a workspace").icon(IconName::Plus))
}

fn switcher() -> WorkspaceSwitcher {
    WorkspaceSwitcher::new("workspace", "Work", workspaces).detail("GitHub, GitLab, Jira")
}

/// The places of a workspace, as sidebar groups.
fn places(active: &'static str) -> [SidebarGroup; 3] {
    let item = |id: &'static str, label: &'static str, icon: IconName, count: usize| {
        SidebarItem::new(id, label).icon(icon).count(count).active(id == active)
    };
    [
        SidebarGroup::untitled()
            .item(item("inbox", "Inbox", IconName::Inbox, 12))
            .item(item("mine", "My pull requests", IconName::GitPullRequest, 3))
            .item(item("reviews", "Review requests", IconName::Eye, 5))
            .item(item("assigned", "Assigned to me", IconName::CircleUser, 4))
            .item(item("later", "Later", IconName::Clock, 0)),
        SidebarGroup::new("Boards")
            .trailing(tool("add-board", IconName::Plus, "Add a board"))
            .item(item("sprint", "Sprint board", IconName::LayoutDashboard, 15))
            .item(item("planning", "Planning", IconName::LayoutDashboard, 0)),
        SidebarGroup::new("Sessions")
            .item(item("session-1", "Cache for the reader", IconName::Bot, 0))
            .item(item("session-2", "Pin the 1.3 release", IconName::Bot, 0)),
    ]
}

/// A: like an IDE. A rail of activities, a dock with the list, editor tabs, a dock of facts.
fn ide(_: &mut Window, cx: &mut App) -> AnyElement {
    let rail_button = |id: &'static str, icon: IconName, label: &'static str, selected: bool| {
        tool(id, icon, label).size(ControlSize::Md).selected(selected)
    };
    let rail = pane(Width::Rail, cx)
        .items_center()
        .gap(Space::Xs)
        .py(Space::Sm)
        .child(Avatar::new("rail-workspace", "Work"))
        .child(div().h(Space::Sm))
        .child(Badge::count("rail-inbox-count", 12, "12 to see").child(rail_button(
            "rail-inbox",
            IconName::Inbox,
            "Inbox",
            true,
        )))
        .child(rail_button(
            "rail-mine",
            IconName::GitPullRequest,
            "My pull requests",
            false,
        ))
        .child(rail_button("rail-reviews", IconName::Eye, "Review requests", false))
        .child(rail_button("rail-boards", IconName::LayoutDashboard, "Boards", false))
        .child(rail_button("rail-sessions", IconName::Bot, "Sessions", false))
        .child(div().flex_1())
        .child(rail_button("rail-settings", IconName::Settings, "Settings", false));
    let list = pane(Width::ListPane, cx).child(fake::list("Inbox", 9, true));
    let center = column().flex_1().child(fake::tabs()).child(fake::item());
    let dock = column()
        .w(Width::Dock)
        .flex_shrink_0()
        .border_l_1()
        .border_color(cx.theme().border)
        .child(fake::facts());
    window(
        div()
            .size_full()
            .flex()
            .child(rail)
            .child(list)
            .child(center)
            .child(dock),
        cx,
    )
}

/// B: inbox first. A sidebar of the workspace's places, the list, a reading pane.
fn inbox_first(_: &mut Window, cx: &mut App) -> AnyElement {
    let [first, boards, sessions] = places("inbox");
    let sidebar = Sidebar::new("nav", "Navigation")
        .header(switcher())
        .group(first)
        .group(boards)
        .group(sessions)
        .footer(SidebarItem::new("settings", "Settings").icon(IconName::Settings));
    let list = pane(Width::ListPane, cx).child(fake::list("Inbox", 9, true));
    let reading = column().flex_1().child(fake::tabs()).child(fake::item());
    window(div().size_full().flex().child(sidebar).child(list).child(reading), cx)
}

/// C: minimal, like Zed. A top bar (where, the palette), then panes; the rest is in the
/// palette.
fn minimal(window_: &mut Window, cx: &mut App) -> AnyElement {
    let search = window_.use_keyed_state("palette-search", cx, |window, cx| {
        InputState::new(window, cx).placeholder("Search items, or run a command")
    });
    let border = cx.theme().border;
    let top = div()
        .flex_shrink_0()
        .h(ControlSize::Lg.height())
        .flex()
        .items_center()
        .gap(Space::Md)
        .px(Space::Sm)
        .border_b_1()
        .border_color(border)
        .child(Avatar::new("top-workspace", "Work").size(ControlSize::Sm))
        .child(
            Breadcrumb::new("where", "Location")
                .link("Work", |_, _, _| {})
                .link("Inbox", |_, _, _| {})
                .current("acme/widget#42"),
        )
        .child(div().flex_1())
        .child(
            div().w(Width::ListPane).child(
                Input::new("palette", &search, "Search")
                    .leading_icon(IconName::Search)
                    .size(ControlSize::Sm)
                    .trailing(Kbd::new(
                        "palette-key",
                        gpui_kit::Keystroke::parse("ctrl-k").expect("a valid keystroke"),
                    )),
            ),
        )
        .child(div().flex_1())
        .child(tool("top-settings", IconName::Settings, "Settings"));
    let views = TabBar::new("views")
        .variant(TabVariant::Underline)
        .tab(Tab::new("Inbox").suffix(|_, _| Label::secondary("12").into_any_element()))
        .tab(Tab::new("Mine").suffix(|_, _| Label::secondary("3").into_any_element()))
        .tab(Tab::new("Reviews").suffix(|_, _| Label::secondary("5").into_any_element()))
        .tab(Tab::new("Board"));
    let list = column()
        .size_full()
        .child(div().px(Space::Sm).child(views))
        .child(fake::list("Inbox", 9, false));
    let body = column().size_full().child(top).child(
        div().flex_1().min_h_0().child(
            Resizable::horizontal("panes")
                .panel(Some(Width::ListPane), list)
                .panel(None, fake::item()),
        ),
    );
    window(body, cx)
}

/// D: a rail of workspaces, like Slack: each workspace a click away, with what needs you in
/// each.
fn workspace_rail(_: &mut Window, cx: &mut App) -> AnyElement {
    let workspace = |id: &'static str, name: &'static str, count: usize, selected: bool| {
        let avatar = Avatar::new(id, name).size(ControlSize::Md);
        let mark = div()
            .p(Space::Xxs)
            .rounded(crate::tokens::Radius::Lg.get(cx))
            .when(selected, |mark| mark.border_2().border_color(cx.theme().primary))
            .child(avatar);
        if count > 0 {
            Badge::count(gpui_kit::ElementId::Name(format!("{id}-count").into()), count, "to see")
                .child(mark)
                .into_any_element()
        } else {
            mark.into_any_element()
        }
    };
    let rail = pane(Width::Rail, cx)
        .items_center()
        .gap(Space::Sm)
        .py(Space::Sm)
        .bg(cx.theme().secondary)
        .child(workspace("ws-work", "Work", 12, true))
        .child(workspace("ws-personal", "Personal", 3, false))
        .child(workspace("ws-oss", "Open source", 0, false))
        .child(Button::icon("ws-add", IconName::Plus, "Add a workspace").variant(ButtonVariant::Ghost));
    let [first, boards, sessions] = places("inbox");
    let sidebar = Sidebar::new("nav", "Navigation")
        .header(
            column()
                .px(Space::Sm)
                .child(
                    Label::new("Work")
                        .typography(Typography::Lg)
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(Label::secondary("GitHub, GitLab, Jira")),
        )
        .group(first)
        .group(boards)
        .group(sessions)
        .footer(SidebarItem::new("settings", "Settings").icon(IconName::Settings));
    let list = pane(Width::ListPane, cx).child(fake::list("Inbox", 9, true));
    let reading = column().flex_1().child(fake::tabs()).child(fake::item());
    window(
        div()
            .size_full()
            .flex()
            .child(rail)
            .child(sidebar)
            .child(list)
            .child(reading),
        cx,
    )
}
