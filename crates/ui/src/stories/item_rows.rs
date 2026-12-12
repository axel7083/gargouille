//! The inbox's rows with their facts, on real public items as they stood on 10 and 11 December
//! 2026: in the side panel at its usual width and at a narrow one, where the facts give way. Two
//! of the repositories share a name (`e2e`): their rows say their owner.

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
use crate::tokens::ControlSize;
use crate::tokens::{Space, Tone};
use crate::{
    Button, ButtonVariant, CheckState, CommentCount, DropdownMenu, GroupedList, IconName, ItemRow, ListGroup, Menu,
    MenuItem, PanelHeader, RelativeTime, SelectionBar, SidePanel,
};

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
            size: panel_size(600., 620.),
            render: inbox,
        },
        Story {
            component: "ItemRow",
            name: "item-rows-facts-narrow",
            size: panel_size(420., 620.),
            render: inbox,
        },
        // Narrower than any panel lets a row be: every text is cut inside it.
        Story {
            component: "ItemRow",
            name: "item-row-narrow",
            size: panel_size(220., 300.),
            render: narrow,
        },
        Story {
            component: "SelectionBar",
            name: "inbox-multi-select",
            size: panel_size(600., 500.),
            render: inbox_chosen,
        },
        Story {
            component: "SelectionBar",
            name: "inbox-multi-select-narrow",
            size: panel_size(420., 500.),
            render: inbox_chosen,
        },
        // The side panel's default width: the primary action's label shortened.
        Story {
            component: "SelectionBar",
            name: "inbox-multi-select-side",
            size: panel_size(320., 500.),
            render: inbox_chosen,
        },
        // There, the primary action focused from the keyboard: its whole label in a tooltip.
        Story {
            component: "SelectionBar",
            name: "inbox-multi-select-side-tip",
            size: panel_size(320., 500.),
            render: inbox_chosen_tip,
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

const NEEDS: [Real; 7] = [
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
        "podman-desktop/e2e#747",
        ItemType::PullRequest,
        ItemState::Draft,
        "feat(windows): stream remote script output into step log while awaiting",
        "ScrewTSW",
        ("mentioned", Tone::Info),
        "Draft: Windows steps stream their output while they run",
        ("1h", "11 December 2026, 17:21"),
        Some((CheckState::Pending, 0)),
        0,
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

const FYI: [Real; 3] = [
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
    (
        "efficientgo/e2e#81",
        ItemType::PullRequest,
        ItemState::Open,
        "CI: Upgrade actions and go versions",
        "saswatamcode",
        ("subscribed", Tone::Muted),
        "Bumps the CI actions and Go; nothing for you yet",
        ("6w", "29 October 2026, 12:47"),
        None,
        0,
        false,
    ),
];

/// Where an item is, as its row draws it: `podman-desktop#20501`, its owner only where another
/// owner's repository of the same name is in the inbox (`podman-desktop/e2e#747`,
/// `efficientgo/e2e#81`). Only these GitHub samples are abbreviated here: in the app, an item's
/// source writes its short form.
fn reference_label(reference: &str) -> String {
    let repository = |reference: &'static str| reference.split_once('#').map_or(reference, |(repo, _)| repo);
    let name = |repository: &str| {
        repository
            .split_once('/')
            .map_or(repository.to_owned(), |(_, name)| name.to_owned())
    };
    let (repo, number) = reference.split_once('#').unwrap_or((reference, ""));
    let shared = NEEDS
        .iter()
        .chain(&FYI)
        .map(|real| repository(real.0))
        .any(|other| other != repo && name(other) == name(repo));
    let shown = if shared { repo.to_owned() } else { name(repo) };
    format!("{shown}#{number}")
}

/// What every row of `real` shows: its mark, title, where it is in full, its author, checks,
/// comments and time.
fn facts(group: &'static str, at: usize, real: &Real) -> ItemRow {
    let &(reference, item_type, state, title, author, _, _, (short, full), status, count, _) = real;
    ItemRow::new((group, at), item_type, state, title)
        .source(samples::GITHUB)
        .reference(reference)
        .author(author, None)
        .when_some(status, |row, (state, failed)| {
            row.checks(checks_status((group, at + 100), state, failed))
        })
        .comments(count, comments_label(count))
        .time(RelativeTime::new((group, at + 200), short, full))
}

fn row(group: &'static str, at: usize, real: &Real) -> ItemRow {
    let &(reference, _, _, _, _, (reason, tone), brief, _, _, _, unread) = real;
    facts(group, at, real)
        .reference_label(reference_label(reference))
        .reason(reason, tone)
        .brief(brief)
        .unread(unread)
        // The third of "Needs you" is open.
        .selected(group == "needs" && at == 2)
        .context_menu(item_menu)
}

/// The rows chosen in the inbox, by key (their reference): the two re-reviews of
/// podman-desktop and the e2e draft.
const CHOSEN: [&str; 3] = [
    "podman-desktop/podman-desktop#20501",
    "podman-desktop/podman-desktop#20514",
    "podman-desktop/podman-desktop#20517",
];

/// The keys of `rows`: their references.
fn keys(rows: &[Real]) -> Vec<gpui_kit::SharedString> {
    rows.iter().map(|row| row.0.into()).collect()
}

/// Where Move to… moves them: the inbox's groups.
fn move_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Needs you"))
        .item(MenuItem::new("For your information"))
        .separator()
        .item(MenuItem::new("Dismissed"))
}

/// What to do with the rows chosen: how many, and the actions, the primary one last; with
/// `show_tip`, the primary action's tooltip drawn as the keyboard's focus shows it.
fn bar(show_tip: bool) -> SelectionBar {
    SelectionBar::new("selection", "3 selected")
        .on_clear("Clear selection", |_, _, _| {})
        .action(DropdownMenu::new(
            Button::new("selection-move", "Move to…").size(ControlSize::Md),
            move_menu,
        ))
        .action(
            Button::new("selection-done", "Done")
                .leading_icon(IconName::CircleCheck)
                .size(ControlSize::Md),
        )
        .primary(
            Button::new("selection-start", "Start a session with 3 items")
                .leading_icon(IconName::MessageSquarePlus)
                .variant(ButtonVariant::Primary)
                .size(ControlSize::Md),
        )
        .show_tip(show_tip)
}

/// The inbox's side panel, an island on the canvas; with `chosen`, those rows chosen and the
/// bar over the list's foot.
fn panel(chosen: Option<(&gpui_kit::FocusHandle, &[&str])>, show_tip: bool) -> AnyElement {
    let mut list = GroupedList::new("inbox-list", "Inbox");
    if let Some((focus, chosen)) = chosen {
        list = list
            .keys(focus, Some((0, 2)), |_, _, _| {})
            .multi_select(
                chosen
                    .iter()
                    .map(|key| gpui_kit::SharedString::from(*key))
                    .collect::<Vec<_>>(),
                |_, _, _| {},
            )
            .selection_bar(bar(show_tip));
    }
    div()
        .size_full()
        .flex()
        .p(Space::Xs)
        .child(
            SidePanel::new("inbox", "Inbox")
                .flex_1()
                .header(PanelHeader::new("inbox-header", "Inbox").count(43))
                .child(
                    list.group(
                        ListGroup::new("needs", "Needs you")
                            .count(31)
                            .open(true)
                            .row_keys(keys(&NEEDS))
                            .rows(NEEDS.len(), |at, _, _| row("needs", at, &NEEDS[at])),
                    )
                    .group(
                        ListGroup::new("fyi", "For your information")
                            .count(12)
                            .open(true)
                            .row_keys(keys(&FYI))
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
        .child(panel(None, false))
        .into_any_element()
}

/// The inbox with three rows chosen and the bar over its foot; the third row stays open.
fn inbox_chosen(window: &mut Window, cx: &mut App) -> AnyElement {
    chosen_inbox(false, window, cx)
}

/// The same with the bar's primary action's tooltip shown.
fn inbox_chosen_tip(window: &mut Window, cx: &mut App) -> AnyElement {
    chosen_inbox(true, window, cx)
}

/// The inbox with three rows chosen, `show_tip` the primary action's tooltip.
fn chosen_inbox(show_tip: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let focus = window
        .use_keyed_state("inbox-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    div()
        .size_full()
        .bg(cx.surfaces().canvas)
        .child(panel(Some((&focus, &CHOSEN)), show_tip))
        .into_any_element()
}

/// A side panel `width` pixels wide (at the base), plus the story's padding and the canvas's.
fn panel_size(width: f32, height: f32) -> Size<Rems> {
    let around = 2. * (8. + 4.);
    size(rems((width + around) / 14.), rems((height + around) / 14.))
}

/// The rows of "Needs you" drawn narrow: two told why they are here (podman-desktop#20514 in
/// full, podman#30482 short), two told only where they are and the plain reason.
const NARROW: [usize; 4] = [1, 2, 6, 4];

/// Rows 220 pixels wide, narrower than the side panel gets: a long reference drawn whole (no
/// short label) and a short one, each with why it is here, then rows told only where they are
/// and the plain reason (`meta`), as the app's rows still are. Nothing runs past its row.
fn narrow(_: &mut Window, cx: &mut App) -> AnyElement {
    let rows = |at: usize, _: &mut Window, _: &mut App| {
        let real = &NEEDS[NARROW[at]];
        let &(reference, _, _, _, author, (reason, tone), ..) = real;
        let row = facts("narrow", at, real);
        if at < 2 {
            row.when(at == 1, |row| row.reference_label(reference_label(reference)))
                .reason(reason, tone)
        } else {
            row.meta(format!("{reason} · {author}"))
        }
    };
    div()
        .size_full()
        .bg(cx.surfaces().canvas)
        .flex()
        .p(Space::Xs)
        .child(
            SidePanel::new("inbox", "Inbox").flex_1().child(
                GroupedList::new("narrow-list", "Inbox")
                    .group(ListGroup::new("needs", "Needs you").count(4).open(true).rows(4, rows)),
            ),
        )
        .into_any_element()
}
