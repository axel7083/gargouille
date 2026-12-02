//! Mockups, round 1: the frame of the window (#111). Four layouts on the Islands canvas, all
//! around the agent and the sources, on fake data.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Window, div, rems, size};

use super::Story;
use super::fake::{self, Group, column, heading, tool};
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};
use crate::{
    AgentState, AgentStatus, Avatar, Badge, Breadcrumb, Button, ButtonVariant, Card, IconName, Island, Label, Menu,
    MenuItem, Separator, Sidebar, SidebarGroup, SidebarItem, Source, SourceMark, WorkspaceSwitcher,
};

/// A whole window, 1288 × 798 px at the base: a laptop's screen.
fn window_size() -> gpui_kit::Size<gpui_kit::Rems> {
    size(rems(92.), rems(57.))
}

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Mockup",
            name: "frame-a-agent-desk",
            size: window_size(),
            render: agent_desk,
        },
        Story {
            component: "Mockup",
            name: "frame-b-sources",
            size: window_size(),
            render: sources_first,
        },
        Story {
            component: "Mockup",
            name: "frame-c-plans",
            size: window_size(),
            render: plans,
        },
        Story {
            component: "Mockup",
            name: "frame-d-mission-control",
            size: window_size(),
            render: mission_control,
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

/// A source's mark as an entry of the rail.
fn rail_source(id: &'static str, source: Source, cx: &App) -> Div {
    div()
        .size(ControlSize::Md.height())
        .flex()
        .items_center()
        .justify_center()
        .rounded(Radius::Md.get(cx))
        .child(SourceMark::new((id, 0usize), source).size(ControlSize::Md))
}

/// A rail of activities and sources, on the canvas.
fn rail(cx: &App) -> Div {
    let activity = |id: &'static str, icon: IconName, label: &'static str, selected: bool| {
        tool(id, icon, label).size(ControlSize::Md).selected(selected)
    };
    column()
        .w(Width::Rail)
        .flex_shrink_0()
        .items_center()
        .gap(Space::Xs)
        .py(Space::Xs)
        .child(Avatar::new("rail-workspace", "Work"))
        .child(div().h(Space::Xs))
        .child(Badge::count("rail-inbox-count", 5, "5 need you").child(activity(
            "rail-inbox",
            IconName::Inbox,
            "Needs you",
            true,
        )))
        .child(activity("rail-tasks", IconName::ListChecks, "Tasks", false))
        .child(Badge::dot("rail-agents-dot", "An agent needs you").child(activity(
            "rail-agents",
            IconName::Bot,
            "Agents",
            false,
        )))
        .child(div().w(Space::Xl).child(Separator::horizontal()))
        .child(rail_source("rail-github", Source::GitHub, cx))
        .child(rail_source("rail-gitlab", Source::GitLab, cx))
        .child(rail_source("rail-jira", Source::Jira, cx))
        .child(div().flex_1())
        .child(activity("rail-settings", IconName::Settings, "Settings", false))
}

/// A: the agent's desk, like an IDE. A rail of activities and sources; what needs you, sorted by
/// the agent; the conversation in the middle; the item beside it.
fn agent_desk(window: &mut Window, cx: &mut App) -> AnyElement {
    let list = island("list", "Needs you", Some(Width::ListPane))
        .child(heading("list-heading", "Inbox", None).end(tool("list-filter", IconName::ListFilter, "Filter")))
        .child(fake::triage(true));
    let center = island("conversation", "Conversation", None)
        .child(fake::tabs())
        .child(fake::conversation(window, cx));
    let facts = island("item", "Item", Some(Width::Dock)).child(fake::item_facts());
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(rail(cx))
            .child(list)
            .child(center)
            .child(facts),
        cx,
    )
}

/// The places of a workspace, then each source with what it holds.
fn navigation() -> Sidebar {
    let repository = |id: &'static str, label: &'static str, icon: IconName, count: usize, active: bool| {
        SidebarItem::new(id, label).icon(icon).count(count).active(active)
    };
    Sidebar::new("nav", "Navigation")
        .header(WorkspaceSwitcher::new("workspace", "Work", workspaces).detail("3 sources · 2 agents"))
        .group(
            SidebarGroup::untitled()
                .item(
                    SidebarItem::new("needs-you", "Needs you")
                        .icon(IconName::Inbox)
                        .count(5),
                )
                .item(SidebarItem::new("agents", "Agents").icon(IconName::Bot).count(2))
                .item(SidebarItem::new("tasks", "Tasks").icon(IconName::ListChecks).count(3)),
        )
        .group(
            SidebarGroup::new("GitHub")
                .mark(SourceMark::new("nav-github", Source::GitHub))
                .item(repository(
                    "gh-mine",
                    "My pull requests",
                    IconName::GitPullRequest,
                    3,
                    false,
                ))
                .item(repository("gh-widget", "acme/widget", IconName::FolderGit2, 6, false))
                .item(repository("gh-docs", "acme/docs", IconName::FolderGit2, 0, false)),
        )
        .group(
            SidebarGroup::new("GitLab")
                .mark(SourceMark::new("nav-gitlab", Source::GitLab))
                .item(repository("gl-todos", "To-dos", IconName::Inbox, 2, false))
                .item(repository("gl-infra", "acme/infra", IconName::FolderGit2, 2, true)),
        )
        .group(
            SidebarGroup::new("Jira")
                .mark(SourceMark::new("nav-jira", Source::Jira))
                .item(repository(
                    "jira-sprint",
                    "Sprint 12",
                    IconName::LayoutDashboard,
                    15,
                    false,
                ))
                .item(repository(
                    "jira-mine",
                    "Assigned to me",
                    IconName::CircleUser,
                    4,
                    false,
                )),
        )
        .footer(SidebarItem::new("settings", "Settings").icon(IconName::Settings))
}

/// B: sources first. Each source in the sidebar with what it holds; inside one, its items, with
/// the agent's brief on each; the conversation of the chosen one.
fn sources_first(window: &mut Window, cx: &mut App) -> AnyElement {
    let nav = island("navigation", "Navigation", Some(Width::Sidebar)).child(navigation());
    let list = island("list", "acme/infra", Some(Width::ListPane))
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .p(Space::Md)
                .child(SourceMark::new("list-source", Source::GitLab).size(ControlSize::Md))
                .child(
                    Breadcrumb::new("where", "Location")
                        .link("GitLab", |_, _, _| {})
                        .current("acme/infra"),
                ),
        )
        .child(column().px(Space::Xs).children(fake::rows_from("acme/infra")));
    let center = island("conversation", "Conversation", None)
        .child(fake::tabs())
        .child(fake::conversation(window, cx));
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(nav)
            .child(list)
            .child(center),
        cx,
    )
}

/// A task in the tasks list: its title, where its steps are, its progress, its agent.
fn task(
    id: &'static str,
    title: &'static str,
    sources: &[Source],
    progress: &'static str,
    state: Option<(AgentState, &'static str)>,
    selected: bool,
    cx: &App,
) -> Div {
    let theme_active = gpui_kit::component::ActiveTheme::theme(cx).list_active;
    column()
        .gap(Space::Xs)
        .p(Space::Sm)
        .rounded(Radius::Md.get(cx))
        .when(selected, |task| task.bg(theme_active))
        .child(Label::new(title).font_weight(FontWeight::MEDIUM))
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .children(
                    sources
                        .iter()
                        .enumerate()
                        .map(|(index, source)| SourceMark::new((id, index), *source)),
                )
                .child(Label::secondary(progress))
                .child(div().flex_1())
                .children(state.map(|(state, label)| AgentStatus::new((id, 99usize), state, label))),
        )
}

/// C: tasks and plans. A task is a plan of steps across GitHub, GitLab and Jira, each step
/// delegated to an agent or left to you; the conversation is the step's session.
fn plans(window: &mut Window, cx: &mut App) -> AnyElement {
    let tasks = island("tasks", "Tasks", Some(Width::Dock))
        .child(heading("tasks-heading", "Tasks", Some(3)).end(tool("new-task", IconName::Plus, "New task")))
        .child(
            column()
                .gap(Space::Xs)
                .px(Space::Xs)
                .child(task(
                    "task-release",
                    "Release the extension for 1.3",
                    &[Source::Jira, Source::GitHub, Source::GitLab],
                    "2 of 5",
                    Some((AgentState::NeedsYou, "Needs you")),
                    true,
                    cx,
                ))
                .child(task(
                    "task-keychain",
                    "Fix the keychain crash",
                    &[Source::GitHub],
                    "1 of 3",
                    Some((AgentState::Working, "Working")),
                    false,
                    cx,
                ))
                .child(task(
                    "task-mirror",
                    "Repair the mirror's e2e tests",
                    &[Source::Jira, Source::GitLab],
                    "0 of 4",
                    None,
                    false,
                    cx,
                )),
        );
    let center = island("plan", "Plan", None).child(fake::plan());
    let session = island("session", "Session", Some(Width::ListPane))
        .child(
            heading("session-heading", "Step 3 · Claude", None).end(AgentStatus::new(
                "session-state",
                AgentState::NeedsYou,
                "Needs you",
            )),
        )
        .child(fake::conversation(window, cx));
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(rail(cx))
            .child(tasks)
            .child(center)
            .child(session),
        cx,
    )
}

/// An agent's session, as a card of mission control.
fn session(
    id: &'static str,
    source: Source,
    reference: &'static str,
    state: AgentState,
    state_label: &'static str,
    last: &'static str,
    action: Option<&'static str>,
) -> Card {
    Card::new(id)
        .label(reference)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(SourceMark::new((id, 0usize), source))
                .child(Label::new(reference).font_weight(FontWeight::MEDIUM))
                .child(div().flex_1())
                .child(AgentStatus::new((id, 1usize), state, state_label)),
        )
        .child(Label::secondary(last))
        .children(action.map(|action| {
            div()
                .flex()
                .gap(Space::Sm)
                .child(
                    Button::new((id, 2usize), action)
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Sm),
                )
                .child(Button::new((id, 3usize), "Open").size(ControlSize::Sm))
        }))
}

/// D: mission control. The agents at work, as cards: what they work on, where, and what they
/// need; the inbox beside them.
fn mission_control(_: &mut Window, cx: &mut App) -> AnyElement {
    let inbox = island("inbox", "Needs you", Some(Width::ListPane))
        .child(heading("inbox-heading", "Needs you", Some(5)))
        .child(
            column()
                .px(Space::Xs)
                .children(fake::rows(Some(Group::NeedsYou), false)),
        );
    let grid = |cards: Vec<Card>| {
        div()
            .flex()
            .gap(Space::Md)
            .children(cards.into_iter().map(|card| div().flex_1().child(card)))
    };
    let agents = island("agents", "Agents", None)
        .child(
            heading("agents-heading", "Agents", Some(4)).end(
                Button::new("new-session", "New session")
                    .leading_icon(IconName::Plus)
                    .size(ControlSize::Sm),
            ),
        )
        .child(
            column()
                .gap(Space::Md)
                .p(Space::Md)
                .child(
                    Label::new("Needs you")
                        .typography(Typography::Sm)
                        .font_weight(FontWeight::MEDIUM)
                        .muted(true),
                )
                .child(grid(vec![
                    session(
                        "s-103",
                        Source::GitLab,
                        "acme/infra!103",
                        AgentState::NeedsYou,
                        "Needs you",
                        "A fix for the renamed tasks is ready: push it to the branch?",
                        Some("Review the fix"),
                    ),
                    session(
                        "s-88",
                        Source::GitLab,
                        "acme/infra!88",
                        AgentState::NeedsYou,
                        "Needs you",
                        "Your approval was reset: the change is the tag and two renames.",
                        Some("Approve again"),
                    ),
                ]))
                .child(
                    Label::new("Working")
                        .typography(Typography::Sm)
                        .font_weight(FontWeight::MEDIUM)
                        .muted(true),
                )
                .child(grid(vec![
                    session(
                        "s-45",
                        Source::GitHub,
                        "acme/widget#45",
                        AgentState::Working,
                        "Working",
                        "Backporting the cache to 1.3: tests running (3 of 5).",
                        None,
                    ),
                    session(
                        "s-1288",
                        Source::Jira,
                        "KEY-1288",
                        AgentState::Done,
                        "Ready",
                        "Release notes drafted from the merged pull requests.",
                        Some("Read the notes"),
                    ),
                ])),
        );
    frame(
        div()
            .size_full()
            .flex()
            .gap(Space::Xs)
            .child(rail(cx))
            .child(inbox)
            .child(agents),
        cx,
    )
}
