//! The Appearance page, as round 9 chose it (`settings-appearance`): the theme, then the density,
//! then the language. Each change holds at once in every window and is written to
//! `settings.toml` ([`SharedSettings`]).
//!
//! The mockup's theme cards draw a small window in each theme; the kit has no such card yet, so
//! each is a [`ChoiceCard`] (#684). Text size, the code font and reduce motion wait for the kit
//! too (#684).

use gargouille_ui::tokens::{ControlSize, Space, Width};
use gargouille_ui::{
    AlertVariant, Button, ChoiceCard, DropdownMenu, Item, ItemGroup, ItemSize, Menu, Notification, Toggle, ToggleGroup,
    push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Role, TestSupportExt as _, Window, div};

use super::Settings;
use super::layout::{file_refused, form_section, page, surface};
use crate::app_settings::{Appearance, Density, Theme};
use crate::shared_settings::SharedSettings;
use crate::text;

/// The themes, as the cards show them.
const THEMES: [(Theme, &str); 3] = [
    (Theme::System, "system"),
    (Theme::Light, "light"),
    (Theme::Dark, "dark"),
];

/// The densities, as the toggles show them.
const DENSITIES: [(Density, &str); 2] = [(Density::Comfortable, "comfortable"), (Density::Compact, "compact")];

/// The Appearance page.
pub(super) fn appearance(settings: &Settings, cx: &App) -> AnyElement {
    let shared = settings.app.clone();
    let (appearance, refused) = {
        let shared = shared.read(cx);
        (
            shared.settings().appearance,
            file_refused("appearance-file-refused", shared.file()),
        )
    };
    page(
        "appearance-page",
        text("settings.section.appearance"),
        refused.into_iter().chain([
            theme_section(&shared, appearance),
            layout_section(&shared, appearance, cx),
            language_section(cx),
        ]),
    )
    .into_any_element()
}

/// Makes `change` to the appearance as it is now, in every window, and writes it; a failed write is
/// told (a file this version may not write is said on the page already).
fn change(
    shared: &Entity<SharedSettings>,
    change: impl FnOnce(&mut SharedSettings, &mut Context<SharedSettings>) -> std::io::Result<()>,
    window: &mut Window,
    cx: &mut App,
) {
    let written = shared.update(cx, change);
    if let Err(error) = written
        && shared.read(cx).file().writable()
    {
        tracing::warn!("cannot write settings.toml: {error}");
        let said = rust_i18n::t!("settings.appearance.unwritten", error = error.to_string()).into_owned();
        push_notification(window, cx, Notification::new(AlertVariant::Destructive, said));
    }
}

/// System, Light and Dark, side by side: one is picked.
fn theme_section(shared: &Entity<SharedSettings>, appearance: Appearance) -> AnyElement {
    let label = text("settings.appearance.theme");
    let cards = THEMES.into_iter().map(|(theme, id)| {
        let shared = shared.clone();
        ChoiceCard::new(
            format!("appearance-theme-{id}"),
            text(&format!("settings.appearance.theme.{id}")),
        )
        .selected(appearance.theme == theme)
        .flex_1()
        .on_click(move |window, cx| change(&shared, |shared, cx| shared.set_theme(theme, cx), window, cx))
    });
    form_section(
        "appearance-theme",
        label.clone(),
        div()
            .id("appearance-themes")
            .test_support()
            .role(Role::RadioGroup)
            .aria_label(label)
            .flex()
            .gap(Space::Md)
            .max_w(Width::Dialog)
            .children(cards),
    )
}

/// The density, Comfortable or Compact.
fn layout_section(shared: &Entity<SharedSettings>, appearance: Appearance, cx: &App) -> AnyElement {
    let title = text("settings.appearance.density");
    let shared = shared.clone();
    let toggles = DENSITIES.into_iter().enumerate().fold(
        ToggleGroup::new("appearance-density-choice", title.clone())
            .single(true)
            .segmented(true)
            .outline(true)
            .on_click(move |pressed: &Vec<bool>, window, cx| {
                if let Some(at) = pressed.iter().position(|pressed| *pressed) {
                    let density = DENSITIES[at].0;
                    change(&shared, |shared, cx| shared.set_density(density, cx), window, cx);
                }
            }),
        |group, (index, (density, id))| {
            group.child(
                Toggle::new(
                    ("appearance-density", index),
                    text(&format!("settings.appearance.density.{id}")),
                )
                .checked(appearance.density == density),
            )
        },
    );
    let rows = ItemGroup::new("appearance-layout-rows", text("settings.appearance.layout")).item(
        Item::new("appearance-density")
            .size(ItemSize::Sm)
            .title(title)
            .description(text("settings.appearance.density.description"))
            .action(toggles),
    );
    form_section(
        "appearance-layout",
        text("settings.appearance.layout"),
        surface("appearance-layout", text("settings.appearance.layout"), rows, cx),
    )
}

/// The language: English only for now, so the row is shown disabled, saying more will come.
fn language_section(cx: &App) -> AnyElement {
    let title = text("settings.appearance.language");
    let rows = ItemGroup::new("appearance-language-rows", text("settings.appearance.languages")).item(
        Item::new("appearance-language")
            .size(ItemSize::Sm)
            .title(title)
            .description(text("settings.appearance.language.description"))
            .action(DropdownMenu::new(
                Button::new("appearance-language-value", text("settings.appearance.language.value"))
                    .size(ControlSize::Sm)
                    .disabled(true),
                |_, _| Menu::new(),
            )),
    );
    form_section(
        "appearance-languages",
        text("settings.appearance.languages"),
        surface("appearance-languages", text("settings.appearance.languages"), rows, cx),
    )
}
