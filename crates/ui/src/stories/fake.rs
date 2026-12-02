//! Fake data and the regions every mockup shares: items from GitHub, GitLab and Jira, each with
//! what the agent made of it; an item's conversation; its facts; a plan.

use gargouille_model::{ItemState, ItemType};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Window, div};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{
    AgentState, AgentStatus, Author, Avatar, AvatarGroup, Brief, Button, ButtonVariant, CheckRow, CheckState,
    Collapsible, Composer, ContextChip, DescriptionList, DropdownMenu, IconName, InputState, ItemRow, Label, Menu,
    MenuItem, Message, RelativeTime, Source, SourceMark, StateTag, StatusBar, Tab, TabBar, TabVariant, Toolbar,
};

/// How the agent sorted an item.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    /// It needs the user.
    NeedsYou,
    /// The agent handled it (dismissed by a rule, nothing left to do).
    Handled,
    /// Worth knowing, nothing to do.
    Fyi,
}

/// One item of the fake inbox.
struct Fake {
    source: Source,
    item_type: ItemType,
    state: ItemState,
    title: &'static str,
    reference: &'static str,
    brief: &'static str,
    time: &'static str,
    unread: bool,
    group: Group,
}

const ITEMS: [Fake; 9] = [
    Fake {
        source: Source::GitHub,
        item_type: ItemType::PullRequest,
        state: ItemState::Open,
        title: "Add a cache in front of the notifications reader",
        reference: "acme/widget#42",
        brief: "Ready for your review: checks green, one open question",
        time: "2h",
        unread: true,
        group: Group::NeedsYou,
    },
    Fake {
        source: Source::GitLab,
        item_type: ItemType::MergeRequest,
        state: ItemState::Open,
        title: "Add the 1.3 release files",
        reference: "acme/infra!88",
        brief: "Your approval was reset by a new commit",
        time: "20m",
        unread: true,
        group: Group::NeedsYou,
    },
    Fake {
        source: Source::GitHub,
        item_type: ItemType::Issue,
        state: ItemState::Open,
        title: "Crash on start when the keychain is locked",
        reference: "acme/widget#7",
        brief: "You are asked whether the fix goes to 1.3",
        time: "5h",
        unread: false,
        group: Group::NeedsYou,
    },
    Fake {
        source: Source::Jira,
        item_type: ItemType::Ticket,
        state: ItemState::Open,
        title: "Release the extension for the 1.3 stream",
        reference: "KEY-1288",
        brief: "Waits on acme/infra!88; the release notes are drafted",
        time: "1d",
        unread: false,
        group: Group::NeedsYou,
    },
    Fake {
        source: Source::GitLab,
        item_type: ItemType::MergeRequest,
        state: ItemState::Open,
        title: "Update the pipeline references",
        reference: "acme/infra!103",
        brief: "Checks failed on a renamed task; a fix is ready to push",
        time: "1d",
        unread: false,
        group: Group::NeedsYou,
    },
    Fake {
        source: Source::GitHub,
        item_type: ItemType::PullRequest,
        state: ItemState::Open,
        title: "Bump serde to 1.0.230",
        reference: "acme/widget#44",
        brief: "A dependency bump with green checks: dismissed by your rule",
        time: "3h",
        unread: false,
        group: Group::Handled,
    },
    Fake {
        source: Source::GitHub,
        item_type: ItemType::PullRequest,
        state: ItemState::Merged,
        title: "Bump the toolchain",
        reference: "acme/widget#38",
        brief: "Merged by Grace; nothing left for you",
        time: "5d",
        unread: false,
        group: Group::Handled,
    },
    Fake {
        source: Source::Jira,
        item_type: ItemType::Ticket,
        state: ItemState::Open,
        title: "Investigate the e2e tests of the mirror",
        reference: "KEY-600",
        brief: "Moved to In progress by Grace; you are a watcher",
        time: "3d",
        unread: false,
        group: Group::Fyi,
    },
    Fake {
        source: Source::GitHub,
        item_type: ItemType::Issue,
        state: ItemState::Open,
        title: "Support boards from GitHub Projects",
        reference: "acme/widget#31",
        brief: "Two new comments, no question for you",
        time: "4d",
        unread: false,
        group: Group::Fyi,
    },
];

/// The menu of an item, on its row and its tab.
pub(super) fn item_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Open").icon(IconName::ArrowRight))
        .item(MenuItem::new("Open in a new tab").icon(IconName::SquarePlus))
        .link("Open in browser", "https://github.com/acme/widget/pull/42")
        .item(MenuItem::new("Copy link").icon(IconName::Copy))
        .separator()
        .item(MenuItem::new("Ask the agent").icon(IconName::Sparkles))
        .submenu(
            "Later",
            Some(IconName::Clock),
            Menu::new()
                .item(MenuItem::new("Tomorrow"))
                .item(MenuItem::new("Next week")),
        )
        .item(MenuItem::new("Mark as done").icon(IconName::CircleCheck))
}

/// The rows of the items the agent put in `group`, the first one selected when `select`.
pub(super) fn rows(group: Option<Group>, select: bool) -> Vec<AnyElement> {
    rows_where(|item| group.is_none_or(|group| item.group == group), select)
}

/// The rows of the items from `reference_prefix` ("acme/infra"), the first one selected.
pub(super) fn rows_from(reference_prefix: &'static str) -> Vec<AnyElement> {
    rows_where(|item| item.reference.starts_with(reference_prefix), true)
}

fn rows_where(keep: impl Fn(&Fake) -> bool, select: bool) -> Vec<AnyElement> {
    ITEMS
        .iter()
        .enumerate()
        .filter(|(_, item)| keep(item))
        .map(|(index, item)| {
            ItemRow::new(("row", index), item.item_type, item.state, item.title)
                .source(item.source)
                .reference(item.reference)
                .brief(item.brief)
                .time(RelativeTime::new(("row-time", index), item.time, "2 December 2026"))
                .unread(item.unread)
                .selected(select && index == 1)
                .muted(item.group == Group::Handled)
                .context_menu(item_menu)
                .into_any_element()
        })
        .collect()
}

/// A ghost button of a toolbar.
pub(super) fn tool(id: &'static str, icon: IconName, label: &'static str) -> Button {
    Button::icon(id, icon, label)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
}

/// A column, filling its parent.
pub(super) fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}

/// The heading of an island: a title, a count, actions at the end.
pub(super) fn heading(id: &'static str, title: &'static str, count: Option<usize>) -> Toolbar {
    let toolbar = Toolbar::new(id, title).start(Label::new(title).font_weight(FontWeight::SEMIBOLD));
    match count {
        Some(count) => toolbar.start(Label::secondary(count.to_string())),
        None => toolbar,
    }
}

/// The list, grouped by what the agent decided: what needs you open, the rest folded.
pub(super) fn triage(select: bool) -> Div {
    column()
        .gap(Space::Xs)
        .px(Space::Xs)
        .child(
            Collapsible::new("needs-you", "Needs you")
                .count(5)
                .open(true)
                .content(column().children(rows(Some(Group::NeedsYou), select))),
        )
        .child(
            Collapsible::new("handled", "Handled by the agent")
                .count(2)
                .trailing(Label::secondary("rules: 1"))
                .content(column().children(rows(Some(Group::Handled), false))),
        )
        .child(
            Collapsible::new("fyi", "For your information")
                .count(2)
                .content(column().children(rows(Some(Group::Fyi), false))),
        )
}

/// The open items and tasks, as tabs: each with its source.
pub(super) fn tabs() -> TabBar {
    TabBar::new("tabs")
        .variant(TabVariant::Editor)
        .selected(0)
        .tab(
            Tab::new("acme/infra!88")
                .icon(IconName::GitPullRequest)
                .on_close("Close acme/infra!88", |_, _, _| {}),
        )
        .tab(
            Tab::new("KEY-1288 · release 1.3")
                .icon(IconName::ListChecks)
                .on_close("Close KEY-1288", |_, _, _| {}),
        )
        .trailing(tool("new-tab", IconName::Plus, "New tab"))
}

/// The selected item's conversation: the agent's brief first, then the turns, then the composer.
pub(super) fn conversation(window: &mut Window, cx: &mut App) -> Div {
    let input = window.use_keyed_state("composer", cx, |window, cx| {
        InputState::new(window, cx).placeholder("Ask Claude about this merge request")
    });
    column()
        .size_full()
        .child(
            column()
                .flex_1()
                .gap(Space::Lg)
                .p(Space::Lg)
                .child(
                    Brief::new("brief", "Claude", "Your approval was reset by a new commit")
                        .meta("brief · 20 minutes ago")
                        .summary("Ada pushed one commit after you approved: it moves the release tag to 0.14.2 and renames the build and sign tasks.")
                        .why("Why it is here: you approved it, and GitLab resets approvals on push.")
                        .action("Compare with my approval", false, |_, _, _| {})
                        .action("Approve again", true, |_, _, _| {}),
                )
                .child(Message::new("you", Author::You, "You").body(Label::new("Are the renamed tasks used anywhere else?")))
                .child(
                    Message::new("agent", Author::Agent, "Claude").body(
                        column()
                            .gap(Space::Sm)
                            .child(Label::new("Yes: acme/infra!103 still calls the old names, which is why its checks fail."))
                            .child(
                                div()
                                    .flex()
                                    .gap(Space::Sm)
                                    .child(Button::new("open-103", "Open acme/infra!103").size(ControlSize::Sm))
                                    .child(Button::new("fix-103", "Prepare a fix").size(ControlSize::Sm)),
                            ),
                    ),
                ),
        )
        .child(
            div().p(Space::Md).child(
                Composer::new("composer-box", &input, "Message to Claude", "Send")
                    .context(ContextChip::new("chip-88", "acme/infra!88").leading(SourceMark::new("chip-88-mark", Source::GitLab)))
                    .context(ContextChip::new("chip-1288", "KEY-1288").leading(SourceMark::new("chip-1288-mark", Source::Jira)))
                    .agent(DropdownMenu::new(
                        Button::new("agent", "Claude · Opus").variant(ButtonVariant::Ghost).size(ControlSize::Sm),
                        |_, _| Menu::new().item(MenuItem::new("Claude").checked(true)).item(MenuItem::new("Codex")),
                    )),
            ),
        )
}

/// The selected item itself: where it is, its state, checks, reviewers, facts.
pub(super) fn item_facts() -> Div {
    column()
        .size_full()
        .gap(Space::Md)
        .p(Space::Md)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(SourceMark::new("facts-source", Source::GitLab))
                .child(Label::secondary("acme/infra!88"))
                .child(StateTag::new("facts-state", ItemState::Open, "Open"))
                .child(div().flex_1())
                .child(DropdownMenu::new(
                    tool("facts-more", IconName::Ellipsis, "More"),
                    item_menu,
                )),
        )
        .child(
            Label::new("Add the 1.3 release files")
                .typography(Typography::Lg)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(Label::secondary("Ada Lovelace wants to merge 2 commits into 1.3.x"))
        .child(
            Collapsible::new("facts-checks", "Checks")
                .count(12)
                .open(true)
                .trailing(Label::secondary("all passed"))
                .content(
                    column()
                        .pl(Space::Xl)
                        .child(CheckRow::new("check-build", CheckState::Success, "build").detail("4m 10s"))
                        .child(CheckRow::new("check-sign", CheckState::Success, "sign").detail("1m 02s")),
                ),
        )
        .child(
            Collapsible::new("facts-reviews", "Reviewers")
                .count(3)
                .open(true)
                .content(
                    div().pl(Space::Xl).py(Space::Xs).child(
                        AvatarGroup::new("reviewers", "Reviewers")
                            .child(Avatar::new("r-ada", "Ada Lovelace"))
                            .child(Avatar::new("r-grace", "Grace Hopper"))
                            .child(Avatar::new("r-alan", "Alan Turing")),
                    ),
                ),
        )
        .child(
            DescriptionList::new("facts-list", "Details")
                .vertical(true)
                .item("Branch", "update-1.3.x-files → 1.3.x")
                .item("Changes", "+17 −17 in 5 files")
                .item("Linked", "KEY-1288"),
        )
}

/// One step of a plan: where it happens, what it is, who does it.
fn step(
    index: usize,
    source: Source,
    title: &'static str,
    detail: &'static str,
    state: Option<(AgentState, &'static str)>,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .p(Space::Sm)
        .child(Label::secondary(format!("{}", index + 1)).w(Space::Lg))
        .child(SourceMark::new(("step-mark", index), source))
        .child(
            column()
                .flex_1()
                .child(Label::new(title).font_weight(FontWeight::MEDIUM))
                .child(Label::secondary(detail)),
        )
        .children(state.map(|(state, label)| AgentStatus::new(("step-state", index), state, label)))
}

/// A task's plan: steps across the sources, each delegated or the user's.
pub(super) fn plan() -> Div {
    column()
        .gap(Space::Xs)
        .p(Space::Md)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(SourceMark::new("plan-mark", Source::Jira).size(ControlSize::Md))
                .child(
                    Label::new("KEY-1288 · Release the extension for 1.3")
                        .typography(Typography::Lg)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .child(Label::secondary(
            "A plan of 5 steps · revised by Claude 20 minutes ago · undo",
        ))
        .child(step(
            0,
            Source::GitHub,
            "Merge the fix upstream",
            "acme/widget#42 · merged",
            Some((AgentState::Done, "Done")),
        ))
        .child(step(
            1,
            Source::GitHub,
            "Backport it to 1.3",
            "acme/widget#45 · opened by Claude",
            Some((AgentState::Working, "Working")),
        ))
        .child(step(
            2,
            Source::GitLab,
            "Update the downstream references",
            "acme/infra!103 · checks failed",
            Some((AgentState::NeedsYou, "Needs you")),
        ))
        .child(step(
            3,
            Source::GitLab,
            "Approve the release files",
            "acme/infra!88 · approval reset",
            Some((AgentState::NeedsYou, "Needs you")),
        ))
        .child(step(
            4,
            Source::Jira,
            "Close the ticket with the release notes",
            "KEY-1288 · notes drafted",
            None,
        ))
}

/// The status bar: each source's sync, then what the agents are doing.
pub(super) fn status_bar() -> StatusBar {
    let source = |id: &'static str, source: Source, text: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(SourceMark::new(id, source))
            .child(Label::secondary(text))
    };
    StatusBar::new("status", "Status")
        .start(source("sync-github", Source::GitHub, "synced 1 min ago"))
        .start(source("sync-gitlab", Source::GitLab, "synced"))
        .start(source("sync-jira", Source::Jira, "synced"))
        .end(AgentStatus::new("status-needs", AgentState::NeedsYou, "2 need you"))
        .end(AgentStatus::new("status-working", AgentState::Working, "1 working"))
}
