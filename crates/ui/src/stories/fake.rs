//! Fake data and the regions every mockup shares: items from GitHub, GitLab and Jira, each with
//! what the agent made of it; an item's conversation; its facts; a plan.

use gargouille_model::agent::{Location, ToolCall, ToolContent, ToolKind, ToolStatus};
use gargouille_model::{ItemState, ItemType, SourceIdentity};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, FontWeight, Window, div};

use crate::samples;
use crate::tokens::Tone;
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{
    AgentState, AgentStatus, Author, Brief, Button, ButtonVariant, CheckRow, CheckState, ChecksStatus, Composer,
    ComposerState, Conversation, DescriptionList, DropdownMenu, GroupedList, IconName, InfoTip, ItemHeader, ItemMark,
    ItemRow, Label, LineStatus, ListGroup, ListOption, Markdown, Marker, Menu, MenuItem, MergeBox, Message,
    MessageScrollerState, Questionnaire, RelativeTime, Segment, SourceMark, StatusBar, TextLink, Trace, TraceLine,
};

/// The words of a composer's folded chips, as an app gives them.
pub(super) fn fold_labels() -> crate::ChipFoldLabels {
    crate::ChipFoldLabels {
        more: std::rc::Rc::new(|hidden| format!("+{hidden} more").into()),
        fewer: "Show fewer".into(),
    }
}

/// How the agent sorted an item.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Group {
    /// It needs the user.
    NeedsYou,
    /// Worth knowing, nothing to do.
    Fyi,
    /// Dismissed: by a rule, or nothing left to do.
    Dismissed,
}

/// One item of the fake inbox.
struct Fake {
    source: SourceIdentity,
    item_type: ItemType,
    state: ItemState,
    title: &'static str,
    reference: &'static str,
    brief: &'static str,
    time: &'static str,
    unread: bool,
    group: Group,
    author: &'static str,
    reason: (&'static str, Tone),
    checks: Option<(CheckState, u32)>,
    comments: u32,
}

const ITEMS: [Fake; 9] = [
    Fake {
        source: samples::GITHUB,
        item_type: ItemType::PullRequest,
        state: ItemState::Open,
        title: "Add a cache in front of the notifications reader",
        reference: "acme/widget#42",
        brief: "Ready for your review: checks green, one open question",
        time: "2h",
        unread: true,
        group: Group::NeedsYou,
        author: "Ada Lovelace",
        reason: ("review requested", Tone::Primary),
        checks: Some((CheckState::Success, 0)),
        comments: 3,
    },
    Fake {
        source: samples::GITLAB,
        item_type: ItemType::MergeRequest,
        state: ItemState::Open,
        title: "Add the 1.3 release files",
        reference: "acme/infra!88",
        brief: "Your approval was reset by a new commit",
        time: "20m",
        unread: true,
        group: Group::NeedsYou,
        author: "Grace Hopper",
        reason: ("re-review", Tone::Warning),
        checks: Some((CheckState::Pending, 0)),
        comments: 2,
    },
    Fake {
        source: samples::GITHUB,
        item_type: ItemType::Issue,
        state: ItemState::Open,
        title: "Crash on start when the keychain is locked",
        reference: "acme/widget#7",
        brief: "You are asked whether the fix goes to 1.3",
        time: "5h",
        unread: false,
        group: Group::NeedsYou,
        author: "Margaret Hamilton",
        reason: ("mentioned", Tone::Info),
        checks: None,
        comments: 4,
    },
    Fake {
        source: samples::JIRA,
        item_type: ItemType::Ticket,
        state: ItemState::Open,
        title: "Release the extension for the 1.3 stream",
        reference: "KEY-1288",
        brief: "Waits on acme/infra!88; the release notes are drafted",
        time: "1d",
        unread: false,
        group: Group::NeedsYou,
        author: "Grace Hopper",
        reason: ("assigned", Tone::Muted),
        checks: None,
        comments: 0,
    },
    Fake {
        source: samples::GITLAB,
        item_type: ItemType::MergeRequest,
        state: ItemState::Open,
        title: "Update the pipeline references",
        reference: "acme/infra!103",
        brief: "Checks failed on a renamed task; a fix is ready to push",
        time: "1d",
        unread: false,
        group: Group::NeedsYou,
        author: "Ada Lovelace",
        reason: ("CI failed", Tone::Danger),
        checks: Some((CheckState::Failure, 2)),
        comments: 1,
    },
    Fake {
        source: samples::GITHUB,
        item_type: ItemType::PullRequest,
        state: ItemState::Open,
        title: "Bump serde to 1.0.230",
        reference: "acme/widget#44",
        brief: "A dependency bump with green checks: dismissed by your rule",
        time: "3h",
        unread: false,
        group: Group::Dismissed,
        author: "dependabot",
        reason: ("review requested", Tone::Muted),
        checks: Some((CheckState::Success, 0)),
        comments: 0,
    },
    Fake {
        source: samples::GITHUB,
        item_type: ItemType::PullRequest,
        state: ItemState::Merged,
        title: "Bump the toolchain",
        reference: "acme/widget#38",
        brief: "Merged by Grace; nothing left for you",
        time: "5d",
        unread: false,
        group: Group::Dismissed,
        author: "Grace Hopper",
        reason: ("merged", Tone::Done),
        checks: Some((CheckState::Success, 0)),
        comments: 5,
    },
    Fake {
        source: samples::JIRA,
        item_type: ItemType::Ticket,
        state: ItemState::Open,
        title: "Investigate the e2e tests of the mirror",
        reference: "KEY-600",
        brief: "Moved to In progress by Grace; you are a watcher",
        time: "3d",
        unread: false,
        group: Group::Fyi,
        author: "Grace Hopper",
        reason: ("watching", Tone::Muted),
        checks: None,
        comments: 2,
    },
    Fake {
        source: samples::GITHUB,
        item_type: ItemType::Issue,
        state: ItemState::Open,
        title: "Support boards from GitHub Projects",
        reference: "acme/widget#31",
        brief: "Two new comments, no question for you",
        time: "4d",
        unread: false,
        group: Group::Fyi,
        author: "Katherine Johnson",
        reason: ("commented", Tone::Muted),
        checks: None,
        comments: 2,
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

/// How checks standing at `state` show on a row, `failed` of them failing.
pub(super) fn checks_status(id: impl Into<gpui_kit::ElementId>, state: CheckState, failed: u32) -> ChecksStatus {
    match state {
        CheckState::Failure => ChecksStatus::new(id, state, format!("{failed} checks failing")).count(failed),
        CheckState::Pending => ChecksStatus::new(id, state, "Checks running"),
        _ => ChecksStatus::new(id, state, "All checks passed"),
    }
}

/// "5 comments", "1 comment".
pub(super) fn comments_label(count: u32) -> String {
    if count == 1 {
        "1 comment".to_owned()
    } else {
        format!("{count} comments")
    }
}

/// The rows of the items the agent put in `group` added to `part`, the first one selected when
/// `select`.
fn group_rows(part: ListGroup, group: Group, select: bool) -> ListGroup {
    let items: Vec<usize> = ITEMS
        .iter()
        .enumerate()
        .filter(|(_, item)| item.group == group)
        .map(|(index, _)| index)
        .collect();
    part.rows(items.len(), move |at, _, _| {
        let index = items[at];
        let item = &ITEMS[index];
        ItemRow::new(("row", index), item.item_type, item.state, item.title)
            .source(item.source)
            .reference(item.reference)
            .brief(item.brief)
            .author(item.author, None)
            .reason(item.reason.0, item.reason.1)
            .when_some(item.checks, |row, (state, failed)| {
                row.checks(checks_status(("row-checks", index), state, failed))
            })
            .comments(item.comments, comments_label(item.comments))
            .time(RelativeTime::new(("row-time", index), item.time, "2 December 2026"))
            .unread(item.unread)
            .selected(select && index == 1)
            .muted(item.group == Group::Dismissed)
            .context_menu(item_menu)
    })
}

/// A group's rows in a story: a few, all made again by `make` as each shows.
pub(super) fn rows_of<R: ListOption + 'static>(part: ListGroup, make: impl Fn() -> Vec<R> + 'static) -> ListGroup {
    let count = make().len();
    part.rows(count, move |at, _, _| {
        make().into_iter().nth(at).expect("a row of the story")
    })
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

/// The list, grouped by what the agent decided: what needs you open, the rest folded.
pub(super) fn triage(select: bool) -> GroupedList {
    GroupedList::new("triage", "Inbox")
        .group(group_rows(
            ListGroup::new("needs-you", "Needs you").count(5).open(true),
            Group::NeedsYou,
            select,
        ))
        .group(group_rows(
            ListGroup::new("fyi", "For your information").count(2),
            Group::Fyi,
            false,
        ))
        .group(group_rows(
            ListGroup::new("dismissed", "Dismissed")
                .count(2)
                .after_count(|_, _| InfoTip::new("dismissed-info", "1 of them ruled out by your rules")),
            Group::Dismissed,
            false,
        ))
}

/// The heading of the open item: its mark, reference, title, state and what to do with it.
pub(super) fn item_heading() -> Div {
    column().flex_shrink_0().px(Space::Md).pt(Space::Md).child(
        ItemHeader::new(
            "heading",
            ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
            "acme/infra!88",
            "Add the 1.3 release files",
        )
        .on_reference(|_, _, _| {})
        .context_menu(item_menu)
        .tool(DropdownMenu::new(
            tool("heading-more", IconName::Ellipsis, "More"),
            item_menu,
        ))
        .byline(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(Space::Xs)
                .child(TextLink::new("heading-author", "Ada Lovelace").on_click(|_, _, _| {}))
                .child(Label::secondary("wants to merge 2 commits into"))
                .child(TextLink::new("heading-base", "1.3.x").mono(true).on_click(|_, _, _| {}))
                .child(Label::secondary("· review requested 20 minutes ago")),
        )
        .action(
            Button::new("done", "Done")
                .leading_icon(IconName::Check)
                .size(ControlSize::Sm),
        )
        .action(
            Button::new("review", "Review code")
                .leading_icon(IconName::FileDiff)
                .size(ControlSize::Sm),
        ),
    )
}

/// The open item's conversation: what happened, the agent's brief and turns, its question, the
/// composer. The chat is the centre: the item's updates are markers in it.
pub(super) fn conversation(window: &mut Window, cx: &mut App) -> Div {
    conversation_with(None, window, cx)
}

/// The conversation, with the session's background work on its composer.
pub(super) fn conversation_with(background: Option<crate::BackgroundTasks>, window: &mut Window, cx: &mut App) -> Div {
    super::live::install(cx);
    let home = super::live::key("acme/infra!88").into();
    let input = window.use_keyed_state("composer", cx, |window, cx| {
        ComposerState::new("Ask Claude about acme/infra!88", window, cx)
    });
    let rows = window.use_keyed_state("conversation-rows", cx, |_, cx| MessageScrollerState::new(ROWS, cx));
    column()
        .size_full()
        .child(div().flex_1().min_h_0().child(Conversation::new(
            "conversation",
            &rows,
            "Jump to latest",
            move |index, _, _| conversation_row(index, &home),
        )))
        .child(
            div()
                .w_full()
                .max_w(Width::Reading)
                .mx_auto()
                .px(Space::Lg)
                .pb(Space::Md)
                .flex()
                .flex_col()
                .gap(Space::Xs)
                .children(background)
                .child(
                    Composer::new("composer-box", &input, "Message to Claude", "Send", "Stop").agent(
                        DropdownMenu::new(
                            Button::new("agent", "Claude · Opus")
                                .variant(ButtonVariant::Ghost)
                                .size(ControlSize::Sm),
                            |_, _| {
                                Menu::new()
                                    .item(MenuItem::new("Claude").checked(true))
                                    .item(MenuItem::new("Codex"))
                            },
                        ),
                    ),
                ),
        )
}

/// How many rows [`conversation_row`] draws.
const ROWS: usize = 6;

/// A row of the open item's conversation.
fn conversation_row(index: usize, home: &gargouille_model::Container) -> AnyElement {
    let mut search = ToolCall {
        id: "search".into(),
        title: Some("Searched acme/infra for build-image".into()),
        kind: Some(ToolKind::Search),
        status: Some(ToolStatus::Completed),
        ..ToolCall::default()
    };
    search.locations = Some(vec![Location {
        path: "/ci/release.yml".into(),
        line: Some(12),
    }]);
    let lint = ToolCall {
        id: "lint".into(),
        title: Some("Ran its pipeline's lint locally".into()),
        kind: Some(ToolKind::Execute),
        status: Some(ToolStatus::Failed),
        raw_input: Some(r#"{"command":"gitlab-ci-local lint"}"#.into()),
        content: Some(vec![ToolContent::Text("`build-image`: no such task.".into())]),
        ..ToolCall::default()
    };
    match index {
        0 => Marker::new("m-review", IconName::Eye, "Ada requested your review").time("25 Nov").into_any_element(),
        1 => Marker::new("m-approved", IconName::Check, "You approved").time("26 Nov").into_any_element(),
        2 => Marker::new("m-pushed", IconName::GitCommitHorizontal, "Ada pushed 1 commit; your approval was reset")
            .time("20m")
            .into_any_element(),
        3 => Brief::new("brief", "Claude", "Your approval was reset by a new commit")
            .meta("brief · 20 minutes ago")
            .summary("The commit moves the release tag to 0.14.2 and renames the build and sign tasks. Nothing else changed since you approved.")
            .why("Why it is here: you approved it, and GitLab resets approvals on push.")
            .action("Compare with my approval", false, |_, _, _| {})
            .action("Approve again", true, |_, _, _| {})
            .provenance("Only visible to you · written by claude/haiku")
            .rating("Good brief", "Bad brief", |_, _, _| {}, |_, _, _| {})
            .into_any_element(),
        4 => Message::new("you", Author::You, "You")
            .time("12m")
            .body(Markdown::new("q", "Are the renamed tasks used anywhere else?"))
            .into_any_element(),
        _ => Message::new("agent", Author::Agent, "Claude")
            .time("11m")
            .body(
                Trace::new("trace", "Worked for 38s · 3 steps")
                    .default_open(true)
                    .line(TraceLine::tool_call("search", &search, Some(home)))
                    .line(TraceLine::new("fake-line-2", "Read acme/infra!103", LineStatus::Done).icon(IconName::FileText))
                    .line(TraceLine::tool_call("lint", &lint, Some(home))),
            )
            .body(
                Markdown::new(
                    "answer",
                    "Yes: !103 still calls `build-image` and `sign-image`, which is why its checks fail. \
                     The release it prepares is tracked in KEY-1288.",
                )
                .home(home.clone()),
            )
            .body(
                Questionnaire::new("question", "Shall I fix acme/infra!103?")
                    .choice("Push the fix to its branch", Some("It is your merge request."))
                    .choice("Comment with the fix", Some("For Grace, its author, to apply."))
                    .selected(Some(0))
                    .next("Go", |_, _, _| {}),
            )
            .into_any_element(),
    }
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
pub(super) fn merge() -> MergeBox {
    MergeBox::new("merge", CheckState::Failure, "Merging is blocked")
        .description("1 approval needed: yours was reset")
        .requirement(CheckState::Failure, "1 of 2 approvals")
        .requirement(CheckState::Pending, "Checks running: 1 of 12")
        .action(
            Button::new("merge-button", "Merge")
                .variant(ButtonVariant::Primary)
                .disabled(true)
                .size(ControlSize::Sm),
        )
        .action(Button::new("auto-merge", "Merge when ready").size(ControlSize::Sm))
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
    let source = |id: &'static str, source: SourceIdentity, text: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(SourceMark::new(id, source))
            .child(Label::secondary(text))
    };
    StatusBar::new("status", "Status")
        .start(source("sync-github", samples::GITHUB, "synced 1 min ago"))
        .start(source("sync-gitlab", samples::GITLAB, "synced"))
        .start(source("sync-jira", samples::JIRA, "synced"))
        .end(AgentStatus::new("status-needs", AgentState::NeedsYou, "2 need you"))
        .end(AgentStatus::new("status-working", AgentState::Working, "1 working"))
}
