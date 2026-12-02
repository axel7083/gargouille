//! Mockups, round 1: the frame of the window (#111).
//!
//! Both variants: the inbox in the agent's groups, the chat at the centre under rounded tabs and
//! a header saying where the item lives, the item's details on the right. They differ in the
//! places: a rail (an icon over its name) or the workspace's sidebar.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Window, div, rems, size};

use super::Story;
use super::fake::{self, column, heading, tool};
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Space, Width};
use crate::{
    AgentState, AgentStatus, Button, ButtonVariant, DropdownMenu, IconName, Island, Label, Menu, MenuItem, Rail,
    RailItem, Sidebar, SidebarGroup, SidebarItem, Source, SourceMark, WorkspaceSwitcher,
};
use gpui_kit::component::Icon;

/// A whole window, 1596 × 952 px at the base: a desktop screen.
fn window_size() -> gpui_kit::Size<gpui_kit::Rems> {
    size(rems(114.), rems(68.))
}

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Mockup",
            name: "frame-h-rail",
            size: window_size(),
            render: with_rail,
        },
        Story {
            component: "Mockup",
            name: "frame-i-sidebar",
            size: window_size(),
            render: with_sidebar,
        },
    ]
}

/// The window: islands on the canvas, the status bar under them.
fn frame(body: impl IntoElement, cx: &App) -> AnyElement {
    column()
        .size_full()
        .bg(cx.surfaces().canvas)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .gap(Space::Xs)
                .p(Space::Xs)
                .pb_0()
                .child(body),
        )
        .child(fake::status_bar())
        .into_any_element()
}

/// An island `width` wide, or taking what is left when `None`.
fn island(id: &'static str, label: &'static str, width: Option<Width>) -> Island {
    let island = Island::new(id, label).h_full();
    match width {
        Some(width) => island.w(width).flex_shrink_0(),
        None => island.flex_1(),
    }
}

fn workspaces(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .header("Workspaces")
        .item(MenuItem::new("Work").checked(true))
        .item(MenuItem::new("Personal").checked(false))
        .separator()
        .item(MenuItem::new("Add a workspace").icon(IconName::Plus))
}

/// The places as a rail, on the canvas: an icon over its name.
fn rail() -> Rail {
    Rail::new("rail", "Places")
        .top(
            div().pb(Space::Sm).child(DropdownMenu::new(
                Button::new("rail-workspace", "Work")
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm),
                workspaces,
            )),
        )
        .item(
            RailItem::new("rail-inbox", IconName::Inbox, "Inbox")
                .active(true)
                .dot(true),
        )
        .item(RailItem::new("rail-agents", IconName::Bot, "Agents").dot(true))
        .item(RailItem::new("rail-tasks", IconName::ListChecks, "Tasks"))
        .item(RailItem::new("rail-views", IconName::LayoutDashboard, "Views"))
        .bottom(RailItem::new("rail-settings", IconName::Settings, "Settings"))
}

/// The places as a sidebar: the workspace's switcher, its places and saved views.
fn sidebar() -> Island {
    island("navigation", "Navigation", Some(Width::Sidebar)).child(
        Sidebar::new("nav", "Navigation")
            .header(WorkspaceSwitcher::new("workspace", "Work", workspaces).detail("GitHub, GitLab, Jira"))
            .group(
                SidebarGroup::untitled()
                    .item(
                        SidebarItem::new("inbox", "Inbox")
                            .icon(IconName::Inbox)
                            .count(5)
                            .active(true),
                    )
                    .item(SidebarItem::new("agents", "Agents").icon(IconName::Bot).count(2))
                    .item(SidebarItem::new("tasks", "Tasks").icon(IconName::ListChecks).count(3)),
            )
            .group(
                SidebarGroup::new("Views")
                    .trailing(tool("add-view", IconName::Plus, "Add a view"))
                    .item(
                        SidebarItem::new("mine", "My pull requests")
                            .icon(IconName::GitPullRequest)
                            .count(4),
                    )
                    .item(
                        SidebarItem::new("sprint", "Sprint 12")
                            .icon(IconName::LayoutDashboard)
                            .count(15),
                    )
                    .item(SidebarItem::new("later", "Later").icon(IconName::Clock).count(6)),
            )
            .footer(SidebarItem::new("settings", "Settings").icon(IconName::Settings)),
    )
}

/// The inbox, in the agent's groups.
fn inbox() -> Island {
    island("inbox", "Inbox", Some(Width::Dock))
        .child(heading("inbox-heading", "Inbox", Some(5)).end(tool("inbox-filter", IconName::ListFilter, "Filter")))
        .child(fake::triage(true))
}

/// Under the tabs: where the open item lives, as an editor shows a file's project and branch.
fn context_header() -> Div {
    let part = |id: &'static str, icon: AnyElement, text: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(icon)
            .child(Label::secondary(text).id(id))
    };
    div()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(Space::Lg)
        .px(Space::Lg)
        .py(Space::Sm)
        .child(part(
            "ctx-repo",
            SourceMark::new("ctx-mark", Source::GitLab).into_any_element(),
            "acme/infra",
        ))
        .child(part(
            "ctx-branch",
            Icon::new(IconName::GitBranch).into_any_element(),
            "update-1.3.x-files → 1.3.x",
        ))
        .child(part(
            "ctx-task",
            SourceMark::new("ctx-task-mark", Source::Jira).into_any_element(),
            "KEY-1288",
        ))
        .child(div().flex_1())
        .child(AgentStatus::new("ctx-agent", AgentState::NeedsYou, "Needs you"))
}

/// The chat: the open items as tabs, where it lives, the conversation.
fn chat(window: &mut Window, cx: &mut App) -> Island {
    island("chat", "Conversation", None)
        .child(fake::tabs())
        .child(context_header())
        .child(fake::conversation(window, cx))
}

/// The open item's details, on the right: what it is, then its merge box, checks, linked work and
/// facts, each a part that folds.
fn details() -> Island {
    island("details", "Details", Some(Width::ListPane)).child(
        column().gap(Space::Md).pb(Space::Md).child(fake::item_heading()).child(
            column()
                .gap(Space::Md)
                .px(Space::Md)
                .child(fake::merge())
                .child(fake::checks())
                .child(fake::linked())
                .child(fake::facts()),
        ),
    )
}

/// H: a rail of places, the inbox, the chat, the details.
fn with_rail(window: &mut Window, cx: &mut App) -> AnyElement {
    let chat = chat(window, cx);
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(rail())
            .child(inbox())
            .child(chat)
            .child(details()),
        cx,
    )
}

/// I: the workspace's sidebar, the inbox, the chat, the details.
fn with_sidebar(window: &mut Window, cx: &mut App) -> AnyElement {
    let chat = chat(window, cx);
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(sidebar())
            .child(inbox())
            .child(chat)
            .child(details()),
        cx,
    )
}
