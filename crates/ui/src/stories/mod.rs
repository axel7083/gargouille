//! Every component state, rendered at a fixed size: the gallery shows them, and the visual tests
//! compare them with reviewed images, light and dark.
//!
//! Every component has at least one story, and so do the tokens (`tests::every_component_has_a_story`).

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::label::Label;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, FontWeight, Rems, Size, Window, div, rems, size};

use crate::tokens::{Radius, Space, Typography, TypographyExt as _};
use crate::{Card, ItemIcon, ListRow, MetaLabel, StateBadge};

mod actions;
mod display;
mod forms;
mod navigation;
mod overlays;

/// One state of one component.
#[derive(Debug, Clone, Copy)]
pub struct Story {
    /// The component or token it shows, by its type name.
    pub component: &'static str,
    /// Unique, kebab-case: it names the story's image in the visual tests.
    pub name: &'static str,
    /// The area the story is drawn in, padding included ([`Space::Sm`] on each side).
    pub size: Size<Rems>,
    /// Draws the story.
    pub render: fn(&mut Window, &mut App) -> AnyElement,
}

/// All stories, in the order the gallery shows them.
#[must_use]
pub fn stories() -> Vec<Story> {
    let mut stories = foundations();
    stories.extend(actions::stories());
    stories.extend(display::stories());
    stories.extend(forms::stories());
    stories.extend(overlays::stories());
    stories.extend(navigation::stories());
    stories.extend(items());
    stories
}

/// The tokens.
fn foundations() -> Vec<Story> {
    vec![
        Story {
            component: "Space",
            name: "space-scale",
            size: size(rems(16.), rems(14.)),
            render: space_scale,
        },
        Story {
            component: "Typography",
            name: "typography-scale",
            size: size(rems(36.), rems(22.)),
            render: typography_scale,
        },
        Story {
            component: "Island",
            name: "islands",
            size: size(rems(30.), rems(12.)),
            render: islands,
        },
        Story {
            component: "Radius",
            name: "radius-scale",
            size: size(rems(26.), rems(5.)),
            render: radius_scale,
        },
    ]
}

/// The components shown before the catalogue, rebuilt later (#110).
fn items() -> Vec<Story> {
    vec![
        Story {
            component: "MetaLabel",
            name: "meta-label",
            size: size(rems(18.), rems(2.5)),
            render: |_, _| MetaLabel::new("Opened 3 days ago by acme-bot").into_any_element(),
        },
        Story {
            component: "Card",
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
            component: "Card",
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
            component: "ItemIcon",
            name: "item-icons",
            size: size(rems(16.), rems(2.5)),
            render: item_icons,
        },
        Story {
            component: "StateBadge",
            name: "state-badges",
            size: size(rems(24.), rems(2.5)),
            render: state_badges,
        },
        Story {
            component: "ListRow",
            name: "list-rows",
            size: size(rems(30.), rems(10.5)),
            render: list_rows,
        },
    ]
}

const SPACES: [(Space, &str); 7] = [
    (Space::Xxs, "xxs"),
    (Space::Xs, "xs"),
    (Space::Sm, "sm"),
    (Space::Md, "md"),
    (Space::Lg, "lg"),
    (Space::Xl, "xl"),
    (Space::Xxl, "xxl"),
];

fn space_scale(_: &mut Window, cx: &mut App) -> AnyElement {
    let color = cx.theme().primary;
    div()
        .flex()
        .flex_col()
        .gap(Space::Sm)
        .children(SPACES.map(|(space, name)| {
            div()
                .flex()
                .items_center()
                .gap(Space::Md)
                .child(div().w(Space::Xxl).child(MetaLabel::new(name).id(name)))
                .child(div().w(space).h(Space::Md).bg(color))
        }))
        .into_any_element()
}

fn typography_scale(_: &mut Window, cx: &mut App) -> AnyElement {
    let muted = cx.theme().muted_foreground;
    let steps = [
        (Typography::Xl, FontWeight::SEMIBOLD, "Xl semibold: a page title"),
        (
            Typography::Lg,
            FontWeight::SEMIBOLD,
            "Lg semibold: a panel or dialog title",
        ),
        (Typography::Md, FontWeight::SEMIBOLD, "Md semibold: a section title"),
        (
            Typography::Md,
            FontWeight::NORMAL,
            "Md: body text, the base size of the interface",
        ),
        (Typography::Sm, FontWeight::MEDIUM, "Sm medium: a label above a field"),
        (
            Typography::Sm,
            FontWeight::NORMAL,
            "Sm: secondary text, who, when and where from",
        ),
        (
            Typography::Xs,
            FontWeight::NORMAL,
            "Xs: counts and the smallest captions",
        ),
        (
            Typography::Mono,
            FontWeight::NORMAL,
            "Mono: acme/widget#42 · Ctrl+K · 1f3a9c2",
        ),
    ];
    div()
        .flex()
        .flex_col()
        .gap(Space::Sm)
        .children(steps.map(|(step, weight, text)| {
            Label::new(text)
                .typography(step)
                .font_weight(weight)
                .when(step == Typography::Sm && weight == FontWeight::NORMAL, |label| {
                    label.text_color(muted)
                })
        }))
        .into_any_element()
}

fn islands(_: &mut Window, cx: &mut App) -> AnyElement {
    // The canvas behind the islands, as the window draws it.
    let canvas = crate::theme::ActiveSurfaces::surfaces(cx).canvas;
    div()
        .size_full()
        .flex()
        .gap(Space::Xs)
        .p(Space::Xs)
        .bg(canvas)
        .child(
            crate::Island::new("list", "List")
                .w(rems(10.))
                .p(Space::Md)
                .child("A list"),
        )
        .child(
            crate::Island::new("item", "Item")
                .flex_1()
                .p(Space::Md)
                .child("What it opens"),
        )
        .into_any_element()
}

fn radius_scale(_: &mut Window, cx: &mut App) -> AnyElement {
    let radii = [
        (Radius::Sm, "sm"),
        (Radius::Md, "md"),
        (Radius::Lg, "lg"),
        (Radius::Xl, "xl"),
        (Radius::Full, "full"),
    ];
    let theme = cx.theme();
    let (fill, border) = (theme.secondary, theme.border);
    div()
        .flex()
        .gap(Space::Lg)
        .children(radii.map(|(radius, name)| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(Space::Xs)
                .child(
                    div()
                        .size(Space::Xxl)
                        .bg(fill)
                        .border_1()
                        .border_color(border)
                        .rounded(radius.get(cx)),
                )
                .child(MetaLabel::new(name).id(name))
        }))
        .into_any_element()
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
        .gap(Space::Md)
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
        .gap(Space::Sm)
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

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use super::*;

    /// What has stories besides the elements: the tokens, the menu every menu is built from, and
    /// what opens over the window.
    const TOKENS: [&str; 8] = [
        "Space",
        "Typography",
        "Radius",
        "Menu",
        "Dialog",
        "AlertDialog",
        "Sheet",
        "Notification",
    ];

    /// The type names of the components: the structs deriving `IntoElement` under `src/`.
    fn components() -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
        let mut files = Vec::new();
        while let Some(dir) = dirs.pop() {
            for entry in std::fs::read_dir(dir).expect("src/ is readable") {
                let path = entry.expect("src/ is readable").path();
                if path.is_dir() {
                    dirs.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    files.push(path);
                }
            }
        }
        for path in files {
            let text = std::fs::read_to_string(&path).expect("a source file is readable");
            let mut derives_element = false;
            for line in text.lines().map(str::trim) {
                if line.starts_with("#[derive(") {
                    derives_element = line.contains("IntoElement");
                } else if let Some(rest) = line.strip_prefix("pub struct ") {
                    if derives_element {
                        let name = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next();
                        names.extend(name.map(str::to_owned));
                    }
                    derives_element = false;
                } else if !line.starts_with("#[") && !line.starts_with("///") {
                    derives_element = false;
                }
            }
        }
        names
    }

    #[test]
    fn every_component_has_a_story() {
        let components = components();
        assert!(
            components.contains("ListRow"),
            "the scan finds the components: {components:?}"
        );
        let shown: BTreeSet<String> = stories().iter().map(|story| story.component.to_owned()).collect();
        let missing: Vec<_> = components.difference(&shown).collect();
        assert!(missing.is_empty(), "components without a story: {missing:?}");
        let unknown: Vec<_> = shown
            .iter()
            .filter(|name| !components.contains(*name) && !TOKENS.contains(&name.as_str()))
            .collect();
        assert!(unknown.is_empty(), "stories of no component or token: {unknown:?}");
    }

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
