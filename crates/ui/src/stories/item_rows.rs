//! The inbox's rows with their facts, on real public items as they stood on 10 December 2026:
//! in the side panel at its usual width and at a narrow one, where the facts give way.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Rems, Size, Window, div, rems, size};

use super::Story;
use super::fake::{checks_status, comments_label, item_menu};
use crate::samples;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{Space, Tone};
use crate::{CheckState, CommentCount, GroupedList, ItemRow, ListGroup, PanelHeader, RelativeTime, SidePanel};

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "ChecksStatus",
            name: "checks-statuses",
            size: size(rems(12.), rems(3.)),
            render: checks_statuses,
        },
        Story {
            component: "CommentCount",
            name: "comment-counts",
            size: size(rems(8.), rems(3.)),
            render: comment_counts,
        },
        Story {
            component: "ItemRow",
            name: "item-rows-facts",
            size: panel_size(600., 500.),
            render: inbox,
        },
        Story {
            component: "ItemRow",
            name: "item-rows-facts-narrow",
            size: panel_size(420., 500.),
            render: inbox,
        },
    ]
}

fn checks_statuses(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(Space::Lg)
        .child(checks_status("failing", CheckState::Failure, 4))
        .child(checks_status("running", CheckState::Pending, 0))
        .child(checks_status("passing", CheckState::Success, 0))
        .into_any_element()
}

fn comment_counts(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(Space::Lg)
        .child(CommentCount::new("five", 5, "5 comments"))
        .child(CommentCount::new("one", 1, "1 comment"))
        // Nothing at zero.
        .child(CommentCount::new("none", 0, "No comments"))
        .into_any_element()
}

/// A real item: reference, kind and state, title, author, why it is here and in what tone, what
/// the agent made of it, when (short, full), its checks (and how many failed), its comments, and
/// whether it changed since the user looked.
type Real = (
    &'static str,
    ItemType,
    ItemState,
    &'static str,
    &'static str,
    (&'static str, Tone),
    &'static str,
    (&'static str, &'static str),
    Option<(CheckState, u32)>,
    u32,
    bool,
);

const NEEDS: [Real; 6] = [
    (
        "podman-desktop/podman-desktop#20501",
        ItemType::PullRequest,
        ItemState::Open,
        "fix(renderer): do not run confirmed action when the confirmation dialog fails",
        "DeviceDidWhat",
        ("re-review", Tone::Warning),
        "Your requested change is in; one Windows e2e check still fails",
        ("2h", "10 December 2026, 13:48"),
        Some((CheckState::Failure, 1)),
        5,
        true,
    ),
    (
        "podman-desktop/podman-desktop#20514",
        ItemType::PullRequest,
        ItemState::Open,
        "fix(renderer): ignore providers without a Dashboard card in new-content dot",
        "DeviceDidWhat",
        ("review requested", Tone::Primary),
        "A 12-line renderer fix, but four Windows e2e checks fail",
        ("4h", "10 December 2026, 12:06"),
        Some((CheckState::Failure, 4)),
        2,
        true,
    ),
    (
        "containers/podman#30482",
        ItemType::PullRequest,
        ItemState::Open,
        "libpod: include the joining container hostname in shared /etc/hosts",
        "LUX-ETVERITAS",
        ("review requested", Tone::Primary),
        "Fixes #30460 with a test; checks green, ready for you",
        ("5h", "10 December 2026, 11:02"),
        Some((CheckState::Success, 0)),
        1,
        true,
    ),
    (
        "open-macaron/macaron#285",
        ItemType::PullRequest,
        ItemState::Open,
        "chore(deps): Bump the tooling group across 1 directory with 9 updates",
        "dependabot",
        ("CI failed", Tone::Danger),
        "The tooling bump breaks lint: eslint 10 drops a rule you use",
        ("1d", "9 December 2026, 08:14"),
        Some((CheckState::Failure, 1)),
        0,
        false,
    ),
    (
        "containers/podman#30441",
        ItemType::Issue,
        ItemState::Open,
        "`podman quadlet install` requires systemd running even with `--reload-systemd=false`",
        "axel7083",
        ("replied", Tone::Muted),
        "A maintainer asks whether a bats test is enough for your fix",
        ("3d", "7 December 2026, 11:34"),
        None,
        3,
        false,
    ),
    (
        "podman-desktop/podman-desktop#20517",
        ItemType::PullRequest,
        ItemState::Draft,
        "test(e2e): gate packaged app startup until Playwright attaches",
        "feloy",
        ("mentioned", Tone::Info),
        "Draft: asks if the startup gate belongs in the e2e runner",
        ("6h", "10 December 2026, 15:35"),
        Some((CheckState::Failure, 2)),
        0,
        false,
    ),
];

const FYI: [Real; 2] = [
    (
        "podman-desktop/podman-desktop#20502",
        ItemType::PullRequest,
        ItemState::Merged,
        "refactor(extensions/podman): extract linux socket wait into LinuxSocketWaiter",
        "simonrey1",
        ("merged", Tone::Done),
        "Merged after your approval; the telemetry follow-up is #20516",
        ("1d", "10 December 2026, 12:21"),
        Some((CheckState::Success, 0)),
        6,
        false,
    ),
    (
        "podman-desktop/podman-desktop#20440",
        ItemType::Issue,
        ItemState::Open,
        "Podman Desktop spinner ui isnt working on Windows",
        "bmahabirbu",
        ("mentioned", Tone::Info),
        "Asks whether the status bar redesign broke the spinner",
        ("2d", "8 December 2026, 17:02"),
        None,
        0,
        false,
    ),
];

fn row(group: &'static str, at: usize, real: &Real) -> ItemRow {
    let &(reference, item_type, state, title, author, (reason, tone), brief, (short, full), status, count, unread) =
        real;
    ItemRow::new((group, at), item_type, state, title)
        .source(samples::GITHUB)
        .reference(reference)
        .author(author, None)
        .reason(reason, tone)
        .brief(brief)
        .when_some(status, |row, (state, failed)| {
            row.checks(checks_status((group, at + 100), state, failed))
        })
        .comments(count, comments_label(count))
        .time(RelativeTime::new((group, at + 200), short, full))
        .unread(unread)
        // The third of "Needs you" is open.
        .selected(group == "needs" && at == 2)
        .context_menu(item_menu)
}

/// The inbox's side panel, an island on the canvas.
fn panel() -> AnyElement {
    div()
        .size_full()
        .flex()
        .p(Space::Xs)
        .child(
            SidePanel::new("inbox", "Inbox")
                .flex_1()
                .header(PanelHeader::new("inbox-header", "Inbox").count(43))
                .child(
                    GroupedList::new("inbox-list", "Inbox")
                        .group(
                            ListGroup::new("needs", "Needs you")
                                .count(31)
                                .open(true)
                                .rows(NEEDS.len(), |at, _, _| row("needs", at, &NEEDS[at])),
                        )
                        .group(
                            ListGroup::new("fyi", "For your information")
                                .count(12)
                                .open(true)
                                .rows(FYI.len(), |at, _, _| row("fyi", at, &FYI[at])),
                        )
                        .group(ListGroup::new("dismissed", "Dismissed").count(48)),
                ),
        )
        .into_any_element()
}

/// The inbox on the window's canvas, as wide as the story.
fn inbox(_: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .size_full()
        .bg(cx.surfaces().canvas)
        .child(panel())
        .into_any_element()
}

/// A side panel `width` pixels wide (at the base), plus the story's padding and the canvas's.
fn panel_size(width: f32, height: f32) -> Size<Rems> {
    let around = 2. * (8. + 4.);
    size(rems((width + around) / 14.), rems((height + around) / 14.))
}
