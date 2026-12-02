//! Every component state, rendered at a fixed size: the gallery shows them, and the visual tests
//! will compare them with reviewed images.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Rems, Size, Window, rems, size};

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::IconName;
use gpui_kit::div;

use crate::{Card, EmptyState, ItemIcon, LIST_ROW_HEIGHT, ListRow, MetaLabel, StateBadge};

/// One state of one component.
#[derive(Debug, Clone, Copy)]
pub struct Story {
    /// Unique, kebab-case: it names the story's image in the visual tests.
    pub name: &'static str,
    /// The area the story is drawn in, padding included (`p_2` on each side).
    pub size: Size<Rems>,
    /// Draws the story.
    pub render: fn(&mut Window, &mut App) -> AnyElement,
}

/// All stories, in the order the gallery shows them.
#[must_use]
pub fn stories() -> Vec<Story> {
    vec![
        Story {
            name: "meta-label",
            size: size(rems(18.), rems(2.5)),
            render: |_, _| MetaLabel::new("Opened 3 days ago by acme-bot").into_any_element(),
        },
        Story {
            name: "card",
            size: size(rems(21.), rems(7.)),
            render: |_, _| {
                Card::new("card")
                    .label("Brief")
                    .child("The fix is merged upstream; the backport is not started.")
                    .into_any_element()
            },
        },
        Story {
            name: "card-with-meta-label",
            size: size(rems(21.), rems(9.)),
            render: |_, _| {
                Card::new("card-with-meta-label")
                    .label("Brief")
                    .child("The fix is merged upstream; the backport is not started.")
                    .child(MetaLabel::new("Written by the agent · 2 minutes ago"))
                    .into_any_element()
            },
        },
        Story {
            name: "item-icons",
            size: size(rems(16.), rems(2.5)),
            render: item_icons,
        },
        Story {
            name: "state-badges",
            size: size(rems(24.), rems(2.5)),
            render: state_badges,
        },
        Story {
            name: "list-rows",
            size: size(rems(30.), rems(3. * LIST_ROW_HEIGHT + 1.)),
            render: list_rows,
        },
        Story {
            name: "empty-state",
            size: size(rems(24.), rems(12.)),
            render: empty_state,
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
        (ItemType::Issue, ItemState::Closed),
        (ItemType::Issue, ItemState::Unknown),
        (ItemType::Ticket, ItemState::Open),
        (ItemType::Ticket, ItemState::Done),
    ];
    div()
        .flex()
        .gap_3()
        .children(icons.map(|(item_type, state)| ItemIcon::new(item_type, state)))
        .into_any_element()
}

fn state_badges(_: &mut Window, _: &mut App) -> AnyElement {
    let states = [
        (ItemState::Open, "Open"),
        (ItemState::Draft, "Draft"),
        (ItemState::Merged, "Merged"),
        (ItemState::Closed, "Closed"),
        (ItemState::Unknown, "Unknown"),
    ];
    div()
        .flex()
        .gap_2()
        .children(states.map(|(state, label)| StateBadge::new(label, state, label)))
        .into_any_element()
}

fn list_rows(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .child(
            ListRow::new("row-1")
                .leading(ItemIcon::new(ItemType::PullRequest, ItemState::Open))
                .title("Add a cache in front of the notifications reader")
                .meta("acme/widget!12 · review requested")
                .trailing(StateBadge::new("row-1-state", ItemState::Open, "Open")),
        )
        .child(
            ListRow::new("row-2")
                .leading(ItemIcon::new(ItemType::Issue, ItemState::Open))
                .title("Crash on start when the keychain is locked")
                .meta("acme/widget#7 · mentioned")
                .selected(true),
        )
        .child(
            ListRow::new("row-3")
                .leading(ItemIcon::new(ItemType::PullRequest, ItemState::Merged))
                .title("Bump the toolchain")
                .meta("acme/widget!9 · subscribed")
                .muted(true)
                .trailing(StateBadge::new("row-3-state", ItemState::Merged, "Merged")),
        )
        .into_any_element()
}

fn empty_state(_: &mut Window, _: &mut App) -> AnyElement {
    EmptyState::new("empty", IconName::Inbox, "Nothing needs you")
        .description("New notifications show up here as they arrive.")
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn names_are_unique_and_kebab_case() {
        let stories = stories();
        let names: HashSet<_> = stories.iter().map(|story| story.name).collect();
        assert_eq!(names.len(), stories.len(), "a story name is used twice");
        for name in names {
            assert!(
                name.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "{name} is not kebab-case"
            );
        }
    }
}
