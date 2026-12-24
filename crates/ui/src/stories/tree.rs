//! The tree: open, closed over a mark, a label cut, deeper levels, and under a field that searches it.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, rems, size};

use super::Story;
use crate::tokens::Space;
use crate::{IconName, Input, InputState, Tree, TreeRow, TreeState};

pub(super) fn stories() -> Vec<Story> {
    let story = |name, height: f32, render| Story {
        component: "Tree",
        name,
        size: size(rems(20.), rems(height)),
        render,
    };
    vec![
        story("tree", 23., |window, cx| {
            tree("tree-pages", pages, "agents", &[], window, cx)
        }),
        story("tree-closed", 17., |window, cx| {
            tree("tree-closed", pages, "agents", &["connections"], window, cx)
        }),
        story("tree-long-label", 23., |window, cx| {
            tree("tree-long", pages, "agents/claude", &[], window, cx)
        }),
        story("tree-matches", 23., matches),
        story("tree-deep", 17., |window, cx| {
            tree(
                "tree-deep",
                folders,
                "docs/design/components",
                &["docs/testing"],
                window,
                cx,
            )
        }),
    ]
}

/// The pages of a window, by section: one with something wrong and a long name, one quiet.
fn pages() -> Vec<TreeRow> {
    vec![
        TreeRow::new("connections", "Connections").children([
            TreeRow::new("github", "github.com"),
            TreeRow::new("gitlab", "gitlab.com"),
            TreeRow::new("long", "gitlab.platform-engineering.acme.example").mark("Token missing"),
        ]),
        TreeRow::new("providers", "AI providers"),
        TreeRow::new("agents", "Agents").children([
            TreeRow::new("agents/opencode", "OpenCode"),
            TreeRow::new("agents/claude", "Claude"),
            TreeRow::new("agents/codex", "Codex").quiet("Not installed"),
        ]),
        TreeRow::new("appearance", "Appearance"),
        TreeRow::new("notifications", "Notifications"),
    ]
}

/// Some of this project's documentation, three levels deep.
fn folders() -> Vec<TreeRow> {
    vec![
        TreeRow::new("docs", "docs").children([
            TreeRow::new("docs/design", "design").children([
                TreeRow::new("docs/design/components", "components")
                    .child(TreeRow::new("docs/design/components/navigation", "navigation")),
                TreeRow::new("docs/design/rules", "rules"),
            ]),
            TreeRow::new("docs/testing", "testing").child(TreeRow::new("docs/testing/levels", "levels")),
        ]),
        TreeRow::new("locales", "locales"),
    ]
}

/// The tree of `rows`, `chosen` chosen and `closed` closed.
fn tree(
    id: &'static str,
    rows: fn() -> Vec<TreeRow>,
    chosen: &'static str,
    closed: &'static [&'static str],
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let state = window.use_keyed_state(id, cx, |_, cx| {
        let mut state = TreeState::new(rows(), cx);
        state.choose(chosen, cx);
        for row in closed {
            state.set_open(row, false, cx);
        }
        state
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(Tree::new(id, "Pages", &state))
        .into_any_element()
}

/// What "font" finds among the pages, the matching letters marked, one in a label cut short, one
/// found by something else than its label; the field that searches keeps the focus.
fn matches(window: &mut Window, cx: &mut App) -> AnyElement {
    let field = window.use_keyed_state("tree-matches-field", cx, |window, cx| {
        InputState::new(window, cx).default_value("font").clean_on_escape()
    });
    let state = window.use_keyed_state("tree-matches", cx, |_, cx| {
        let mut state = TreeState::new(pages(), cx);
        let found = vec![
            TreeRow::new("appearance", "Appearance").children([
                TreeRow::new("text-size", "Text size"),
                TreeRow::new("code-font", "Code font").matches(Some(5..9)),
                TreeRow::new("fallback", "Fallback font for the letters missing").matches(Some(9..13)),
            ]),
            TreeRow::new("fonts", "Fonts").matches(Some(0..4)),
        ];
        state.set_filtered(Some(found), cx);
        state.choose("code-font", cx);
        state
    });
    let (up, down) = (state.clone(), state.clone());
    div()
        .size_full()
        .flex()
        .flex_col()
        .gap(Space::Sm)
        .child(
            Input::new("tree-matches-input", &field, "Search")
                .leading_icon(IconName::Search)
                .cleanable(true)
                .on_up(move |_, cx| up.update(cx, TreeState::choose_previous))
                .on_down(move |_, cx| down.update(cx, TreeState::choose_next)),
        )
        .child(Tree::new("tree-matches", "Pages", &state))
        .into_any_element()
}
