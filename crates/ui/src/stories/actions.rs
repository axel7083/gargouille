//! Stories of what a user clicks or presses.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Keystroke, Window, div, rems, size};

use super::Story;
use crate::tokens::{ControlSize, Space};
use crate::{Button, ButtonGroup, ButtonVariant, IconName, Kbd, Link, Toggle, ToggleGroup};

pub(super) fn stories() -> Vec<Story> {
    vec![
        Story {
            component: "Button",
            name: "button-variants",
            size: size(rems(40.), rems(3.5)),
            render: button_variants,
        },
        Story {
            component: "Button",
            name: "button-sizes",
            size: size(rems(40.), rems(4.)),
            render: button_sizes,
        },
        Story {
            component: "Button",
            name: "button-states",
            size: size(rems(40.), rems(3.5)),
            render: button_states,
        },
        Story {
            component: "ButtonGroup",
            name: "button-group",
            size: size(rems(30.), rems(3.5)),
            render: button_group,
        },
        Story {
            component: "Toggle",
            name: "toggles",
            size: size(rems(34.), rems(3.5)),
            render: toggles,
        },
        Story {
            component: "ToggleGroup",
            name: "toggle-groups",
            size: size(rems(40.), rems(3.5)),
            render: toggle_groups,
        },
        Story {
            component: "Kbd",
            name: "kbd",
            size: size(rems(24.), rems(3.)),
            render: kbd,
        },
        Story {
            component: "Link",
            name: "link",
            size: size(rems(20.), rems(2.5)),
            render: link,
        },
    ]
}

/// Things side by side, centred on a line.
fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(Space::Sm)
}

fn button_variants(_: &mut Window, _: &mut App) -> AnyElement {
    let variants = [
        (ButtonVariant::Primary, "Primary"),
        (ButtonVariant::Secondary, "Secondary"),
        (ButtonVariant::Outline, "Outline"),
        (ButtonVariant::Ghost, "Ghost"),
        (ButtonVariant::Destructive, "Destructive"),
        (ButtonVariant::Link, "Link"),
    ];
    row()
        .children(variants.map(|(variant, label)| Button::new(label, label).variant(variant)))
        .into_any_element()
}

fn button_sizes(_: &mut Window, _: &mut App) -> AnyElement {
    let sizes = [
        (ControlSize::Sm, "sm", "sm-icon"),
        (ControlSize::Md, "md", "md-icon"),
        (ControlSize::Lg, "lg", "lg-icon"),
    ];
    row()
        .children(sizes.map(|(size, name, icon)| {
            row()
                .child(
                    Button::new(name, "Refresh")
                        .leading_icon(IconName::RefreshCw)
                        .size(size),
                )
                .child(Button::icon(icon, IconName::Settings, "Settings").size(size))
        }))
        .into_any_element()
}

fn button_states(_: &mut Window, _: &mut App) -> AnyElement {
    row()
        .child(Button::new("disabled", "Disabled").disabled(true))
        .child(
            Button::new("loading", "Syncing")
                .leading_icon(IconName::RefreshCw)
                .loading(true),
        )
        .child(
            Button::new("selected", "Selected")
                .variant(ButtonVariant::Ghost)
                .selected(true),
        )
        .child(
            Button::new("primary-disabled", "Merge")
                .variant(ButtonVariant::Primary)
                .disabled(true),
        )
        .child(Button::icon("icon-ghost", IconName::Ellipsis, "More").variant(ButtonVariant::Ghost))
        .into_any_element()
}

fn button_group(_: &mut Window, _: &mut App) -> AnyElement {
    row()
        .child(
            ButtonGroup::new("group")
                .child(Button::new("day", "Day").selected(true))
                .child(Button::new("week", "Week"))
                .child(Button::new("month", "Month")),
        )
        .child(
            ButtonGroup::new("group-icons")
                .child(Button::icon("previous", IconName::ChevronLeft, "Previous"))
                .child(Button::icon("next", IconName::ChevronRight, "Next")),
        )
        .into_any_element()
}

fn toggles(_: &mut Window, _: &mut App) -> AnyElement {
    row()
        .child(Toggle::new("off", "Unread"))
        .child(Toggle::new("on", "Unread").checked(true))
        .child(Toggle::new("outline", "Mine").outline(true))
        .child(Toggle::new("outline-on", "Mine").outline(true).checked(true))
        .child(Toggle::icon("icon", IconName::Star, "Starred").checked(true))
        .child(Toggle::new("disabled", "Drafts").disabled(true))
        .into_any_element()
}

fn toggle_groups(_: &mut Window, _: &mut App) -> AnyElement {
    row()
        .child(
            ToggleGroup::new("segmented", "View")
                .single(true)
                .segmented(true)
                .outline(true)
                .child(Toggle::new("list", "List").checked(true))
                .child(Toggle::new("board", "Board"))
                .child(Toggle::new("table", "Table")),
        )
        .child(
            ToggleGroup::new("filters", "Show")
                .child(Toggle::new("prs", "Pull requests").checked(true))
                .child(Toggle::new("issues", "Issues").checked(true))
                .child(Toggle::new("tickets", "Tickets")),
        )
        .into_any_element()
}

fn kbd(_: &mut Window, _: &mut App) -> AnyElement {
    let keys = ["ctrl-k", "ctrl-shift-p", "escape", "enter"];
    row()
        .children(keys.map(|key| Kbd::new(key, Keystroke::parse(key).expect("a valid keystroke"))))
        .into_any_element()
}

fn link(_: &mut Window, _: &mut App) -> AnyElement {
    Link::new(
        "docs",
        "Read the documentation",
        "https://github.com/axel7083/gargouille",
    )
    .into_any_element()
}
