//! Stories of the user's appearance settings: the same screens drawn in another code font and at
//! every text size the Appearance page offers, in a window of the same size.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::component::diff::{DiffFile, DiffState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, rems, size};

use super::Story;
use super::fake::column;
use crate::tokens::{Space, TypographyExt as _};
use crate::{Diff, Input, InputState, Label, Markdown};

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "Typography",
        name,
        size: size(rems(40.), rems(25.)),
        render,
    };
    let screen = |name, render| Story {
        component: "Mockup",
        name,
        size: super::frame::window_size(),
        render,
    };
    vec![
        story("code-font", code_font),
        story("code-font-changed", code_font),
        // The Appearance page, a form in a dialog and a list, at 12, 14 (the default), 16 and 18
        // px (`APPEARANCES`): nothing is cut.
        screen("text-size-12", super::settings::appearance),
        screen("text-size-14", super::settings::appearance),
        screen("text-size-16", super::settings::appearance),
        screen("text-size-18", super::settings::appearance),
        screen("text-size-form-12", super::settings::agent_variable_add),
        screen("text-size-form-16", super::settings::agent_variable_add),
        screen("text-size-form-18", super::settings::agent_variable_add),
        screen("text-size-list-12", super::views::a_list),
        screen("text-size-list-16", super::views::a_list),
        screen("text-size-list-18", super::views::a_list),
    ]
}

/// The file the diff of [`code_font`] changes, before and after.
const OLD: &str = "fn greet(name: &str) {\n    println!(\"Hello, {name}\");\n}\n";
const NEW: &str = "fn greet(name: &str) -> String {\n    format!(\"Hello, {name}!\")\n}\n";

/// Every place code is drawn: an identifier, a field holding a command, a code block and a diff.
fn code_font(window: &mut Window, cx: &mut App) -> AnyElement {
    let patch = crate::unified_patch("src/greet.rs", OLD, NEW);
    let rows = crate::patch_rows(&patch, false);
    let diff = window.use_keyed_state("code-font-diff", cx, move |_, cx| {
        DiffState::new(DiffFile::parse(&patch).unwrap_or_default(), cx)
    });
    let command = window.use_keyed_state("code-font-command", cx, |window, cx| {
        InputState::new(window, cx).default_value("cargo test --workspace")
    });
    column()
        .gap(Space::Md)
        .child(Label::code("acme/widget#42 · 1f3a9c2 · feat/greeting").id("code-font-identifiers"))
        .child(Input::new("code-font-input", &command, "Command").code_font(cx))
        .child(Markdown::new(
            "code-font-markdown",
            "Run `greet` from a test:\n\n```rust\nassert_eq!(greet(\"Ada\"), \"Hello, Ada!\");\n```",
        ))
        .child(Diff::new("code-font-diff-view", &diff).lines(rows))
        .into_any_element()
}
