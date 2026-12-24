//! The AI providers' page: each provider, where it is, the API forms it speaks with how many
//! models the last test found, what uses it; adding one, and its row's menu. Under them, the
//! model of Gargouille's own calls (the briefs, the suggested actions, the next prompts), chosen
//! among the models the providers list.

use gargouille_engine::{ConfiguredProvider, KNOWN, KnownProvider};
use gargouille_ui::tokens::{ControlSize, Space, Width};
use gargouille_ui::{
    Button, ButtonVariant, DropdownMenu, Empty, Field, IconName, IndexPath, Item, ItemGroup, ItemSize, Label, Menu,
    MenuItem, SearchableListItem as _, SearchableVec, Select, SelectEvent, SelectState, SourceMark,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, SharedString, Subscription, Window, div};

use super::Settings;
use super::components::{column, form_section, page, surface};
use super::components::{eid, note, problem_line};
use super::page::SettingsPageView;
use super::providers::{
    Focus, ModelOption, ProviderCheck, SHOWN_FORMS, SignInState, SigningIn, add_provider, brand,
    confirm_remove_provider, edit_provider, endpoint, form_name, model_options, models, same_model, why_not,
};
use super::setting::Setting;
use crate::text;

/// What can be done to provider `id`, from its row's menu. One the user signed in to (`known`)
/// signs in again and has its key managed at its provider, where one with a typed key replaces
/// it.
fn provider_menu(
    settings: &Entity<Settings>,
    id: &str,
    signed_in: Option<&'static KnownProvider>,
) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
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
        let remove = {
            let (settings, id) = (settings.clone(), id.clone());
            MenuItem::new(text("settings.remove.open"))
                .destructive()
                .on_click(move |_, window, cx| confirm_remove_provider(&settings, &id, window, cx))
        };
        let menu = Menu::new().item(test).item(edit);
        let menu = if let Some(known) = signed_in {
            let again = {
                let settings = settings.clone();
                MenuItem::new(text("settings.provider.sign_in.again")).on_click(move |_, _, cx| {
                    settings.update(cx, |settings, cx| settings.sign_in_provider(known, cx));
                })
            };
            let manage = {
                let (settings, id) = (settings.clone(), id.clone());
                MenuItem::new(rust_i18n::t!("settings.provider.key.manage", provider = known.name).into_owned())
                    .on_click(move |_, window, cx| {
                        settings.update(cx, |settings, cx| settings.manage_key(&id, window, cx));
                    })
            };
            menu.item(again).item(manage)
        } else {
            let (settings, id) = (settings.clone(), id.clone());
            menu.item(
                MenuItem::new(text("settings.provider.key.replace"))
                    .on_click(move |_, window, cx| edit_provider(&settings, &id, Focus::Key, window, cx)),
            )
        };
        menu.separator().item(remove)
    }
}

/// Under the buttons: what signing in does, that the browser is away, or why the last sign-in
/// gave no key. Nothing when no provider is left to sign in to.
fn sign_in_line(settings: &Settings, offered: bool, cx: &App) -> Option<Label> {
    let said = |key: &str, known: &KnownProvider| -> SharedString {
        rust_i18n::t!(key, provider = known.name).into_owned().into()
    };
    match settings.signing_in() {
        Some(SigningIn {
            known,
            state: SignInState::Waiting { .. },
        }) => Some(note(
            "sign-in-waiting".into(),
            said("settings.provider.sign_in.waiting", known),
        )),
        Some(SigningIn {
            state: SignInState::Failed(error),
            ..
        }) => Some(problem_line(
            "sign-in-problem".into(),
            rust_i18n::t!("settings.provider.sign_in.failed", error = error)
                .into_owned()
                .into(),
            cx,
        )),
        None if offered => Some(note("sign-in-about".into(), text("settings.provider.sign_in.about"))),
        None => None,
    }
}

/// The select of the briefs' model, and the options it was last given.
pub(crate) struct ModelSelect {
    state: Entity<SelectState<SearchableVec<ModelOption>>>,
    options: Vec<ModelOption>,
    _confirm: Subscription,
    _follow: Subscription,
}

/// What the briefs' select offers as `settings` stand, and the row to show as chosen.
fn options_of(settings: &Settings) -> (Vec<ModelOption>, Option<IndexPath>) {
    let (options, chosen) = match settings.providers() {
        Some(Ok(providers)) => model_options(providers, &settings.provider_checks, settings.own_model()),
        _ => (Vec::new(), None),
    };
    let index = options
        .iter()
        .position(|option| *option.value() == chosen)
        .filter(|_| !options.is_empty())
        .map(|row| IndexPath::default().row(row));
    (options, index)
}

impl ModelSelect {
    /// The select of the AI providers' page, made with its page: it follows the settings (the
    /// models the providers list, the one chosen) as they change, and writes a choice through
    /// them.
    pub(super) fn new(settings: &Entity<Settings>, window: &mut Window, cx: &mut Context<SettingsPageView>) -> Self {
        let (options, index) = options_of(settings.read(cx));
        let state = cx.new(|cx| {
            SelectState::new(SearchableVec::new(options.clone()), index, window, cx)
                // A gateway lists hundreds of models.
                .searchable(true)
        });
        let confirm = cx.subscribe_in(
            &state,
            window,
            |view: &mut SettingsPageView, _, event: &SelectEvent<SearchableVec<ModelOption>>, window, cx| {
                let SelectEvent::Confirm(Some(choice)) = event else {
                    return;
                };
                view.settings.update(cx, |settings, cx| {
                    if !same_model(settings.own_model(), choice.as_ref()) {
                        settings.choose_model(choice.clone(), window, cx);
                    }
                });
            },
        );
        let follow = cx.observe_in(settings, window, |view: &mut SettingsPageView, settings, window, cx| {
            if let Some(select) = &mut view.model_select {
                select.follow(&settings, window, cx);
            }
        });
        Self {
            state,
            options,
            _confirm: confirm,
            _follow: follow,
        }
    }

    /// Takes the options and the choice `settings` say now, when they changed.
    fn follow(&mut self, settings: &Entity<Settings>, window: &mut Window, cx: &mut App) {
        let (options, index) = options_of(settings.read(cx));
        let changed = self.options != options;
        // The choice confirmed, not the row the keyboard is on.
        let chosen = index.map(|index| options[index.row].value());
        let moved = self.state.read(cx).selected_value() != chosen;
        if !changed && !moved {
            return;
        }
        if changed {
            self.options.clone_from(&options);
        }
        self.state.update(cx, |state, cx| {
            if changed {
                state.set_items(SearchableVec::new(options), window, cx);
            }
            state.set_selected_index(index, window, cx);
        });
    }
}

const MODEL: Setting = Setting::new(
    "brief-model-setting",
    "settings.providers.model",
    "settings.providers.model.words",
);

/// The page's settings: none without an engine to read the providers, or when it cannot. Those it
/// was not asked for yet are, once the page is shown.
pub(super) fn settings_of(settings: &Settings) -> Vec<Setting> {
    match settings.providers() {
        Some(Err(_)) => Vec::new(),
        Some(Ok(_)) | None => settings.engine().map(|_| MODEL).into_iter().collect(),
    }
}

impl SettingsPageView {
    /// Gargouille's own calls: the model writing the briefs, the suggested actions and the next
    /// prompts; none to choose without a provider.
    fn own_calls(&self, cx: &App) -> Option<AnyElement> {
        let select = self.model_select.as_ref()?;
        let label = MODEL.title();
        let description = text("settings.providers.model.description");
        let description: SharedString = match self.settings.read(cx).brief_override() {
            Some(why) => format!("{description} {why}").into(),
            None => description,
        };
        let field = Field::new("brief-model-field", label.clone())
            .description(description)
            .control(
                Select::new("brief-model-select", &select.state, label)
                    .placeholder(text("settings.providers.model.no_provider"))
                    .disabled(select.options.is_empty()),
            );
        Some(form_section(
            "own-section",
            text("settings.providers.own"),
            column().w(Width::ListPane).child(MODEL.part(&self.found, field)),
        ))
    }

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
        let sign_in = self.sign_in_buttons(settings);
        // A sign-in again from a row's menu shows where it stands here too.
        let offered = KNOWN
            .iter()
            .any(|known| known.sign_in.is_some() && settings.signed_in(known).is_none());
        let providers = column()
            .gap(Space::Md)
            .child(list)
            .child(
                div()
                    .flex()
                    .gap(Space::Sm)
                    .child(
                        Button::new("add-provider", text("settings.provider.add.open"))
                            .leading_icon(IconName::Plus)
                            .on_click(move |_, window, cx| add_provider(&entity, window, cx)),
                    )
                    .children(sign_in),
            )
            .children(sign_in_line(settings, offered, cx))
            .into_any_element();
        page(
            "providers-page",
            text("settings.section.providers"),
            &self.found,
            std::iter::once(providers).chain(self.own_calls(cx)),
        )
        .into_any_element()
    }

    /// A "Sign in with …" for each known provider that has a sign-in and no key from one yet,
    /// each with its mark; while one is under way, giving it up.
    fn sign_in_buttons(&self, settings: &Settings) -> Vec<Button> {
        let waiting = match settings.signing_in() {
            Some(SigningIn {
                known,
                state: SignInState::Waiting { .. },
            }) => Some(*known),
            _ => None,
        };
        let mut buttons: Vec<Button> = KNOWN
            .iter()
            .filter(|known| known.sign_in.is_some() && settings.signed_in(known).is_none())
            .map(|known| {
                let entity = self.settings.clone();
                Button::new(
                    eid("sign-in", known.id),
                    rust_i18n::t!("settings.provider.sign_in", provider = known.name).into_owned(),
                )
                .leading(move || SourceMark::new(eid("sign-in-mark", known.id), brand(known)))
                .disabled(waiting.is_some())
                .loading(waiting == Some(known))
                .on_click(move |_, _, cx| entity.update(cx, |settings, cx| settings.sign_in_provider(known, cx)))
            })
            .collect();
        // Giving the sign-in under way up, or putting away why the last one failed.
        let put_away = match settings.signing_in().map(|signing_in| &signing_in.state) {
            Some(SignInState::Waiting { .. }) => Some(("sign-in-cancel", "dialog.cancel")),
            Some(SignInState::Failed(_)) => Some(("sign-in-dismiss", "settings.provider.sign_in.dismiss")),
            None => None,
        };
        if let Some((id, label)) = put_away {
            let entity = self.settings.clone();
            buttons.push(
                Button::new(id, text(label))
                    .variant(ButtonVariant::Ghost)
                    .on_click(move |_, _, cx| entity.update(cx, |settings, cx| settings.cancel_sign_in(cx))),
            );
        }
        buttons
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
        // Its key is the sign-in's while the keychain holds it.
        let signed_in = provider
            .sign_in
            .as_deref()
            .and_then(KnownProvider::by_id)
            .filter(|_| configured.has_key);
        if signed_in.is_some() {
            about.push(text("settings.provider.signed_in").to_string());
        } else if !configured.has_key {
            about.push(text("settings.provider.no_key").to_string());
        }
        let item = Item::new(eid("provider", id)).size(ItemSize::Sm);
        // A provider known by name shows its mark, however its key came.
        let item = match KnownProvider::at(&provider.url) {
            Some(known) => item.media(SourceMark::new(eid("provider-mark", id), brand(known))),
            None => item.media(IconName::Server),
        };
        let item = item.title(provider.name.clone());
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
        let users = settings.provider_users(id, cx);
        let used: SharedString = if users.is_empty() {
            text("settings.provider.not_used")
        } else {
            users.join(", ").into()
        };
        item.on_click(edit)
            .context_menu(provider_menu(&self.settings, id, signed_in))
            .action(note(eid("provider-used", id), used))
            // The menu's button keeps its click: the row's dialog stays closed.
            .action(DropdownMenu::new(
                Button::icon(
                    eid("provider-more", id),
                    IconName::Ellipsis,
                    rust_i18n::t!("settings.provider.more", provider = provider.name).into_owned(),
                )
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm),
                provider_menu(&self.settings, id, signed_in),
            ))
    }
}
