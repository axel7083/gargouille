//! Mockups, round 4 (#114): an item, in the details panel of frame H. A session about
//! acme/infra!88 lists its linked work at the top of the panel; the chosen one shows under it:
//! a GitHub pull request, a GitLab issue, a Jira ticket. Built from the catalogue only.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]
#![expect(
    clippy::too_many_lines,
    reason = "a mockup is a whole panel of fake data, read top to bottom"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Window, rems, size};

use super::Story;
use super::fake::{column, item_menu, tool};
use super::frame::{frame, inbox_list, item_chat};
use super::panel::{branch, check, editor, editor_with, forge_color, line, person, reviewer};
use crate::samples;
use crate::tokens::{ControlSize, Space};
use crate::{
    Avatar, AvatarGroup, Button, ButtonVariant, ChangeCounts, CheckState, Collapsible, Comment, DescriptionList,
    DropdownMenu, IconName, ItemGroup, ItemHeader, ItemMark, Label, LabelTag, LinkedItem, LinkedItems, Markdown, Menu,
    MenuItem, MergeBox, RelativeTime, ReviewState, Segment, TextLink, TimelineEvent,
};

fn window_size() -> gpui_kit::Size<gpui_kit::Rems> {
    size(rems(2560. / 14.), rems(1408. / 14.))
}

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "Mockup",
        name,
        size: window_size(),
        render,
    };
    vec![
        story("item-panel-pull-request", pull_request_frame),
        story("item-panel-gitlab-issue", gitlab_issue_frame),
        story("item-panel-jira-ticket", jira_ticket_frame),
        story("item-panel-issue-start", issue_start_frame),
    ]
}

/// Which linked item the panel shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    PullRequest,
    Issue,
    Ticket,
}

/// The work linked to the session: what is going on, then what is over, folded.
pub(super) fn linked(shown: Shown, cx: &App) -> LinkedItems {
    let danger = cx.theme().danger;
    let link = |id: &'static str, mark, reference: &'static str, relation: &'static str, title: &'static str| {
        let item = LinkedItem::new(id, mark, reference, title)
            .on_click(|_, _, _| {})
            .context_menu(item_menu);
        if relation.is_empty() {
            item
        } else {
            item.relation(relation)
        }
    };
    LinkedItems::new("linked", "Linked")
        .action(tool("linked-add", IconName::Plus, "Link an item"))
        .item(link(
            "l-88",
            ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
            "acme/infra!88",
            "",
            "Add the 1.3 release files",
        ))
        .item(
            link(
                "l-42",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
                "acme/widget#42",
                "needs",
                "Add a cache in front of the notifications reader",
            )
            .selected(shown == Shown::PullRequest)
            .action(Icon::new(IconName::CircleX).text_color(danger)),
        )
        .item(
            link(
                "l-57",
                ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITLAB),
                "acme/infra#57",
                "closes",
                "The 1.3 release files are missing",
            )
            .selected(shown == Shown::Issue),
        )
        .item(
            link(
                "l-1288",
                ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
                "KEY-1288",
                "part of",
                "Release the extension for the 1.3 stream",
            )
            .selected(shown == Shown::Ticket),
        )
        .done(
            "Merged or closed",
            [
                link(
                    "l-40",
                    ItemMark::new(ItemType::PullRequest, ItemState::Merged, samples::GITHUB),
                    "acme/widget#40",
                    "after",
                    "Read notifications in pages",
                ),
                link(
                    "l-7",
                    ItemMark::new(ItemType::Issue, ItemState::Closed, samples::GITHUB),
                    "acme/widget#7",
                    "",
                    "Notifications are read twice after a restart",
                ),
            ],
        )
}

/// The margin: the linked work at the top, the chosen item under it.
fn details(shown: Shown, body: Div, cx: &App) -> (AnyElement, AnyElement) {
    (
        column().px(Space::Xs).child(linked(shown, cx)).into_any_element(),
        body.into_any_element(),
    )
}

/// A section of the details: a part that folds, its count and what it holds in a few words.
fn section(id: &'static str, title: &'static str) -> Collapsible {
    Collapsible::new(id, title).open(true)
}

/// The tools of an item's header: open in the browser, its menu.
fn header_tools(header: ItemHeader, id: &'static str) -> ItemHeader {
    header
        .tool(tool(id, IconName::ExternalLink, "Open in browser"))
        .tool(DropdownMenu::new(
            tool("header-more", IconName::Ellipsis, "More"),
            item_menu,
        ))
}

pub(super) fn pull_request_body(window: &mut Window, cx: &mut App) -> Div {
    let state = editor_with("pr-editor", "acme/widget#42", "", window, cx);
    let home = super::live::key("acme/widget#42");
    column()
        .gap(Space::Lg)
        .child(header_tools(
            ItemHeader::new(
                "pr-header",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
                "acme/widget#42",
                "Add a cache in front of the notifications reader",
            )
            .on_reference(|_, _, _| {})
            .context_menu(item_menu)
            .byline(
                line()
                    .child(person("pr-author", "Ada Lovelace"))
                    .child(Label::secondary("wants to merge 3 commits into"))
                    .child(branch("pr-base", "main"))
                    .child(Label::secondary("from"))
                    .child(branch("pr-head", "cache-reader"))
                    .child(RelativeTime::new("pr-time", "· 2h", "4 December 2026, 10:12")),
            )
            .label_tag(LabelTag::new("pr-perf", "performance", forge_color(0.08)))
            .label_tag(LabelTag::new("pr-reader", "reader", forge_color(0.55)))
            .action(
                Button::new("pr-review", "Review code")
                    .leading_icon(IconName::FileDiff)
                    .size(ControlSize::Sm),
            )
            .action(
                Button::new("pr-ask", "Ask Claude why it fails")
                    .leading_icon(IconName::Sparkles)
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm),
            ),
            "pr-open",
        ))
        .child(
            section("pr-description", "Description").content(
                Markdown::new(
                    "pr-text",
                    "Reading the notifications of a large inbox fetched every page on each round: \
                     about 4 s for 600 items.\n\n\
                     This keeps a cache per account, filled on the first read and **dropped on each sync \
                     round**, so a round reads each page once.\n\n\
                     - `Cache::get_or` around `fetch`\n\
                     - dropped in `sync::round`\n\
                     - fixes #7 (notifications read twice after a restart)\n\n\
                     Measured on 600 items: 4.1 s → 0.6 s.",
                )
                .home(home.clone()),
            ),
        )
        .child(
            MergeBox::new("pr-merge", CheckState::Failure, "Merging is blocked")
                .description("Alan asked for changes; a required check failed")
                .requirement(CheckState::Failure, "Changes requested by Alan Turing")
                .requirement(CheckState::Failure, "1 required check failed, 1 running")
                .requirement(CheckState::Success, "No conflicts with main")
                .action(
                    Button::new("pr-merge-button", "Squash and merge")
                        .variant(ButtonVariant::Primary)
                        .disabled(true)
                        .size(ControlSize::Sm),
                )
                .action(Button::new("pr-auto-merge", "Merge when ready").size(ControlSize::Sm)),
        )
        .child(
            section("pr-checks", "Checks")
                .count(12)
                .description("1 failed · 1 running · 10 passed")
                .trailing(tool("pr-rerun", IconName::Repeat, "Run the failed ones again"))
                .content(
                    column()
                        .gap(Space::Xxs)
                        .child(
                            check(
                                "pr-c-test",
                                CheckState::Failure,
                                "test (windows-2025)",
                                "failed at Run tests · 6m 03s",
                            )
                            .steps([
                                Segment::Passed,
                                Segment::Passed,
                                Segment::Skipped,
                                Segment::Failed,
                                Segment::Waiting,
                            ]),
                        )
                        .child(
                            check("pr-c-visual", CheckState::Pending, "visual", "~1m 40s left").steps([
                                Segment::Passed,
                                Segment::Passed,
                                Segment::Passed,
                                Segment::Running(0.55),
                                Segment::Waiting,
                                Segment::Waiting,
                            ]),
                        )
                        .child(
                            Collapsible::new("pr-c-passed", "Passed").count(10).content(
                                column()
                                    .child(check("pr-c-lint", CheckState::Success, "lint", "1m 52s"))
                                    .child(check("pr-c-build", CheckState::Success, "build", "4m 10s")),
                            ),
                        ),
                ),
        )
        .child(
            section("pr-reviews", "Reviews")
                .count(3)
                .description("1 of 2 approvals")
                .trailing(tool("pr-request", IconName::Plus, "Request a review"))
                .content(
                    ItemGroup::new("pr-reviewers", "Reviewers")
                        .item(
                            reviewer(
                                "pr-r-alan",
                                "Alan Turing",
                                ReviewState::ChangesRequested,
                                "changes requested",
                            )
                            .note("code owner"),
                        )
                        .item(reviewer(
                            "pr-r-grace",
                            "Grace Hopper",
                            ReviewState::Approved,
                            "approved",
                        ))
                        .item(reviewer("pr-r-you", "You", ReviewState::Pending, "requested")),
                ),
        )
        .child(
            section("pr-details", "Details").content(
                DescriptionList::new("pr-facts", "Details")
                    .entry("Changes", changes())
                    .entry(
                        "Assignee",
                        line()
                            .gap_x(Space::Sm)
                            .child(Avatar::new("pr-f-avatar", "Ada Lovelace").size(ControlSize::Sm))
                            .child(person("pr-f-assignee", "Ada Lovelace")),
                    )
                    .entry(
                        "Milestone",
                        TextLink::new("pr-f-milestone", "1.3").on_click(|_, _, _| {}),
                    )
                    .entry(
                        "Participants",
                        AvatarGroup::new("pr-f-people", "Participants")
                            .child(Avatar::new("pr-p1", "Ada Lovelace"))
                            .child(Avatar::new("pr-p2", "Grace Hopper"))
                            .child(Avatar::new("pr-p3", "Alan Turing")),
                    ),
            ),
        )
        .child(
            section("pr-discussion", "Discussion")
                .count(4)
                .description("1 unresolved")
                .content(
                    column()
                        .gap(Space::Md)
                        .pt(Space::Xs)
                        .child(
                            Comment::new("pr-alan", "Alan Turing")
                                .size(ControlSize::Sm)
                                .role("Code owner")
                                .time(RelativeTime::new("pr-alan-time", "1d", "3 December 2026, 09:40"))
                                .action(tool("pr-alan-reply", IconName::Reply, "Reply"))
                                .body(
                                    Markdown::new(
                                        "pr-alan-body",
                                        "The cache must be dropped on each sync round, or #40's pages go stale.",
                                    )
                                    .home(home.clone()),
                                ),
                        )
                        .child(
                            TimelineEvent::new(
                                "pr-push",
                                IconName::GitCommitHorizontal,
                                "Ada Lovelace",
                                "pushed 2 commits",
                            )
                            .size(ControlSize::Sm)
                            .time(RelativeTime::new(
                                "pr-push-time",
                                "20h",
                                "3 December 2026, 18:26",
                            )),
                        )
                        .child(
                            Comment::new("pr-ada", "Ada Lovelace")
                                .size(ControlSize::Sm)
                                .time(RelativeTime::new("pr-ada-time", "20h", "3 December 2026, 18:30"))
                                .body(
                                    Markdown::new(
                                        "pr-ada-body",
                                        "Done: it is **dropped on every sync round**, and it fixes #7.",
                                    )
                                    .home(home),
                                ),
                        )
                        .child(editor("pr-comment", &state)),
                ),
        )
}

fn pull_request_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let chat = item_chat(window, cx);
    let body = pull_request_body(window, cx);
    frame(
        "inbox",
        Some(inbox_list(false).into_any_element()),
        chat,
        Some(details(Shown::PullRequest, body, cx)),
    )
}

/// Lines added and removed, in their colours, and in how many files.
fn changes() -> ChangeCounts {
    ChangeCounts::new("changes", 212, 18)
        .label("212 additions, 18 deletions, in 7 files")
        .files("in 7 files")
}

pub(super) fn issue_body(window: &mut Window, cx: &mut App) -> Div {
    let state = editor_with("issue-editor", "acme/infra!88", "", window, cx);
    let home = super::live::key("acme/infra!88");
    column()
        .gap(Space::Lg)
        .child(header_tools(
            ItemHeader::new(
                "issue-header",
                ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITLAB),
                "acme/infra#57",
                "The 1.3 release files are missing",
            )
            .on_reference(|_, _, _| {})
            .context_menu(item_menu)
            .byline(
                line()
                    .child(Label::secondary("Opened by"))
                    .child(person("issue-author", "Grace Hopper"))
                    .child(RelativeTime::new(
                        "issue-time",
                        "· 3 days ago",
                        "1 December 2026, 11:02",
                    )),
            )
            .label_tag(LabelTag::new("issue-release", "release", forge_color(0.75)))
            .label_tag(LabelTag::new("issue-13", "1.3", forge_color(0.33)))
            .action(Button::new("issue-assign", "Assign to me").size(ControlSize::Sm))
            .action(
                Button::new("issue-close", "Close with acme/infra!88")
                    .leading_icon(IconName::CircleCheck)
                    .size(ControlSize::Sm),
            ),
            "issue-open",
        ))
        .child(
            section("issue-description", "Description").content(
                Markdown::new(
                    "issue-text",
                    "The 1.3 stream has no release files: the pipeline cannot build its images.\n\n\
                     - add `release.yml` for 1.3\n- pin the base image\n- update the references, as !103 does for 1.2",
                )
                .home(home.clone()),
            ),
        )
        .child(
            section("issue-details", "Details").content(
                DescriptionList::new("issue-facts", "Details")
                    .entry(
                        "Assignee",
                        line()
                            .gap_x(Space::Sm)
                            .child(Avatar::new("issue-f-avatar", "Ada Lovelace").size(ControlSize::Sm))
                            .child(person("issue-f-assignee", "Ada Lovelace")),
                    )
                    .entry(
                        "Milestone",
                        TextLink::new("issue-f-milestone", "1.3").on_click(|_, _, _| {}),
                    )
                    .item("Weight", "3")
                    .entry("Due", RelativeTime::new("issue-f-due", "in 6 days", "10 December 2026"))
                    .entry(
                        "Development",
                        line()
                            .gap_x(Space::Sm)
                            .child(ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB))
                            .child(TextLink::new("issue-f-mr", "acme/infra!88").on_click(|_, _, _| {})),
                    ),
            ),
        )
        .child(
            section("issue-discussion", "Discussion").count(3).content(
                column()
                    .gap(Space::Md)
                    .pt(Space::Xs)
                    .child(
                        TimelineEvent::new("issue-label", IconName::Ticket, "Grace Hopper", "added the 1.3 label")
                            .size(ControlSize::Sm)
                            .time(RelativeTime::new("issue-label-time", "3d", "1 December 2026, 11:03")),
                    )
                    .child(
                        Comment::new("issue-grace", "Grace Hopper")
                            .size(ControlSize::Sm)
                            .role("Maintainer")
                            .time(RelativeTime::new("issue-grace-time", "2d", "2 December 2026, 15:20"))
                            .action(tool("issue-grace-reply", IconName::Reply, "Reply"))
                            .body(
                                Markdown::new(
                                    "issue-grace-body",
                                    "!88 covers it once the references are updated. Tracked in KEY-1288.",
                                )
                                .home(home.clone()),
                            ),
                    )
                    .child(
                        TimelineEvent::new("issue-mentioned", IconName::Link, "Ada Lovelace", "mentioned it in !88")
                            .size(ControlSize::Sm)
                            .time(RelativeTime::new(
                                "issue-mentioned-time",
                                "20m",
                                "4 December 2026, 11:40",
                            )),
                    )
                    .child(editor("issue-comment", &state)),
            ),
        )
}

fn gitlab_issue_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let chat = item_chat(window, cx);
    let body = issue_body(window, cx);
    frame(
        "inbox",
        Some(inbox_list(false).into_any_element()),
        chat,
        Some(details(Shown::Issue, body, cx)),
    )
}

fn jira_ticket_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let chat = item_chat(window, cx);
    let state = editor_with("ticket-editor", "KEY-1288", "", window, cx);
    let home = super::live::key("KEY-1288");
    let transitions = |_: &mut Window, _: &mut App| {
        Menu::new()
            .item(MenuItem::new("In progress").checked(true))
            .item(MenuItem::new("In review"))
            .item(MenuItem::new("Done"))
    };
    let body = column()
        .gap(Space::Lg)
        .child(header_tools(
            ItemHeader::new(
                "ticket-header",
                ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA).label("ticket-state", "In progress ticket"),
                "KEY-1288",
                "Release the extension for the 1.3 stream",
            )
            .on_reference(|_, _, _| {})
            .context_menu(item_menu)
            .byline(
                line()
                    .child(Label::secondary("Story in"))
                    .child(TextLink::new("ticket-epic", "KEY-1200 · 1.3 stream").on_click(|_, _, _| {}))
                    .child(Label::secondary("· reported by"))
                    .child(person("ticket-reporter", "Grace Hopper")),
            )
            .action(DropdownMenu::new(
                Button::new("ticket-transition", "Move to").size(ControlSize::Sm),
                transitions,
            ))
            .action(
                Button::new("ticket-notes", "Review the drafted notes")
                    .leading_icon(IconName::Sparkles)
                    .size(ControlSize::Sm),
            ),
            "ticket-open",
        ))
        .child(
            section("ticket-details", "Details").content(
                DescriptionList::new("ticket-facts", "Details")
                    // Its workflow status, which its mark's colour can't tell apart ("To do" and
                    // "In progress" are both open).
                    .item("Status", "In progress")
                    .entry(
                        "Assignee",
                        line()
                            .gap_x(Space::Sm)
                            .child(Avatar::new("ticket-f-avatar", "You").size(ControlSize::Sm))
                            .child(person("ticket-f-assignee", "You")),
                    )
                    .entry(
                        "Reporter",
                        line()
                            .gap_x(Space::Sm)
                            .child(Avatar::new("ticket-f-rep-avatar", "Grace Hopper").size(ControlSize::Sm))
                            .child(person("ticket-f-reporter", "Grace Hopper")),
                    )
                    .entry(
                        "Sprint",
                        line()
                            .child(TextLink::new("ticket-f-sprint", "Sprint 12").on_click(|_, _, _| {}))
                            .child(Label::secondary("· 6 days left")),
                    )
                    .entry("Fix version", TextLink::new("ticket-f-version", "1.3.0").on_click(|_, _, _| {}))
                    .item("Priority", "Major")
                    .item("Story points", "5")
                    .entry(
                        "Components",
                        line()
                            .gap(Space::Xs)
                            .child(LabelTag::new("ticket-f-ext", "extension", forge_color(0.6)))
                            .child(LabelTag::new("ticket-f-rel", "release", forge_color(0.75))),
                    ),
            ),
        )
        .child(
            section("ticket-description", "Description").content(
                Markdown::new(
                    "ticket-text",
                    "Ship the extension for 1.3: the release files in acme/infra!88, the notes, then the announcement.\n\n\
                     Waits on acme/infra!88, and on acme/widget#42 for the reader's cache.",
                )
                .home(home.clone()),
            ),
        )
        .child(
            section("ticket-discussion", "Comments")
                .count(2)
                .content(
                    column()
                        .gap(Space::Md)
                        .pt(Space::Xs)
                        .child(
                            Comment::new("ticket-grace", "Grace Hopper")
                                .size(ControlSize::Sm)
                                .time(RelativeTime::new("ticket-grace-time", "1d", "3 December 2026, 16:05"))
                                .action(tool("ticket-grace-reply", IconName::Reply, "Reply"))
                                .body(
                                    Markdown::new(
                                        "ticket-grace-body",
                                        "Can we cut it Monday? The notes need a line on the cache.",
                                    )
                                    .home(home.clone()),
                                ),
                        )
                        .child(
                            Comment::new("ticket-claude", "Claude")
                                .size(ControlSize::Sm)
                                .role("Agent, for you")
                                .time(RelativeTime::new("ticket-claude-time", "1h", "4 December 2026, 10:58"))
                                .body(
                                    Markdown::new(
                                        "ticket-claude-body",
                                        "Release notes drafted, with the cache of acme/widget#42. Waiting on acme/infra!88.",
                                    )
                                    .home(home),
                                ),
                        )
                        .child(editor("ticket-comment", &state)),
                ),
        );
    frame(
        "inbox",
        Some(inbox_list(false).into_any_element()),
        chat,
        Some(details(Shown::Ticket, body, cx)),
    )
}

/// An issue opened from the inbox, no conversation yet: laid out as its session will be, the
/// issue already in the margin, where it stays; the composer waits in the middle of the reading
/// column, what Claude reads above it, a few things to ask under it.
fn issue_start_frame(window: &mut Window, cx: &mut App) -> AnyElement {
    let body = issue_body(window, cx);
    let input = window.use_keyed_state("issue-start-composer", cx, |window, cx| {
        crate::ComposerState::new("Ask Claude about acme/infra#57", window, cx)
    });
    let chip = |id: &'static str, mark: ItemMark, reference: &'static str| {
        crate::ContextChip::new(id, reference)
            .leading(mark)
            .on_remove(format!("Leave out {reference}"), |_, _, _| {})
    };
    let suggestion = |id: &'static str, text: &'static str| {
        Button::new(id, text)
            .leading_icon(IconName::Sparkles)
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
    };
    let start = crate::ConversationStart::new(
        "start",
        "Start a conversation about acme/infra#57",
        crate::Composer::new("start-box", &input, "Message to Claude", "Send", "Stop"),
    )
    .settings_label("Session settings")
    .setting(
        crate::SessionSetting::new("start-agent", "Agent", IconName::Bot, "Claude · Opus")
            .menu(|_, _| Menu::new().item(MenuItem::new("Claude").checked(true))),
    )
    .context_label("Claude reads")
    .context(chip(
        "start-57",
        ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITLAB),
        "acme/infra#57",
    ))
    .context(chip(
        "start-88",
        ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
        "acme/infra!88",
    ))
    .context(chip(
        "start-1288",
        ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
        "KEY-1288",
    ))
    .suggestion(suggestion("start-why", "Find why the files are missing"))
    .suggestion(suggestion("start-draft", "Draft the release files"))
    .suggestion(suggestion("start-sum", "Sum up the discussion"));
    let tabs = crate::TabBar::new("tabs", "Open items")
        .variant(crate::TabVariant::Editor)
        .selected(1)
        .tab(
            crate::Tab::new("acme/infra!88")
                .leading(|_, _| {
                    ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB).into_any_element()
                })
                .on_close("Close acme/infra!88", |_, _, _| {}),
        )
        .tab(
            crate::Tab::new("acme/infra#57")
                .leading(|_, _| ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITLAB).into_any_element())
                .on_close("Close acme/infra#57", |_, _, _| {}),
        )
        .tab(
            crate::Tab::new("Cache for the reader")
                .icon(IconName::Bot)
                .on_close("Close the session", |_, _, _| {}),
        )
        .trailing(tool("new-tab", IconName::Plus, "New tab"));
    let head = super::frame::chat_head(
        tabs,
        super::frame::context(
            vec![(
                crate::SourceMark::new("ctx-mark", samples::GITLAB).into_any_element(),
                "acme/infra",
            )],
            None,
        ),
        cx,
    );
    let linked = LinkedItems::new("issue-linked", "Linked")
        .action(tool("issue-link-add", IconName::Plus, "Link an item"))
        .item(
            LinkedItem::new(
                "il-88",
                ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
                "acme/infra!88",
                "Add the 1.3 release files",
            )
            .relation("closed by")
            .on_click(|_, _, _| {})
            .context_menu(item_menu),
        )
        .item(
            LinkedItem::new(
                "il-1288",
                ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA),
                "KEY-1288",
                "Release the extension for the 1.3 stream",
            )
            .relation("part of")
            .on_click(|_, _, _| {})
            .context_menu(item_menu),
        );
    frame(
        "inbox",
        Some(inbox_list(false).into_any_element()),
        crate::Document::new("issue", "acme/infra#57")
            .head(head)
            .child(start.pb(Space::Xl)),
        Some((
            column().px(Space::Xs).child(linked).into_any_element(),
            body.into_any_element(),
        )),
    )
}
