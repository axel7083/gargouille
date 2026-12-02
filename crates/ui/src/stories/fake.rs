//! Fake data and the regions every mockup shares: items from GitHub, GitLab and Jira, each with
//! what the agent made of it; an item's conversation; its facts; a plan.

use gargouille_model::{ItemState, ItemType};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Window, div};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{
    AgentState, AgentStatus, Author, Brief, Button, ButtonVariant, CheckRow, CheckState, Collapsible, Composer,
    DescriptionList, DropdownMenu, IconName, InputState, ItemMark, ItemRow, Label, LinkedItem, Marker, Menu, MenuItem,
    Message, Questionnaire, RelativeTime, Segment, Source, SourceMark, StateTag, StatusBar, StepState, Tab, TabBar,
    TabVariant, Toolbar, Trace, TraceStep,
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

/// The open items, as tabs: each with its kind and its source's mark.
pub(super) fn tabs() -> TabBar {
    TabBar::new("tabs")
        .variant(TabVariant::Editor)
        .selected(0)
        .tab(
            Tab::new("acme/infra!88")
                .leading(|_, _| {
                    ItemMark::new(ItemType::MergeRequest, ItemState::Open, Source::GitLab).into_any_element()
                })
                .on_close("Close acme/infra!88", |_, _, _| {}),
        )
        .tab(
            Tab::new("KEY-1288")
                .leading(|_, _| ItemMark::new(ItemType::Ticket, ItemState::Open, Source::Jira).into_any_element())
                .on_close("Close KEY-1288", |_, _, _| {}),
        )
        .tab(
            Tab::new("acme/widget#42")
                .leading(|_, _| {
                    ItemMark::new(ItemType::PullRequest, ItemState::Open, Source::GitHub).into_any_element()
                })
                .on_close("Close acme/widget#42", |_, _, _| {}),
        )
        .trailing(tool("new-tab", IconName::Plus, "New tab"))
}

/// The heading of the open item: its mark, reference, title, state and what to do with it.
pub(super) fn item_heading() -> Div {
    column()
        .flex_shrink_0()
        .gap(Space::Xs)
        .px(Space::Lg)
        .pt(Space::Md)
        .pb(Space::Sm)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(ItemMark::new(ItemType::MergeRequest, ItemState::Open, Source::GitLab))
                .child(Label::secondary("acme/infra!88"))
                .child(StateTag::new("heading-state", ItemState::Open, "Open"))
                .child(AgentStatus::new("heading-agent", AgentState::NeedsYou, "Needs you"))
                .child(div().flex_1())
                .child(
                    Button::new("done", "Done")
                        .leading_icon(IconName::Check)
                        .size(ControlSize::Sm),
                )
                .child(
                    Button::new("review", "Review code")
                        .leading_icon(IconName::FileDiff)
                        .size(ControlSize::Sm),
                )
                .child(DropdownMenu::new(
                    tool("heading-more", IconName::Ellipsis, "More"),
                    item_menu,
                )),
        )
        .child(
            Label::new("Add the 1.3 release files")
                .typography(Typography::Lg)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(Label::secondary(
            "Ada Lovelace wants to merge 2 commits into 1.3.x · review requested 20 minutes ago",
        ))
}

/// The open item's conversation: what happened, the agent's brief and turns, its question, the
/// composer. The chat is the centre: the item's updates are markers in it.
pub(super) fn conversation(window: &mut Window, cx: &mut App) -> Div {
    let input = window.use_keyed_state("composer", cx, |window, cx| {
        InputState::new(window, cx).placeholder("Ask Claude about acme/infra!88")
    });
    column()
        .size_full()
        .child(
            column()
                .flex_1()
                .overflow_hidden()
                .gap(Space::Lg)
                .px(Space::Xl)
                .py(Space::Lg)
                .child(Marker::new("m-review", IconName::Eye, "Ada requested your review · 25 Nov"))
                .child(Marker::new("m-approved", IconName::Check, "You approved · 26 Nov"))
                .child(Marker::new("m-pushed", IconName::GitCommitHorizontal, "Ada pushed 1 commit; your approval was reset · 20m"))
                .child(
                    Brief::new("brief", "Claude", "Your approval was reset by a new commit")
                        .meta("brief · 20 minutes ago")
                        .summary("The commit moves the release tag to 0.14.2 and renames the build and sign tasks. Nothing else changed since you approved.")
                        .why("Why it is here: you approved it, and GitLab resets approvals on push.")
                        .action("Compare with my approval", false, |_, _, _| {})
                        .action("Approve again", true, |_, _, _| {})
                        .provenance("Only visible to you · written by claude/haiku")
                        .rating("Good brief", "Bad brief", |_, _, _| {}, |_, _, _| {}),
                )
                .child(Message::new("you", Author::You, "You").body(Label::new("Are the renamed tasks used anywhere else?")))
                .child(
                    Message::new("agent", Author::Agent, "Claude").body(
                        column()
                            .gap(Space::Md)
                            .child(
                                Trace::new("trace", "Worked for 38s · 4 steps")
                                    .open(true)
                                    .step(TraceStep::new("Searched acme/infra for build-image", StepState::Done).icon(IconName::Search))
                                    .step(TraceStep::new("Read acme/infra!103", StepState::Done))
                                    .step(TraceStep::new("Ran its pipeline's lint locally", StepState::Failed)),
                            )
                            .child(Label::new("Yes: acme/infra!103 still calls the old names, which is why its checks fail."))
                            .child(
                                Questionnaire::new("question", "Shall I fix acme/infra!103?")
                                    .choice("Push the fix to its branch", Some("It is your merge request."))
                                    .choice("Comment with the fix", Some("For Grace, its author, to apply."))
                                    .selected(Some(0))
                                    .next("Go", |_, _, _| {}),
                            ),
                    ),
                ),
        )
        .child(
            div().px(Space::Lg).pb(Space::Md).child(
                Composer::new("composer-box", &input, "Message to Claude", "Send").agent(DropdownMenu::new(
                    Button::new("agent", "Claude · Opus").variant(ButtonVariant::Ghost).size(ControlSize::Sm),
                    |_, _| Menu::new().item(MenuItem::new("Claude").checked(true)).item(MenuItem::new("Codex")),
                )),
            ),
        )
}

/// Linked work, grouped: what is open first, what is done after.
pub(super) fn linked() -> Div {
    column()
        .gap(Space::Xs)
        .child(
            Label::new("Linked")
                .typography(Typography::Sm)
                .font_weight(FontWeight::MEDIUM)
                .muted(true),
        )
        .child(
            LinkedItem::new(
                "l-1288",
                ItemMark::new(ItemType::Ticket, ItemState::Open, Source::Jira),
                "KEY-1288",
                "Release the extension for 1.3",
            )
            .relation("part of"),
        )
        .child(
            LinkedItem::new(
                "l-103",
                ItemMark::new(ItemType::MergeRequest, ItemState::Open, Source::GitLab),
                "acme/infra!103",
                "Update the pipeline references",
            )
            .relation("needs"),
        )
        .child(
            LinkedItem::new(
                "l-45",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, Source::GitHub),
                "acme/widget#45",
                "Backport the cache to 1.3",
            )
            .relation("with"),
        )
        .child(Collapsible::new("l-done", "Merged or closed").count(3))
}

/// The checks, each job's steps as a bar.
pub(super) fn checks() -> Div {
    column()
        .gap(Space::Xs)
        .child(
            div()
                .flex()
                .child(
                    Label::new("Checks · 1 running, 11 passed")
                        .typography(Typography::Sm)
                        .font_weight(FontWeight::MEDIUM)
                        .muted(true),
                )
                .child(div().flex_1())
                .child(Label::secondary("hide passed")),
        )
        .child(
            CheckRow::new("c-sign", CheckState::Pending, "sign")
                .detail("step 3 of 5 · 1m 10s of ~2m")
                .steps([
                    Segment::Passed,
                    Segment::Passed,
                    Segment::Running(0.6),
                    Segment::Waiting,
                    Segment::Waiting,
                ]),
        )
        .child(
            CheckRow::new("c-build", CheckState::Success, "build")
                .detail("4m 10s")
                .steps([Segment::Passed; 7]),
        )
        .child(
            CheckRow::new("c-lint", CheckState::Success, "lint")
                .detail("52s")
                .steps([Segment::Passed, Segment::Passed, Segment::Skipped, Segment::Passed]),
        )
}

/// The merge box: can it merge, and how.
pub(super) fn merge() -> Div {
    column()
        .gap(Space::Sm)
        .child(
            Label::new("Merge")
                .typography(Typography::Sm)
                .font_weight(FontWeight::MEDIUM)
                .muted(true),
        )
        .child(Label::new("Blocked: 1 approval needed (yours was reset)"))
        .child(
            div()
                .flex()
                .gap(Space::Sm)
                .child(
                    Button::new("merge", "Merge")
                        .variant(ButtonVariant::Primary)
                        .disabled(true)
                        .size(ControlSize::Sm),
                )
                .child(Button::new("auto-merge", "Merge when ready").size(ControlSize::Sm)),
        )
}

/// The facts of the item.
pub(super) fn facts() -> DescriptionList {
    DescriptionList::new("facts", "Details")
        .vertical(true)
        .item("Branch", "update-1.3.x-files → 1.3.x")
        .item("Changes", "+17 −17 in 5 files")
        .item("Reviewers", "You, Grace Hopper, Alan Turing")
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
