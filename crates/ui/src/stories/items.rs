//! Stories of Gargouille's own components.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Hsla, Window, div, rems, size};

use super::Story;
use crate::samples;
use crate::tokens::{ControlSize, Space, Width};
use crate::{
    AgentState, AgentStatus, Author, Brief, Card, CheckRow, CheckState, Comment, Composer, ContextChip, IconName,
    InputState, ItemCard, ItemIcon, ItemMark, ItemRef, ItemRow, Label, LabelTag, LinkedItem, Marker, Menu, MenuItem,
    Message, Questionnaire, RelativeTime, Segment, SessionRow, SourceMark, StateTag, StepState, TimelineEvent, Trace,
    TraceStep, WorkspaceSwitcher,
};

pub(super) fn stories() -> Vec<Story> {
    let mut stories = item_stories();
    stories.extend(agent_stories());
    stories
}

/// The items and their facts.
fn item_stories() -> Vec<Story> {
    vec![
        Story {
            component: "ItemRef",
            name: "item-refs",
            size: size(rems(36.), rems(5.)),
            render: item_refs,
        },
        Story {
            component: "ItemCard",
            name: "item-cards",
            size: size(rems(26.), rems(17.)),
            render: item_cards,
        },
        Story {
            component: "ItemIcon",
            name: "item-icons",
            size: size(rems(20.), rems(2.5)),
            render: item_icons,
        },
        Story {
            component: "StateTag",
            name: "state-tags",
            size: size(rems(30.), rems(2.5)),
            render: state_tags,
        },
        Story {
            component: "LabelTag",
            name: "label-tags",
            size: size(rems(30.), rems(2.5)),
            render: label_tags,
        },
        Story {
            component: "RelativeTime",
            name: "relative-time",
            size: size(rems(12.), rems(2.5)),
            render: relative_time,
        },
        Story {
            component: "ItemRow",
            name: "item-rows",
            size: size(rems(32.), rems(15.)),
            render: item_rows,
        },
        Story {
            component: "CheckRow",
            name: "check-rows",
            size: size(rems(30.), rems(12.)),
            render: check_rows,
        },
        Story {
            component: "Comment",
            name: "comment",
            size: size(rems(36.), rems(7.)),
            render: comment,
        },
        Story {
            component: "TimelineEvent",
            name: "timeline-events",
            size: size(rems(36.), rems(6.)),
            render: timeline_events,
        },
        Story {
            component: "WorkspaceSwitcher",
            name: "workspace-switcher",
            size: size(rems(18.), rems(4.)),
            render: workspace_switcher,
        },
    ]
}

/// Sources, the agent and the conversation.
fn agent_stories() -> Vec<Story> {
    vec![
        Story {
            component: "SourceMark",
            name: "source-marks",
            size: size(rems(20.), rems(3.5)),
            render: source_marks,
        },
        Story {
            component: "SessionRow",
            name: "session-rows",
            size: size(rems(32.), rems(14.)),
            render: session_rows,
        },
        Story {
            component: "AgentStatus",
            name: "agent-statuses",
            size: size(rems(30.), rems(2.5)),
            render: agent_statuses,
        },
        Story {
            component: "Brief",
            name: "brief",
            size: size(rems(36.), rems(15.5)),
            render: brief,
        },
        Story {
            component: "Message",
            name: "messages",
            size: size(rems(36.), rems(11.)),
            render: messages,
        },
        Story {
            component: "Composer",
            name: "composer",
            size: size(rems(36.), rems(9.)),
            render: composer,
        },
        Story {
            component: "ContextChip",
            name: "context-chips",
            size: size(rems(30.), rems(2.5)),
            render: context_chips,
        },
        Story {
            component: "ItemMark",
            name: "item-marks",
            size: size(rems(16.), rems(2.5)),
            render: item_marks,
        },
        Story {
            component: "LinkedItem",
            name: "linked-items",
            size: size(rems(32.), rems(8.)),
            render: linked_items,
        },
        Story {
            component: "Trace",
            name: "trace",
            size: size(rems(36.), rems(14.)),
            render: trace,
        },
        Story {
            component: "Marker",
            name: "markers",
            size: size(rems(36.), rems(8.)),
            render: markers,
        },
        Story {
            component: "Questionnaire",
            name: "questionnaire",
            size: size(rems(36.), rems(27.)),
            render: questionnaire,
        },
        Story {
            component: "Card",
            name: "card",
            size: size(rems(24.), rems(8.5)),
            render: card,
        },
    ]
}

fn item_icons(_: &mut Window, _: &mut App) -> AnyElement {
    let icons = [
        (ItemType::PullRequest, ItemState::Open),
        (ItemType::PullRequest, ItemState::Draft),
        (ItemType::PullRequest, ItemState::Merged),
        (ItemType::PullRequest, ItemState::Closed),
        (ItemType::Issue, ItemState::Open),
        (ItemType::Issue, ItemState::Done),
        (ItemType::Issue, ItemState::Closed),
        (ItemType::Issue, ItemState::Unknown),
        (ItemType::Ticket, ItemState::Open),
        (ItemType::Ticket, ItemState::Done),
    ];
    div()
        .flex()
        .gap(Space::Md)
        .children(icons.map(|(item_type, state)| ItemIcon::new(item_type, state)))
        .into_any_element()
}

fn state_tags(_: &mut Window, _: &mut App) -> AnyElement {
    let states = [
        (ItemState::Open, "Open"),
        (ItemState::Draft, "Draft"),
        (ItemState::Merged, "Merged"),
        (ItemState::Closed, "Closed"),
        (ItemState::Done, "Done"),
    ];
    div()
        .flex()
        .gap(Space::Sm)
        .children(states.map(|(state, label)| StateTag::new(label, state, label)))
        .into_any_element()
}

/// A label colour, as a forge sends it (a value of the data, not of the theme).
fn forge_color(hue: f32) -> Hsla {
    Hsla {
        h: hue,
        s: 0.65,
        l: 0.5,
        a: 1.,
    }
}

fn label_tags(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(Space::Xs)
        .child(LabelTag::new("bug", "bug", forge_color(0.0)))
        .child(LabelTag::new("enhancement", "enhancement", forge_color(0.55)))
        .child(LabelTag::new("docs", "documentation", forge_color(0.33)))
        .into_any_element()
}

fn relative_time(_: &mut Window, _: &mut App) -> AnyElement {
    RelativeTime::new("updated", "2h", "2 December 2026, 14:03").into_any_element()
}

fn row_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Open"))
        .item(MenuItem::new("Mark as done"))
}

fn item_rows(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::ListPane)
        .flex()
        .flex_col()
        .child(
            ItemRow::new(
                "row-1",
                ItemType::PullRequest,
                ItemState::Open,
                "Add a cache in front of the notifications reader",
            )
            .source(samples::GITHUB)
            .brief("Your approval was reset by a new commit")
            .reference("acme/widget#42")
            .meta("review requested")
            .time(RelativeTime::new("row-1-time", "2h", "2 December 2026, 14:03"))
            .trailing(LabelTag::new("row-1-bug", "bug", forge_color(0.0)))
            .unread(true)
            .context_menu(row_menu),
        )
        .child(
            ItemRow::new(
                "row-2",
                ItemType::Issue,
                ItemState::Open,
                "Crash on start when the keychain is locked",
            )
            .source(samples::GITHUB)
            .reference("acme/widget#7")
            .meta("mentioned")
            .time(RelativeTime::new("row-2-time", "5h", "2 December 2026, 11:20"))
            .selected(true),
        )
        .child(
            ItemRow::new(
                "row-3",
                ItemType::Ticket,
                ItemState::Open,
                "Release new version of the extension",
            )
            .source(samples::JIRA)
            .brief("Waiting on the 1.3 pipeline; nothing for you yet")
            .reference("KEY-1288")
            .meta("assigned · In progress")
            .time(RelativeTime::new("row-3-time", "1d", "1 December 2026, 09:45")),
        )
        .child(
            ItemRow::new("row-4", ItemType::MergeRequest, ItemState::Merged, "Bump the toolchain")
                .source(samples::GITLAB)
                .reference("acme/infra!9")
                .meta("authored")
                .time(RelativeTime::new("row-4-time", "3d", "29 November 2026, 16:02"))
                .muted(true),
        )
        .into_any_element()
}

fn check_rows(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(
            CheckRow::new("lint", CheckState::Success, "lint")
                .detail("1m 52s")
                .steps([Segment::Passed; 6]),
        )
        .child(
            CheckRow::new("test", CheckState::Failure, "test (windows-2025)")
                .detail("failed at Run tests · 6m 03s")
                .steps([
                    Segment::Passed,
                    Segment::Passed,
                    Segment::Skipped,
                    Segment::Failed,
                    Segment::Waiting,
                ]),
        )
        .child(
            CheckRow::new("visual", CheckState::Pending, "visual")
                .detail("step 4 of 7 · 2m 10s of ~3m 50s")
                .steps([
                    Segment::Passed,
                    Segment::Passed,
                    Segment::Passed,
                    Segment::Running(0.55),
                    Segment::Waiting,
                    Segment::Waiting,
                    Segment::Waiting,
                ]),
        )
        .child(CheckRow::new("smoke", CheckState::Skipped, "smoke (macos-26)").detail("skipped"))
        .into_any_element()
}

fn comment(_: &mut Window, _: &mut App) -> AnyElement {
    Comment::new("comment", "Ada Lovelace")
        .role("Maintainer")
        .time(RelativeTime::new(
            "comment-time",
            "5 days ago",
            "27 November 2026, 10:12",
        ))
        .body(Label::new(
            "Looks good to me. The cache is invalidated on every sync round, so nothing stale shows.",
        ))
        .into_any_element()
}

fn timeline_events(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(Space::Sm)
        .child(
            TimelineEvent::new(
                "pushed",
                IconName::GitCommitHorizontal,
                "Grace Hopper",
                "pushed 2 commits",
            )
            .time(RelativeTime::new("pushed-time", "20h", "1 December 2026, 18:26")),
        )
        .child(
            TimelineEvent::new("approved", IconName::Check, "Ada Lovelace", "approved these changes")
                .time(RelativeTime::new("approved-time", "5d", "27 November 2026, 10:12")),
        )
        .into_any_element()
}

fn workspace_switcher(_: &mut Window, _: &mut App) -> AnyElement {
    WorkspaceSwitcher::new("workspace", "Work", |_, _| {
        Menu::new()
            .item(MenuItem::new("Work").checked(true))
            .item(MenuItem::new("Personal").checked(false))
            .separator()
            .item(MenuItem::new("Add a workspace").icon(IconName::Plus))
    })
    .detail("3 connections")
    .into_any_element()
}

fn card(_: &mut Window, _: &mut App) -> AnyElement {
    Card::new("card")
        .label("Brief")
        .child(Label::new("The fix is merged upstream; the backport is not started."))
        .child(Label::secondary("Written by the agent · 2 minutes ago"))
        .into_any_element()
}

fn source_marks(_: &mut Window, _: &mut App) -> AnyElement {
    let sizes = [ControlSize::Sm, ControlSize::Md, ControlSize::Lg];
    div()
        .flex()
        .gap(Space::Lg)
        .children([samples::GITHUB, samples::GITLAB, samples::JIRA].map(|source| {
            div().flex().items_center().gap(Space::Sm).children(sizes.map(|size| {
                SourceMark::new(
                    gpui_kit::ElementId::Name(format!("{}-{size:?}", source.name).into()),
                    source,
                )
                .size(size)
            }))
        }))
        .into_any_element()
}

fn agent_statuses(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(Space::Lg)
        .child(AgentStatus::new("needs-you", AgentState::NeedsYou, "Needs you"))
        .child(AgentStatus::new("working", AgentState::Working, "Working"))
        .child(AgentStatus::new("done", AgentState::Done, "Ready"))
        .child(AgentStatus::new("failed", AgentState::Failed, "Failed"))
        .into_any_element()
}

fn brief(_: &mut Window, _: &mut App) -> AnyElement {
    Brief::new("brief", "Claude", "Your approval was reset by a new commit")
        .meta("brief · 2 minutes ago")
        .summary("Ada pushed 1 commit after your approval: it pins the release tag and renames two pipeline tasks.")
        .why("Why it is here: you approved it, and GitLab reset approvals on push.")
        .action("Compare with my approval", false, |_, _, _| {})
        .action("Ask Claude", false, |_, _, _| {})
        .action("Approve again", true, |_, _, _| {})
        .provenance("Only visible to you · written by claude/haiku")
        .rating("Good brief", "Bad brief", |_, _, _| {}, |_, _, _| {})
        .into_any_element()
}

fn messages(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(Space::Md)
        .child(Message::new("you", Author::You, "You").body(Label::new("What changed since I approved it?")))
        .child(Message::new("agent", Author::Agent, "Claude").body(Label::new(
            "One commit: the tag moves to 0.14.2, and the build and sign tasks are renamed. Nothing else.",
        )))
        .into_any_element()
}

fn composer(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("composer-state", cx, |window, cx| {
        InputState::new(window, cx).placeholder("Ask Claude about this merge request")
    });
    Composer::new("composer", &state, "Message to Claude", "Send")
        .context(ContextChip::new("chip-mr", "acme/infra!88").leading(SourceMark::new("chip-mr-mark", samples::GITLAB)))
        .context(
            ContextChip::new("chip-ticket", "KEY-1288").leading(SourceMark::new("chip-ticket-mark", samples::JIRA)),
        )
        .agent(
            crate::Button::new("agent", "Claude · Opus")
                .variant(crate::ButtonVariant::Ghost)
                .size(ControlSize::Sm),
        )
        .into_any_element()
}

fn context_chips(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(Space::Xs)
        .child(ContextChip::new("pr", "acme/widget#42").leading(SourceMark::new("pr-mark", samples::GITHUB)))
        .child(ContextChip::new("ticket", "KEY-1288").leading(SourceMark::new("ticket-mark", samples::JIRA)))
        .child(ContextChip::new("file", "release.yaml"))
        .into_any_element()
}

fn item_marks(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(Space::Lg)
        .child(ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB))
        .child(ItemMark::new(
            ItemType::MergeRequest,
            ItemState::Merged,
            samples::GITLAB,
        ))
        .child(ItemMark::new(ItemType::Issue, ItemState::Open, samples::GITHUB))
        .child(ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA))
        .into_any_element()
}

fn linked_items(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::ListPane)
        .flex()
        .flex_col()
        .child(
            LinkedItem::new(
                "linked-42",
                ItemMark::new(ItemType::PullRequest, ItemState::Merged, samples::GITHUB),
                "acme/widget#42",
                "Add a cache in front of the notifications reader",
            )
            .relation("fixes"),
        )
        .child(
            LinkedItem::new(
                "linked-45",
                ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB),
                "acme/widget#45",
                "Backport the cache to 1.3",
            )
            .relation("backport"),
        )
        .child(LinkedItem::new(
            "linked-88",
            ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB),
            "acme/infra!88",
            "Add the 1.3 release files",
        ))
        .into_any_element()
}

fn trace(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(Space::Lg)
        .child(
            Trace::new("open", "Worked for 41s · 5 steps")
                .open(true)
                .step(TraceStep::new("Thought for 5s", StepState::Done))
                .step(TraceStep::new("Ran pnpm --version", StepState::Done))
                .step(
                    TraceStep::new("Ran git diff --stat HEAD~1", StepState::Done)
                        .detail(Label::new("package.json | 2 +-")),
                )
                .step(TraceStep::new(
                    "Failed to run pnpm install --frozen-lockfile",
                    StepState::Failed,
                ))
                .step(TraceStep::new("Used 2 sources", StepState::Done).icon(IconName::Globe)),
        )
        .child(Trace::new("folded", "Worked for 1m 12s · 9 steps"))
        .into_any_element()
}

fn markers(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(Space::Md)
        .child(Marker::new("branch", IconName::GitBranch, "Switched to cache-1.3"))
        .child(Marker::new(
            "pushed",
            IconName::GitCommitHorizontal,
            "Ada pushed 1 commit · 20m",
        ))
        .child(Marker::divider("compacted", "Conversation compacted"))
        .child(Marker::new("explored", IconName::Search, "Explored 4 files"))
        .into_any_element()
}

fn questionnaire(window: &mut Window, cx: &mut App) -> AnyElement {
    let other = window.use_keyed_state("question-other", cx, |window, cx| {
        InputState::new(window, cx).placeholder("Something else…")
    });
    Questionnaire::new("question", "Where should the fix go?")
        .progress("Question 1 of 2")
        .description("The crash is on main and in 1.3.")
        .choice("Main only", Some("The next release ships it."))
        .choice(
            "Main and 1.3",
            Some("A backport to the 1.3 branch, as its own pull request."),
        )
        .choice("1.3 only", Some("A hotfix; main gets it through the next merge."))
        .selected(Some(1))
        .other(&other, "Something else…")
        .next("Next", |_, _, _| {})
        .into_any_element()
}

fn session_rows(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .w(Width::ListPane)
        .flex()
        .flex_col()
        .gap(Space::Xxs)
        .child(
            SessionRow::new("needs", "acme/infra!88", AgentState::NeedsYou, "Needs you")
                .about(ItemMark::new(ItemType::MergeRequest, ItemState::Open, samples::GITLAB))
                .last("Shall I fix acme/infra!103?")
                .selected(true),
        )
        .child(
            SessionRow::new("working", "Cache for the reader", AgentState::Working, "Working")
                .about(gpui_kit::component::Icon::new(IconName::Bot))
                .last("Checks running on acme/widget#42"),
        )
        .child(
            SessionRow::new("done", "KEY-1288", AgentState::Done, "Ready")
                .about(ItemMark::new(ItemType::Ticket, ItemState::Open, samples::JIRA))
                .last("Release notes drafted"),
        )
        .child(
            SessionRow::new("failed", "Mirror's e2e tests", AgentState::Failed, "Failed")
                .last("The worktree could not be created"),
        )
        .into_any_element()
}

/// Every sample item, in its state; and an item nobody knows, which stays text.
const REFERENCES: [&str; 6] = [
    "acme/widget#42",
    "acme/widget#40",
    "acme/widget#7",
    "acme/infra!88",
    "acme/infra!103",
    "KEY-1288",
];

fn item_refs(_: &mut Window, cx: &mut App) -> AnyElement {
    super::live::install(cx);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(Space::Sm)
        .children(REFERENCES.map(|reference| ItemRef::new(reference, super::live::key(reference), reference)))
        .child(ItemRef::new(
            "unknown",
            gargouille_model::ItemKey::issue("github", "github.com", "acme/other", 1),
            "acme/other#1",
        ))
        .into_any_element()
}

fn item_cards(_: &mut Window, cx: &mut App) -> AnyElement {
    super::live::install(cx);
    let theme_border = gpui_kit::component::ActiveTheme::theme(cx).border;
    div()
        .flex()
        .flex_col()
        .gap(Space::Md)
        .children(["acme/widget#40", "acme/infra!103", "KEY-1288"].map(|reference| {
            let item = crate::live::snapshot(&super::live::key(reference), cx).expect("a sample item");
            div()
                .w(Width::HoverCard)
                .p(Space::Md)
                .border_1()
                .border_color(theme_border)
                .child(ItemCard::new(reference, item))
        }))
        .into_any_element()
}
