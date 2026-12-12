//! Stories of the list editors (`KeyValueList`, `ArgumentList`), a masked value (`SecretValue`),
//! a row's value (`Item::value`) and an invalid `Input` (#588).

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, Window, div, rems, size};

use super::Story;
use super::fake::{column, tool};
use crate::tokens::{Radius, Space, Width};
use crate::{
    ArgumentList, ArgumentRow, Field, IconName, Input, InputState, Item, ItemGroup, ItemSize, KeyValueItem,
    KeyValueList, KeyValueRow, Label, Menu, MenuItem, SecretLabels, SecretValue,
};

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Input",
            name: "inputs-invalid",
            size: size(rems(32.), rems(11.)),
            render: inputs_invalid,
        },
        Story {
            component: "KeyValueList",
            name: "key-value-list",
            size: size(rems(56.), rems(24.5)),
            render: key_value_list,
        },
        Story {
            component: "ArgumentList",
            name: "argument-list",
            size: size(rems(44.), rems(12.)),
            render: argument_list,
        },
        Story {
            component: "SecretValue",
            name: "secret-values",
            size: size(rems(28.), rems(6.)),
            render: secret_values,
        },
        Story {
            component: "KeyValueItem",
            name: "key-value-items",
            size: size(rems(52.), rems(14.)),
            render: key_value_items,
        },
        Story {
            component: "Item",
            name: "item-values",
            size: size(rems(42.), rems(17.5)),
            render: item_values,
        },
    ]
}

/// What a secret's controls say.
fn labels() -> SecretLabels {
    SecretLabels::new("Show the value", "Hide the value", "Hidden")
}

fn state(
    window: &mut Window,
    cx: &mut App,
    key: &'static str,
    value: &'static str,
    masked: bool,
) -> Entity<InputState> {
    window.use_keyed_state(key, cx, move |window, cx| {
        InputState::new(window, cx).masked(masked).default_value(value)
    })
}

/// A wrong value: its field outlined in the danger colour, what is wrong under it.
fn inputs_invalid(window: &mut Window, cx: &mut App) -> AnyElement {
    let name = state(window, cx, "invalid-name", "2FA-TOKEN", false);
    let valid = state(window, cx, "valid-name", "TWO_FA_TOKEN", false);
    column()
        .w(Width::ListPane)
        .gap(Space::Lg)
        .child(
            Field::new("invalid-field", "Name")
                .error(Some("Letters, digits and _ only, not starting with a digit.".into()))
                .control(Input::new("invalid-input", &name, "Name").invalid(true)),
        )
        .child(Field::new("valid-field", "Name").control(Input::new("valid-input", &valid, "Name")))
        .into_any_element()
}

/// Environment variables: one given and changed (reset), one given as it was, one added, a
/// secret, a name that is wrong.
fn key_value_list(window: &mut Window, cx: &mut App) -> AnyElement {
    let rows = [
        ("CLAUDE_CODE_ENABLE_TODO_TOOLS", "0", false),
        ("CLAUDE_CODE_ENABLE_TASKS", "1", false),
        ("CLAUDE_CONFIG_DIR", "/home/ada/.claude-work", false),
        ("ANTHROPIC_API_KEY", "FAKE-KEY-FOR-THE-STORY-0000", true),
        ("2FA-TOKEN", "", false),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (name, value, masked))| {
        (
            window.use_keyed_state(("kv-name", index), cx, move |window, cx| {
                InputState::new(window, cx).default_value(name)
            }),
            window.use_keyed_state(("kv-value", index), cx, move |window, cx| {
                InputState::new(window, cx).masked(masked).default_value(value)
            }),
        )
    })
    .collect::<Vec<_>>();
    div()
        .w(Width::Reading)
        .child(
            KeyValueList::new("env", "Environment variables", "Name", "Value")
                .row(
                    KeyValueRow::new(&rows[0].0, &rows[0].1)
                        .fixed_name(true)
                        .note("Turns on the task-tracking tools on every model")
                        .origin("Changed from the built-in")
                        .modified(true),
                )
                .row(
                    KeyValueRow::new(&rows[1].0, &rows[1].1)
                        .fixed_name(true)
                        .note("The Task tools, not TodoWrite")
                        .origin("Built in"),
                )
                .row(KeyValueRow::new(&rows[2].0, &rows[2].1).origin("Added by you"))
                .row(
                    KeyValueRow::new(&rows[3].0, &rows[3].1)
                        .secret(labels())
                        .origin("Secret, kept in the system keychain"),
                )
                .row(
                    KeyValueRow::new(&rows[4].0, &rows[4].1)
                        .name_error("Letters, digits and _ only, not starting with a digit."),
                )
                .on_add("Add a variable", |_, _, _| {})
                .on_remove("Remove", |_, _, _| {})
                .on_reset("Reset to the built-in", |_, _, _| {}),
        )
        .into_any_element()
}

/// A command's arguments: one added before the given one, which stays; the line they make.
fn argument_list(window: &mut Window, cx: &mut App) -> AnyElement {
    let logs = state(window, cx, "arg-logs", "--print-logs", false);
    let acp = state(window, cx, "arg-acp", "acp", false);
    div()
        .w(Width::Sheet)
        .child(
            ArgumentList::new("args", "Arguments")
                .argument(ArgumentRow::new(&logs).note("Added by you"))
                .argument(ArgumentRow::new(&acp).note("Built in").removable(false))
                .preview("opencode --print-logs acp")
                .on_add("Add an argument", |_, _, _| {})
                .on_move("Move up", "Move down", |_, _, _, _| {})
                .on_remove("Remove", |_, _, _| {}),
        )
        .into_any_element()
}

/// A secret, hidden and shown.
fn secret_values(_: &mut Window, _: &mut App) -> AnyElement {
    column()
        .gap(Space::Sm)
        .child(
            SecretValue::new("hidden", labels())
                .label("ANTHROPIC_API_KEY")
                .on_toggle(|_, _, _| {}),
        )
        .child(
            SecretValue::new("shown", labels())
                .label("ANTHROPIC_API_KEY")
                .value(Some("FAKE-KEY-FOR-THE-STORY-0000".into()))
                .on_toggle(|_, _, _| {}),
        )
        .into_any_element()
}

/// Rows with a value at their end: short, cut, a secret, a muted word.
fn item_values(_: &mut Window, cx: &mut App) -> AnyElement {
    let muted = cx.theme().muted;
    let rows = ItemGroup::new("values", "How it starts")
        .item(
            Item::new("value-command")
                .size(ItemSize::Sm)
                .title("Command")
                .description("Found at /usr/local/bin/claude-agent-acp")
                .value("claude-agent-acp")
                .action(tool("value-edit", IconName::Pencil, "Edit the command")),
        )
        .item(
            Item::new("value-dir")
                .size(ItemSize::Sm)
                .title("CLAUDE_CONFIG_DIR")
                .description("Added by you")
                .value("/home/ada/projects/acme/widget/.claude-work-for-the-release-branch")
                .action(tool("value-more", IconName::Ellipsis, "More")),
        )
        .item(
            Item::new("value-key")
                .size(ItemSize::Sm)
                .title("ANTHROPIC_API_KEY")
                .description("Secret, kept in the system keychain")
                .value_element(
                    SecretValue::new("value-secret", labels())
                        .label("ANTHROPIC_API_KEY")
                        .on_toggle(|_, _, _| {}),
                )
                .action(tool("value-key-more", IconName::Ellipsis, "More")),
        )
        .item(
            Item::new("value-args")
                .size(ItemSize::Sm)
                .title("Arguments")
                .description("After the command, in order")
                .value_element(Label::secondary("None"))
                .action(tool("value-args-edit", IconName::Pencil, "Edit the arguments")),
        );
    div()
        .w(Width::Sheet)
        .rounded(Radius::Lg.get(cx))
        .bg(muted)
        .p(Space::Xxs)
        .child(rows)
        .into_any_element()
}

fn variable_menu(_: &mut Window, _: &mut App) -> Menu {
    Menu::new()
        .item(MenuItem::new("Edit…"))
        .item(MenuItem::new("Reset to the built-in"))
}

/// Variables read on rows: given, changed from what was given (reset in sight), added, a secret.
fn key_value_items(_: &mut Window, cx: &mut App) -> AnyElement {
    let muted = cx.theme().muted;
    let rows = ItemGroup::new("variables", "Environment variables")
        .item(
            KeyValueItem::new("kv-todo", "CLAUDE_CODE_ENABLE_TODO_TOOLS")
                .value("0")
                .note("Turns on the task-tracking tools on every model")
                .origin("Changed from the built-in")
                .modified(true)
                .on_reset("Reset", |_, _, _| {})
                .menu("More", variable_menu),
        )
        .item(
            KeyValueItem::new("kv-tasks", "CLAUDE_CODE_ENABLE_TASKS")
                .value("1")
                .note("The Task tools, not TodoWrite")
                .origin("Built in")
                .menu("More", variable_menu),
        )
        .item(
            KeyValueItem::new("kv-dir", "CLAUDE_CONFIG_DIR")
                .value("/home/ada/.claude-work")
                .origin("Added by you")
                .menu("More", variable_menu),
        )
        .item(
            KeyValueItem::new("kv-key", "ANTHROPIC_API_KEY")
                .secret(
                    SecretValue::new("kv-key-secret", labels())
                        .label("ANTHROPIC_API_KEY")
                        .on_toggle(|_, _, _| {}),
                )
                .origin("Added by you, kept in the system keychain")
                .menu("More", variable_menu),
        );
    div()
        .w(Width::Reading)
        .rounded(Radius::Lg.get(cx))
        .bg(muted)
        .p(Space::Xxs)
        .child(rows)
        .into_any_element()
}
