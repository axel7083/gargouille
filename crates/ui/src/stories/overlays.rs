//! Stories of what floats over the window, drawn open in place.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, rems, size};

use super::Story;
use crate::tokens::{Space, Typography, TypographyExt as _};
use crate::{
    AlertDialog, AlertVariant, Button, ButtonVariant, Card, ContextMenu, Dialog, DropdownMenu, HoverCard, IconName,
    InfoTip, ItemCard, ItemChip, Label, Menu, MenuItem, Notification, Popover, PopoverSide, Sheet, Suggestion,
    SuggestionList, Switch,
};

pub(super) fn stories() -> Vec<Story> {
    let mut stories = vec![
        Story {
            component: "HoverCard",
            name: "hover-card",
            size: size(rems(28.), rems(10.)),
            render: hover_card,
        },
        Story {
            component: "InfoTip",
            name: "info-tip",
            size: size(rems(26.), rems(19.)),
            render: info_tip,
        },
        Story {
            component: "Menu",
            name: "menu",
            size: size(rems(20.), rems(19.)),
            render: menu,
        },
        Story {
            component: "Menu",
            name: "menu-descriptions",
            size: size(rems(24.), rems(12.)),
            render: menu_descriptions,
        },
        Story {
            component: "Menu",
            name: "menu-descriptions-choice",
            size: size(rems(24.), rems(7.)),
            render: menu_descriptions_choice,
        },
        Story {
            component: "Menu",
            name: "menu-checked-icons",
            size: size(rems(24.), rems(10.)),
            render: menu_checked_icons,
        },
        Story {
            component: "Menu",
            name: "menu-description-long",
            size: size(rems(40.), rems(12.)),
            render: menu_description_long,
        },
        Story {
            component: "DropdownMenu",
            name: "dropdown-menu",
            size: size(rems(24.), rems(3.)),
            render: dropdown_menu,
        },
        Story {
            component: "ContextMenu",
            name: "context-menu",
            size: size(rems(30.), rems(23.)),
            render: context_menu,
        },
        Story {
            component: "Popover",
            name: "popover",
            size: size(rems(24.), rems(12.)),
            render: popover,
        },
        Story {
            component: "Popover",
            name: "popover-anchored",
            size: size(rems(40.), rems(16.)),
            render: popover_anchored,
        },
        Story {
            component: "SuggestionList",
            name: "suggestion-list",
            size: size(rems(36.), rems(11.)),
            render: suggestion_list,
        },
        Story {
            component: "Dialog",
            name: "dialog",
            size: size(rems(44.), rems(22.)),
            render: dialog,
        },
        Story {
            component: "AlertDialog",
            name: "alert-dialog",
            size: size(rems(44.), rems(20.)),
            render: alert_dialog,
        },
        Story {
            component: "Sheet",
            name: "sheet",
            size: size(rems(56.), rems(24.)),
            render: sheet,
        },
        Story {
            component: "Notification",
            name: "notifications",
            size: size(rems(30.), rems(26.)),
            render: notifications,
        },
    ];
    stories.extend(edge_stories());
    stories
}

/// Popovers opened from a button at the window's edges (#802).
fn edge_stories() -> Vec<Story> {
    vec![
        Story {
            component: "Popover",
            name: "popover-right-edge",
            size: size(rems(36.), rems(12.)),
            render: popover_right_edge,
        },
        Story {
            component: "Popover",
            name: "popover-bottom-edge",
            size: size(rems(36.), rems(12.)),
            render: popover_bottom_edge,
        },
    ]
}

/// The menu of an item of the inbox.
fn item_menu() -> Menu {
    Menu::new()
        .header("acme/widget#42")
        .item(MenuItem::new("Open").icon(IconName::ArrowRight))
        .link("Open in browser", "https://github.com/acme/widget/pull/42")
        .item(MenuItem::new("Copy link").icon(IconName::Copy))
        .separator()
        .item(MenuItem::new("Unread only").checked(true))
        .submenu(
            "Snooze",
            Some(IconName::Calendar),
            Menu::new()
                .item(MenuItem::new("Until tomorrow"))
                .item(MenuItem::new("Until next week")),
        )
        .separator()
        .item(MenuItem::new("Mark as done").icon(IconName::CircleCheck))
        .item(MenuItem::new("Dismiss").icon(IconName::Close).destructive())
}

fn menu(window: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .w(rems(16.))
        .child(item_menu().preview(window, cx))
        .into_any_element()
}

/// A check's menu: what an entry does under it, and why a disabled one can't be used.
fn menu_descriptions(window: &mut Window, cx: &mut App) -> AnyElement {
    let menu = Menu::new()
        .item(
            MenuItem::new("Re-run failed jobs")
                .icon(IconName::Repeat)
                .description("The 2 failed jobs of 34"),
        )
        .item(
            MenuItem::new("Re-run all jobs")
                .icon(IconName::Repeat)
                .description("You can't write to podman-desktop/podman-desktop")
                .disabled(true),
        )
        .separator()
        .item(MenuItem::new("Open in the browser").icon(IconName::ExternalLink))
        .item(
            MenuItem::new("Dismiss")
                .icon(IconName::Close)
                .description("Hidden until it changes")
                .destructive(),
        );
    div().w(rems(22.)).child(menu.preview(window, cx)).into_any_element()
}

/// A choice of two, each saying what it means: where a session runs in a repository.
fn menu_descriptions_choice(window: &mut Window, cx: &mut App) -> AnyElement {
    let menu = Menu::new()
        .item(
            MenuItem::new("New worktree")
                .description("A detached copy, your clone untouched")
                .checked(true),
        )
        .item(
            MenuItem::new("Local")
                .description("In your clone, its branch and files as they are")
                .checked(false),
        );
    div().w(rems(22.)).child(menu.preview(window, cx)).into_any_element()
}

/// Options with icons, the one with a description checked: where a session runs. Each keeps its
/// icon, and the check goes to the end of the entries, lined up.
fn menu_checked_icons(window: &mut Window, cx: &mut App) -> AnyElement {
    let menu = Menu::new()
        .item(MenuItem::new("Scratch folder").icon(IconName::Folder).checked(false))
        .item(
            MenuItem::new("podman-desktop/podman-desktop")
                .icon(IconName::Github)
                .checked(false),
        )
        .item(
            MenuItem::new("New worktree")
                .icon(IconName::GitBranch)
                .description("A detached copy, your clone untouched")
                .checked(true),
        )
        .separator()
        .item(MenuItem::new("Clone a repository").icon(IconName::Download));
    div().w(rems(22.)).child(menu.preview(window, cx)).into_any_element()
}

/// A description longer than its menu could be wide: the menu widens to its widest, then the
/// description wraps, inside it.
fn menu_description_long(window: &mut Window, cx: &mut App) -> AnyElement {
    let menu = Menu::new()
        .item(
            MenuItem::new("New worktree")
                .description("A detached copy, your clone untouched")
                .checked(true),
        )
        .item(
            MenuItem::new("Local")
                .description(
                    "In your clone at ~/src/github.com/podman-desktop/podman-desktop, its branch and \
                         files as they are, the agent's changes mixed with yours",
                )
                .checked(false),
        );
    div().flex().child(menu.preview(window, cx)).into_any_element()
}

fn dropdown_menu(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .flex()
        .gap(Space::Sm)
        .child(DropdownMenu::new(
            Button::new("sort", "Updated").leading_icon(IconName::ArrowDown),
            |_, _| {
                Menu::new()
                    .item(MenuItem::new("Updated").checked(true))
                    .item(MenuItem::new("Created").checked(false))
            },
        ))
        .child(DropdownMenu::new(
            Button::icon("more", IconName::Ellipsis, "More").variant(ButtonVariant::Ghost),
            |_, _| item_menu(),
        ))
        .into_any_element()
}

fn context_menu(window: &mut Window, cx: &mut App) -> AnyElement {
    let card = Card::new("pr")
        .label("acme/widget#42")
        .child(Label::new("Add a cache in front of the notifications reader"))
        .child(
            Label::new("Right click for its menu")
                .typography(Typography::Sm)
                .muted(true),
        );
    div()
        .relative()
        .size_full()
        .child(
            div()
                .w(rems(22.))
                .child(ContextMenu::new("card-menu", "acme/widget#42", card, |_, _| {
                    item_menu()
                })),
        )
        .child(
            div()
                .absolute()
                .top(rems(4.))
                .left(rems(12.))
                .w(rems(16.))
                .child(item_menu().preview(window, cx)),
        )
        .into_any_element()
}

fn popover(_: &mut Window, _: &mut App) -> AnyElement {
    div().flex().child(display_popover("display")).into_any_element()
}

/// Display options, open under their button.
fn display_popover(id: &'static str) -> Popover {
    Popover::new(
        id,
        Button::new((gpui_kit::ElementId::from(id), "trigger"), "Display").leading_icon(IconName::Settings2),
        |_, _| {
            div()
                .flex()
                .flex_col()
                .gap(Space::Sm)
                .child(Label::new("Display").font_weight(gpui_kit::FontWeight::SEMIBOLD))
                .child(Switch::new("show-done", "Show done items").checked(true))
                .child(Switch::new("show-bots", "Show bots"))
                .into_any_element()
        },
    )
    .default_open(true)
}

/// A popover whose button is at the window's right edge: it stays in the window, shifted along
/// its button's edge, still under it.
fn popover_right_edge(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .size_full()
        .flex()
        .justify_end()
        .items_start()
        .child(display_popover("display-right"))
        .into_any_element()
}

/// A popover whose button is at the window's bottom edge: it opens over its button, where it fits.
fn popover_bottom_edge(_: &mut Window, _: &mut App) -> AnyElement {
    div()
        .size_full()
        .flex()
        .justify_end()
        .items_end()
        .child(display_popover("display-bottom"))
        .into_any_element()
}

/// Choices for what is being typed: generic marks, names and details.
fn choices() -> SuggestionList {
    SuggestionList::new("choices")
        .suggestion(
            Suggestion::new("release.yaml")
                .detail("ci/release.yaml")
                .leading(Icon::new(IconName::File)),
        )
        .suggestion(
            Suggestion::new("reader.rs")
                .detail("crates/reader/src")
                .leading(Icon::new(IconName::File)),
        )
        .suggestion(
            Suggestion::new("cache.rs")
                .detail("crates/reader/src")
                .leading(Icon::new(IconName::File)),
        )
        .selected(Some(1))
        .hint("Enter to insert · Esc to close")
}

fn suggestion_list(_: &mut Window, _: &mut App) -> AnyElement {
    choices().into_any_element()
}

/// A popover its owner opens over a field at the bottom, anchored along the field's top edge.
fn popover_anchored(window: &mut Window, cx: &mut App) -> AnyElement {
    let field = window.use_keyed_state("anchored-field", cx, |window, cx| {
        crate::InputState::new(window, cx).default_value("Open @rea")
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .justify_end()
        .child(
            div()
                .relative()
                .child(
                    div().absolute().top_0().left_0().w_full().child(
                        Popover::anchored("anchored", |_, _| choices().into_any_element())
                            .open(true)
                            .side(PopoverSide::Above),
                    ),
                )
                .child(crate::Input::new("anchored-input", &field, "Message")),
        )
        .into_any_element()
}

fn dialog(window: &mut Window, cx: &mut App) -> AnyElement {
    Dialog::new("Add a workspace")
        .description("A workspace groups the connections and feeds of one part of your life.")
        .body(|_, _| {
            Label::new("Personal, Work, an open-source project…")
                .muted(true)
                .into_any_element()
        })
        .action("Cancel", false, |_, _, _| {})
        .action("Add", true, |_, _, _| {})
        .preview(window, cx)
}

fn alert_dialog(window: &mut Window, cx: &mut App) -> AnyElement {
    AlertDialog::new(
        "Remove this connection?",
        "Its feeds and their items are removed from Gargouille. The token stays in your keyring.",
        "Remove",
        "Cancel",
    )
    .destructive()
    .preview(window, cx)
}

fn sheet(window: &mut Window, cx: &mut App) -> AnyElement {
    Sheet::new("acme/widget#42")
        .description("Add a cache in front of the notifications reader")
        .body(|_, _| Label::new("The item's details, without leaving the list.").into_any_element())
        .preview(window, cx)
}

fn notifications(_: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(Space::Sm)
        .child(Notification::new(AlertVariant::Success, "Marked as done").preview(cx))
        .child(Notification::new(AlertVariant::Info, "3 new items in Work").preview(cx))
        .child(
            Notification::new(AlertVariant::Warning, "The GitHub token expires in 3 days.")
                .title("Token expiring")
                .preview(cx),
        )
        .child(
            Notification::new(AlertVariant::Destructive, "Jira refused the token.")
                .title("Sync failed")
                .preview(cx),
        )
        .into_any_element()
}

fn hover_card(_: &mut Window, cx: &mut App) -> AnyElement {
    super::live::install(cx);
    let key = super::live::key("acme/infra!88");
    let item = crate::live::snapshot(&key, cx).expect("a sample item");
    HoverCard::new("hover", ItemChip::new("ref", key, "acme/infra!88"), move |_, _| {
        ItemCard::new("card", item.clone()).into_any_element()
    })
    .open(true)
    .into_any_element()
}

/// An ⓘ after a count: at rest, hovered (its tooltip), focused from the keyboard (its ring and
/// its tooltip), with the app's text, which wraps.
fn info_tip(_: &mut Window, _: &mut App) -> AnyElement {
    const TEXT: &str =
        "1 of these was ruled out automatically by Gargouille's rules (subscribed threads, bots, closed items)";
    let line = |id: &'static str, info: InfoTip| {
        div().id(id).h(rems(7.)).child(
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(Label::new("Dismissed").font_weight(gpui_kit::FontWeight::SEMIBOLD))
                .child(Label::new("2").muted(true))
                .child(info),
        )
    };
    div()
        .p(Space::Md)
        .flex()
        .flex_col()
        .child(line("rest", InfoTip::new("info-rest", TEXT)).h(rems(3.)))
        .child(line("hovered", InfoTip::new("info-hovered", TEXT).show_tip(true)))
        .child(line("focused", InfoTip::new("info-focused", TEXT).show_focus(true)))
        .into_any_element()
}
