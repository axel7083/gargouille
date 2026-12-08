//! The AI providers' page: each provider, where it is, the API forms it speaks with how many
//! models the last test found, what uses it; adding one, and its row's menu.

use gargouille_engine::ConfiguredProvider;
use gargouille_ui::tokens::{ControlSize, Space};
use gargouille_ui::{
    Button, ButtonVariant, DropdownMenu, Empty, IconName, Item, ItemGroup, ItemSize, Label, Menu, MenuItem,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, SharedString, Window, div};

use super::layout::{column, form_section, page, surface};
use super::page::{eid, note, problem_line};
use super::providers::{
    Focus, ProviderCheck, SHOWN_FORMS, add_provider, confirm_remove_provider, edit_provider, endpoint, form_name,
    models, why_not,
};
use super::{Settings, SettingsPageView};
use crate::text;

/// What can be done to provider `id`, from its row's menu.
fn provider_menu(settings: &Entity<Settings>, id: &str) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
    let (settings, id) = (settings.clone(), id.to_owned());
    move |_, _| {
        let test = {
            let (settings, id) = (settings.clone(), id.clone());
            MenuItem::new(text("settings.check")).on_click(move |_, _, cx| {
                settings.update(cx, |settings, cx| settings.test_provider(&id, cx));
            })
        };
        let edit = {
            let (settings, id) = (settings.clone(), id.clone());
            MenuItem::new(text("settings.provider.edit.open"))
                .on_click(move |_, window, cx| edit_provider(&settings, &id, Focus::Name, window, cx))
        };
        let replace = {
            let (settings, id) = (settings.clone(), id.clone());
            MenuItem::new(text("settings.provider.key.replace"))
                .on_click(move |_, window, cx| edit_provider(&settings, &id, Focus::Key, window, cx))
        };
        let remove = {
            let (settings, id) = (settings.clone(), id.clone());
            MenuItem::new(text("settings.remove.open"))
                .destructive()
                .on_click(move |_, window, cx| confirm_remove_provider(&settings, &id, window, cx))
        };
        Menu::new().item(test).item(edit).item(replace).separator().item(remove)
    }
}

impl SettingsPageView {
    /// The AI providers, each with what its last test found; adding one.
    pub(super) fn providers(&self, settings: &Settings, cx: &App) -> AnyElement {
        if settings.engine().is_none() {
            return Empty::new(
                "providers-no-engine",
                IconName::CircleAlert,
                text("settings.providers.no_engine"),
            )
            .into_any_element();
        }
        let list = match settings.providers() {
            None => Label::secondary(text("settings.providers.reading"))
                .id("providers-reading")
                .into_any_element(),
            Some(Err(error)) => {
                return Empty::new(
                    "providers-unreadable",
                    IconName::CircleAlert,
                    text("settings.providers.unreadable"),
                )
                .description(error.clone())
                .into_any_element();
            }
            Some(Ok(providers)) if providers.is_empty() => Label::secondary(text("settings.providers.none"))
                .id("providers-none")
                .into_any_element(),
            Some(Ok(providers)) => {
                let rows = providers.iter().fold(
                    ItemGroup::new("providers", text("settings.section.providers")),
                    |group, provider| group.item(self.provider_row(settings, provider, cx)),
                );
                surface("providers", text("settings.section.providers"), rows, cx)
            }
        };
        let entity = self.settings.clone();
        page(
            "providers-page",
            text("settings.section.providers"),
            [form_section(
                "providers-section",
                text("settings.section.providers"),
                column().gap(Space::Md).child(list).child(
                    div().flex().child(
                        Button::new("add-provider", text("settings.provider.add.open"))
                            .leading_icon(IconName::Plus)
                            .on_click(move |_, window, cx| add_provider(&entity, window, cx)),
                    ),
                ),
            )],
        )
        .into_any_element()
    }

    /// One provider's row: its name; where it is, the forms it speaks with their models, whether
    /// it takes a key, or why the last test found nothing; what uses it. A click edits it.
    fn provider_row(&self, settings: &Settings, configured: &ConfiguredProvider, cx: &App) -> Item {
        let provider = &configured.provider;
        let id = provider.id.as_str();
        let check = settings.provider_check(id);
        let test = match check {
            Some(ProviderCheck::Tested(test)) => Some(test),
            _ => None,
        };
        let mut about = vec![endpoint(&provider.url)];
        for form in SHOWN_FORMS {
            match test.map(|test| test.form(form)) {
                Some(gargouille_engine::FormTest::Speaks { models: found }) => {
                    about.push(format!("{}, {}", form_name(form), models(found.len())));
                }
                // What it is recorded as speaking, until a test says how many models.
                None if provider.forms.contains(&form) => about.push(form_name(form).to_string()),
                _ => {}
            }
        }
        if !configured.has_key {
            about.push(text("settings.provider.no_key").to_string());
        }
        let item = Item::new(eid("provider", id))
            .size(ItemSize::Sm)
            .media(IconName::Server)
            .title(provider.name.clone());
        let item = match check {
            Some(ProviderCheck::Tested(test)) if test.forms().is_empty() => {
                let line: SharedString = format!("{} · {}", endpoint(&provider.url), why_not(test)).into();
                item.description_element(problem_line(eid("provider-problem", id), line, cx))
            }
            Some(ProviderCheck::Failed(error)) => {
                item.description_element(problem_line(eid("provider-problem", id), error.clone(), cx))
            }
            Some(ProviderCheck::Testing) => {
                about.push(text("settings.provider.testing").to_string());
                item.description(about.join(" · "))
            }
            _ => item.description(about.join(" · ")),
        };
        let edit = {
            let (settings, id) = (self.settings.clone(), id.to_owned());
            move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
                edit_provider(&settings, &id, Focus::Name, window, cx);
            }
        };
        item.on_click(edit)
            .context_menu(provider_menu(&self.settings, id))
            // Nothing uses a provider yet: agents choose one with #264 and #265, briefs with #41.
            .action(note(eid("provider-used", id), text("settings.provider.not_used")))
            // The menu's button keeps its click: the row's dialog stays closed.
            .action(DropdownMenu::new(
                Button::icon(
                    eid("provider-more", id),
                    IconName::Ellipsis,
                    rust_i18n::t!("settings.provider.more", provider = provider.name).into_owned(),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm),
                provider_menu(&self.settings, id),
            ))
    }
}
