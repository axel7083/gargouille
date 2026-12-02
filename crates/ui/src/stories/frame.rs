//! Mockups, round 1: the frame of the window (#111).
//!
//! Every variant keeps what was chosen: the workspace's navigation (switcher and places), the
//! inbox sorted by the agent in groups that fold, the sources as filters of the list, the chat
//! at the centre, neutral tabs showing what each item is. They differ in where the item's details
//! go: a dock beside the chat, tabs of the item, or a strip over the chat.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Window, div, rems, size};

use super::Story;
use super::fake::{self, column, heading, tool};
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Width};
use crate::{
    CheckRow, CheckState, IconName, Island, Label, Menu, MenuItem, Segment, Sidebar, SidebarGroup, SidebarItem, Source,
    SourceMark, Tab, TabBar, TabVariant, Toggle, ToggleGroup, WorkspaceSwitcher,
};

/// A whole window, 1596 × 952 px at the base: a desktop screen.
fn window_size() -> gpui_kit::Size<gpui_kit::Rems> {
    size(rems(114.), rems(68.))
}

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Mockup",
            name: "frame-e-dock",
            size: window_size(),
            render: dock,
        },
        Story {
            component: "Mockup",
            name: "frame-f-item-tabs",
            size: window_size(),
            render: item_tabs,
        },
        Story {
            component: "Mockup",
            name: "frame-g-focus",
            size: window_size(),
            render: focus,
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

/// The workspace's navigation: its switcher, its places, its saved views. No tree of sources:
/// they filter the list.
fn navigation() -> Island {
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

/// The sources, as toggles filtering the list.
fn source_filters() -> Div {
    div().px(Space::Sm).pb(Space::Xs).flex().child(
        ToggleGroup::new("sources", "Sources")
            .outline(true)
            .child(
                Toggle::new("f-github", Source::GitHub.name())
                    .checked(true)
                    .size(ControlSize::Sm),
            )
            .child(
                Toggle::new("f-gitlab", Source::GitLab.name())
                    .checked(true)
                    .size(ControlSize::Sm),
            )
            .child(
                Toggle::new("f-jira", Source::Jira.name())
                    .checked(true)
                    .size(ControlSize::Sm),
            ),
    )
}

/// The inbox: its heading, the sources filtering it, the agent's groups.
fn inbox(width: Width) -> Island {
    island("inbox", "Inbox", Some(width))
        .child(heading("inbox-heading", "Inbox", Some(5)).end(tool("inbox-filter", IconName::ListFilter, "Filter")))
        .child(source_filters())
        .child(fake::triage(true))
}

/// E: a dock beside the chat. The item's details stay in sight while the conversation goes on.
fn dock(window: &mut Window, cx: &mut App) -> AnyElement {
    let chat = island("chat", "Conversation", None)
        .child(fake::tabs())
        .child(fake::item_heading())
        .child(fake::conversation(window, cx));
    let details = island("details", "Details", Some(Width::Dock)).child(
        column()
            .gap(Space::Lg)
            .p(Space::Md)
            .child(fake::merge())
            .child(fake::checks())
            .child(fake::linked())
            .child(fake::facts()),
    );
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(navigation())
            .child(inbox(Width::Dock))
            .child(chat)
            .child(details),
        cx,
    )
}

/// F: the item's details as its own tabs. The chat takes the whole width; Checks, Linked and
/// Files are a click away, each with a count.
fn item_tabs(window: &mut Window, cx: &mut App) -> AnyElement {
    let count = |n: &'static str| move |_: &mut Window, _: &mut App| Label::secondary(n).into_any_element();
    let views = TabBar::new("item-views")
        .variant(TabVariant::Underline)
        .tab(Tab::new("Conversation"))
        .tab(Tab::new("Checks").suffix(count("12")))
        .tab(Tab::new("Linked").suffix(count("6")))
        .tab(Tab::new("Files").suffix(count("5")));
    let chat = island("chat", "Conversation", None)
        .child(fake::tabs())
        .child(fake::item_heading())
        .child(div().px(Space::Lg).child(views))
        .child(fake::conversation(window, cx));
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(navigation())
            .child(inbox(Width::ListPane))
            .child(chat),
        cx,
    )
}

/// G: focus. A short list of what needs you; the item's state is a strip over the chat (merge,
/// checks, linked work), each opening its details in place.
fn focus(window: &mut Window, cx: &mut App) -> AnyElement {
    let border = gpui_kit::component::ActiveTheme::theme(cx).border;
    let linked = |id: &'static str, source: Source, text: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(SourceMark::new(id, source))
            .child(Label::secondary(text))
    };
    let strip = div()
        .flex_shrink_0()
        .mx(Space::Lg)
        .px(Space::Md)
        .py(Space::Sm)
        .flex()
        .items_center()
        .gap(Space::Lg)
        .border_1()
        .border_color(border)
        .rounded(Radius::Lg.get(cx))
        .child(Label::secondary("Merge blocked: your approval"))
        .child(div().w(rems(12.)).child(
            CheckRow::new("strip-checks", CheckState::Pending, "11 of 12 checks").steps([
                Segment::Passed,
                Segment::Passed,
                Segment::Passed,
                Segment::Running(0.6),
            ]),
        ))
        .child(linked("strip-jira", Source::Jira, "KEY-1288"))
        .child(linked("strip-gitlab", Source::GitLab, "needs !103"))
        .child(Label::secondary("+4 linked"));
    let chat = island("chat", "Conversation", None)
        .child(fake::tabs())
        .child(fake::item_heading())
        .child(strip)
        .child(fake::conversation(window, cx));
    let compact = island("inbox", "Inbox", Some(Width::Dock))
        .child(heading("inbox-heading", "Needs you", Some(5)))
        .child(
            column()
                .px(Space::Xs)
                .children(fake::rows(Some(fake::Group::NeedsYou), true)),
        );
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(navigation())
            .child(compact)
            .child(chat),
        cx,
    )
}
