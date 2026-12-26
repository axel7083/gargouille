//! A page scrolled to the part a search found: a row of a surface, a group of cards, a field.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Window, rems, size};

use super::Story;
use crate::theme::ThemeMode;
use crate::tokens::{Space, Width};
use crate::{
    Field, FormSection, Found, FoundPage, FoundState, Input, InputState, Item, ItemGroup, ItemSize, ItemVariant,
    KeyValueItem, RadioCard, RadioCards, Switch, ThemePreview,
};

pub(super) fn stories() -> Vec<Story> {
    let story = |component, name, render| Story {
        component,
        name,
        size: size(rems(46.), rems(26.)),
        render,
    };
    vec![
        story("FoundPage", "found-row", |window, cx| {
            page("found-row", "motion", window, cx)
        }),
        story("Found", "found-cards", |window, cx| {
            page("found-cards", "theme", window, cx)
        }),
        story("Found", "found-field", |window, cx| {
            page("found-field", "address", window, cx)
        }),
    ]
}

/// A page taller than its room, its part `found` found.
fn page(id: &'static str, found: &'static str, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state(id, cx, |_, cx| {
        let mut state = FoundState::new();
        state.show(found, cx);
        state
    });
    let address = window.use_keyed_state((ElementId::from(id), "address"), cx, |window, cx| {
        InputState::new(window, cx).default_value("https://proxy.example")
    });
    let row = |key: &'static str, title: &'static str, description: &'static str| {
        Item::new(key)
            .size(ItemSize::Sm)
            .title(title)
            .description(description)
            .action(Switch::new((ElementId::from(key), "switch"), title).label_hidden(true))
            .found(&state, key)
    };
    let surface = |rows: ItemGroup| {
        Item::new("surface")
            .variant(ItemVariant::Muted)
            .header(rows)
            .p(Space::Xxs)
    };
    let cards = [
        ("System", None),
        ("Light", Some(ThemeMode::Light)),
        ("Dark", Some(ThemeMode::Dark)),
    ]
    .into_iter()
    .fold(RadioCards::new("cards", "Theme"), |cards, (name, mode)| {
        cards.card(RadioCard::new(name).preview(ThemePreview::new(mode)))
    });
    FoundPage::new((ElementId::from(id), "page"), "Appearance", &state)
        .size_full()
        .px(Space::Sm)
        .gap(Space::Xl)
        .child(
            FormSection::new("theme", "Theme").child(
                Found::new(&state, "theme")
                    .max_w(Width::Dialog)
                    .child(cards.selected(Some(1))),
            ),
        )
        .child(
            FormSection::new("layout", "Text and layout").child(surface(
                ItemGroup::new("layout-rows", "Text and layout")
                    .item(row("ligatures", "Ligatures", "In diffs, terminals and code blocks."))
                    .item(row("wrap", "Wrap long lines", "In diffs and code blocks."))
                    .item(row("numbers", "Line numbers", "Beside the lines of a file."))
                    .item(row("motion", "Reduce motion", "Spinners and panels stop animating."))
                    .item(row("compact", "Compact rows", "More rows fit in the lists.")),
            )),
        )
        .child(
            FormSection::new("network", "Network")
                .child(
                    Found::new(&state, "address").child(
                        Field::new("address", "Proxy")
                            .description("Used for every request.")
                            .control(Input::new("address-input", &address, "Proxy")),
                    ),
                )
                .child(surface(ItemGroup::new("variables", "Variables").item(
                    Item::from(KeyValueItem::new("no-proxy", "NO_PROXY").value("localhost")).found(&state, "no-proxy"),
                ))),
        )
        .into_any_element()
}
