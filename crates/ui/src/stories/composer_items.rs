//! The items a session is about, attached to its composer: from one to thirty, long references
//! among them, folded past two lines.

use gargouille_model::{ItemState, ItemType};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, rems, size};

use super::Story;
use crate::samples;
use crate::{Composer, ComposerState, ContextChip, ItemMark};

pub(super) fn stories() -> Vec<Story> {
    let story = |name, width, height, render| Story {
        component: "Composer",
        name,
        size: size(rems(width), rems(height)),
        render,
    };
    vec![
        story("composer-items-1", 48., 9., one),
        story("composer-items-3", 48., 9., three),
        story("composer-items-10", 48., 11., ten),
        story("composer-items-30", 48., 11., thirty),
        // Narrow: a long reference is cut in its middle, the fold keeps two lines.
        story("composer-items-30-narrow", 26., 11., thirty_narrow),
        // "+26 more" pressed: all of them, then "Show fewer".
        story("composer-items-30-unfolded", 48., 36., thirty_unfolded),
        // A cut reference's tooltip, as the keyboard on its × shows it.
        story("composer-items-tip", 48., 16., tip),
    ]
}

const DESKTOP: &str = "podman-desktop/podman-desktop";
const DASHBOARD: &str = "podman-desktop/extension-kubernetes-dashboard";
const PODMAN: &str = "containers/podman";

/// Real public items, as GitHub listed them on 12 December 2026: repository, number, kind, state.
const ITEMS: [(&str, u32, ItemType, ItemState); 30] = [
    (DESKTOP, 20531, ItemType::PullRequest, ItemState::Open),
    (DASHBOARD, 1634, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20526, ItemType::Issue, ItemState::Open),
    (PODMAN, 30495, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20530, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20519, ItemType::Issue, ItemState::Open),
    (PODMAN, 30492, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20529, ItemType::PullRequest, ItemState::Open),
    (DASHBOARD, 1633, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20525, ItemType::Issue, ItemState::Open),
    (DESKTOP, 20528, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20527, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20524, ItemType::Issue, ItemState::Open),
    (DESKTOP, 20522, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20518, ItemType::Issue, ItemState::Open),
    (DESKTOP, 20517, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20516, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20515, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20514, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20513, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20512, ItemType::PullRequest, ItemState::Open),
    (DESKTOP, 20511, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20488, ItemType::Issue, ItemState::Open),
    (DESKTOP, 20510, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20509, ItemType::PullRequest, ItemState::Merged),
    (DESKTOP, 20520, ItemType::PullRequest, ItemState::Open),
    (DASHBOARD, 1632, ItemType::PullRequest, ItemState::Merged),
    (DASHBOARD, 1631, ItemType::PullRequest, ItemState::Merged),
    (DASHBOARD, 1629, ItemType::PullRequest, ItemState::Merged),
    (PODMAN, 30494, ItemType::PullRequest, ItemState::Open),
];

/// A composer with the first `count` items attached.
fn items(count: usize, window: &mut Window, cx: &mut App) -> AnyElement {
    composer(count, false, None, window, cx).into_any_element()
}

/// A composer with the first `count` items attached, `unfolded` or not, the tooltip of the
/// `tip`-th item shown.
fn composer(count: usize, unfolded: bool, tip: Option<usize>, window: &mut Window, cx: &mut App) -> Composer {
    let state = window.use_keyed_state(("composer-items-state", count), cx, |window, cx| {
        ComposerState::new("Ask Claude about these items", window, cx)
    });
    let composer = Composer::new(("composer-items", count), &state, "Message to Claude", "Send", "Stop");
    let composer = if unfolded { composer.unfolded() } else { composer };
    ITEMS[..count]
        .iter()
        .enumerate()
        .fold(composer, |composer, (index, (repo, number, kind, item_state))| {
            let reference = format!("{repo}#{number}");
            composer.attachment(
                ContextChip::new(("item", index), reference.clone())
                    .leading(ItemMark::new(*kind, *item_state, samples::GITHUB))
                    .on_remove(format!("Leave out {reference}"), |_, _, _| {})
                    .show_tip(tip == Some(index)),
            )
        })
}

fn one(window: &mut Window, cx: &mut App) -> AnyElement {
    items(1, window, cx)
}

fn three(window: &mut Window, cx: &mut App) -> AnyElement {
    items(3, window, cx)
}

fn ten(window: &mut Window, cx: &mut App) -> AnyElement {
    items(10, window, cx)
}

fn thirty(window: &mut Window, cx: &mut App) -> AnyElement {
    items(30, window, cx)
}

fn thirty_narrow(window: &mut Window, cx: &mut App) -> AnyElement {
    items(30, window, cx)
}

fn thirty_unfolded(window: &mut Window, cx: &mut App) -> AnyElement {
    composer(30, true, None, window, cx).into_any_element()
}

fn tip(window: &mut Window, cx: &mut App) -> AnyElement {
    // At the window's foot, as in a session, its tooltip over the chip.
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_end()
        .child(composer(3, false, Some(1), window, cx))
        .into_any_element()
}
