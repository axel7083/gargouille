//! Stories of Gargouille's own components.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Hsla, Window, div, rems, size};

use super::Story;
use crate::tokens::{Space, Width};
use crate::{
    Card, CheckRow, CheckState, Comment, IconName, ItemIcon, ItemRow, Label, LabelTag, Menu, MenuItem, RelativeTime,
    StateTag, TimelineEvent, WorkspaceSwitcher,
};

pub(super) fn stories() -> Vec<Story> {
    vec![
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
            size: size(rems(30.), rems(9.)),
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
            .reference("KEY-1288")
            .meta("assigned · In progress")
            .time(RelativeTime::new("row-3-time", "1d", "1 December 2026, 09:45")),
        )
        .child(
            ItemRow::new("row-4", ItemType::MergeRequest, ItemState::Merged, "Bump the toolchain")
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
        .child(CheckRow::new("lint", CheckState::Success, "lint").detail("1m 52s"))
        .child(CheckRow::new("test", CheckState::Failure, "test (windows-2025)").detail("6m 03s"))
        .child(CheckRow::new("visual", CheckState::Pending, "visual").detail("running"))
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
