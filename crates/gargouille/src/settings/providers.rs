//! The AI providers in the settings: what `providers.toml` lists and which keys the keychain
//! holds, as the running engine reads them; each tested once per engine (the API forms it speaks,
//! with how many models); adding and editing one in a dialog, testing it before; removing one.
//! Every change goes through the engine, which keeps the file and the keychain together.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gargouille_engine::{
    ApiForm, ApiKey, ConfiguredProvider, Engine, FormTest, KeyChange, KnownProvider, ModelChoice, NewProvider,
    ProviderTest, Role, normalize_url,
};
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use gargouille_ui::{
    AlertDialog, AlertVariant, Button, Checkbox, Dialog, Field, IconName, Input, InputEvent, InputState, Label,
    Notification, SearchableListItem, close_dialog, open_alert_dialog, open_dialog, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Entity, Focusable as _, SharedString, Subscription, Task, WeakEntity, Window, div,
};

use super::Settings;
use super::feeds::id_from;
use super::layout::column;
use crate::open_tabs::{Section, SettingsPage};
use crate::text;

/// The API forms in the order they are shown, as the mockups show them: Anthropic's first.
pub(super) const SHOWN_FORMS: [ApiForm; 2] = [ApiForm::Anthropic, ApiForm::OpenAi];

/// What a test of a provider said, asked to the running engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum ProviderCheck {
    /// Being asked.
    Testing,
    /// What it found, form by form.
    Tested(ProviderTest),
    /// The engine could not test it: why.
    Failed(SharedString),
}

/// An API form's name: "OpenAI API".
pub(super) fn form_name(form: ApiForm) -> SharedString {
    text(match form {
        ApiForm::OpenAi => "settings.provider.form.openai",
        ApiForm::Anthropic => "settings.provider.form.anthropic",
    })
}

/// "1 model", "13 models".
pub(super) fn models(count: usize) -> String {
    if count == 1 {
        rust_i18n::t!("settings.provider.models.one", count = count).into_owned()
    } else {
        rust_i18n::t!("settings.provider.models.other", count = count).into_owned()
    }
}

/// What a test found for a form, in a few words: "13 models", "the key was refused".
pub(super) fn form_said(test: &FormTest) -> String {
    match test {
        FormTest::Speaks { models: found } => models(found.len()),
        FormTest::KeyRefused { .. } => text("settings.provider.test.key_refused").to_string(),
        FormTest::NotFound => text("settings.provider.test.not_found").to_string(),
        FormTest::RateLimited => text("settings.provider.test.rate_limited").to_string(),
        FormTest::Unreachable { message } => {
            rust_i18n::t!("settings.provider.test.unreachable", error = message).into_owned()
        }
        FormTest::Unexpected { message } => {
            rust_i18n::t!("settings.provider.test.unexpected", error = message).into_owned()
        }
        FormTest::NotTried { message } => {
            rust_i18n::t!("settings.provider.test.not_tried", error = message).into_owned()
        }
    }
}

/// Why a provider speaks no form, from what the test found: the most telling form's reason (a
/// refused key before a listing not found).
pub(super) fn why_not(test: &ProviderTest) -> String {
    let rank = |found: &FormTest| match found {
        FormTest::KeyRefused { .. } => 0,
        FormTest::NotTried { .. } => 1,
        FormTest::Unreachable { .. } => 2,
        FormTest::RateLimited => 3,
        FormTest::Unexpected { .. } => 4,
        FormTest::NotFound | FormTest::Speaks { .. } => 5,
    };
    SHOWN_FORMS
        .into_iter()
        .map(|form| test.form(form))
        .min_by_key(|found| rank(found))
        .map_or_else(String::new, form_said)
}

/// Where a provider is, without its scheme: `https://llm.example.com` → `llm.example.com`.
pub(super) fn endpoint(url: &str) -> String {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    rest.trim_end_matches('/').to_owned()
}

/// A model the briefs' select offers: "Acme gateway · claude-b"; or none, "None".
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ModelOption {
    title: SharedString,
    choice: Option<ModelChoice>,
}

impl SearchableListItem for ModelOption {
    type Value = Option<ModelChoice>;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.choice
    }
}

/// A model chosen while another is written (none: "None"), written next.
#[derive(Debug)]
pub(super) struct Queued(Option<ModelChoice>);

/// Whether `a` and `b` are the same model of the same provider (the form and the tokens aside).
pub(super) fn same_model(a: Option<&ModelChoice>, b: Option<&ModelChoice>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.provider == b.provider && a.model == b.model,
        (None, None) => true,
        _ => false,
    }
}

/// What the briefs' select offers: none first, then each provider's models, in the providers'
/// order, as its last test listed them form by form (a model listed in two forms once, in the
/// first); `chosen` among them even when no test lists it. Also the option to show as chosen.
pub(super) fn model_options(
    providers: &[ConfiguredProvider],
    checks: &HashMap<String, ProviderCheck>,
    chosen: Option<&ModelChoice>,
) -> (Vec<ModelOption>, Option<ModelChoice>) {
    if providers.is_empty() {
        // Nothing to choose from: the select says so.
        return (Vec::new(), None);
    }
    let mut options = vec![ModelOption {
        title: text("settings.providers.model.none"),
        choice: None,
    }];
    let mut shown = None;
    for configured in providers {
        let provider = &configured.provider;
        let mut listed: Vec<ModelChoice> = Vec::new();
        if let Some(ProviderCheck::Tested(test)) = checks.get(&provider.id) {
            let mut seen = HashSet::new();
            for form in SHOWN_FORMS {
                let FormTest::Speaks { models: found } = test.form(form) else {
                    continue;
                };
                for model in found {
                    if seen.insert(model.as_str()) {
                        listed.push(ModelChoice {
                            provider: provider.id.clone(),
                            model: model.clone(),
                            form: Some(form),
                            max_tokens: None,
                        });
                    }
                }
            }
        }
        if let Some(chosen) = chosen.filter(|chosen| chosen.provider == provider.id) {
            match listed.iter().position(|listed| same_model(Some(listed), Some(chosen))) {
                // As written: choosing it again writes nothing.
                Some(at) => listed[at] = chosen.clone(),
                None => listed.push(chosen.clone()),
            }
            shown = Some(chosen.clone());
        }
        options.extend(listed.into_iter().map(|choice| ModelOption {
            title: format!("{} · {}", provider.name, choice.model).into(),
            choice: Some(choice),
        }));
    }
    (options, shown)
}

impl Settings {
    /// The AI providers as the running engine read them, or why they could not be; `None` until
    /// it answered.
    pub(super) fn providers(&self) -> Option<&Result<Vec<ConfiguredProvider>, SharedString>> {
        self.providers.as_ref()
    }

    /// The provider `id`, if it was listed.
    pub(super) fn provider(&self, id: &str) -> Option<&ConfiguredProvider> {
        self.providers
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|provider| provider.provider.id == id)
    }

    /// What the last test of provider `id` said.
    pub(super) fn provider_check(&self, id: &str) -> Option<&ProviderCheck> {
        self.provider_checks.get(id)
    }

    /// Asks the running engine for the providers again; each one not tested yet with this engine
    /// is tested once they are listed.
    fn list_providers(&mut self, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else { return };
        let (call, models) = (engine.providers(), engine.models());
        self.listing_providers = Some(cx.spawn(async move |settings, cx| {
            let listed = call.await.map_err(|error| SharedString::from(error.to_string()));
            let models = models.await;
            let _ = settings.update(cx, |settings, cx| {
                match models {
                    Ok(models) => settings.models = models,
                    // The providers say why the file cannot be read.
                    Err(error) => tracing::warn!("cannot read the models of providers.toml: {error}"),
                }
                let untested: Vec<String> = listed.as_ref().map_or_else(
                    |_| Vec::new(),
                    |providers| {
                        providers
                            .iter()
                            .map(|provider| provider.provider.id.clone())
                            .filter(|id| !settings.provider_checks.contains_key(id))
                            .collect()
                    },
                );
                settings.providers = Some(listed);
                settings.listing_providers = None;
                for id in untested {
                    settings.test_provider(&id, cx);
                }
                cx.notify();
            });
        }));
    }

    /// The AI providers' page, or an agent's (which offers the providers it can use), is shown:
    /// they are listed and tested, once per engine.
    pub(super) fn providers_once(&mut self, page: &SettingsPage, cx: &mut Context<Self>) {
        let shows = matches!(
            page,
            SettingsPage::Section(Section::Providers | Section::Agents) | SettingsPage::Agent(_)
        );
        if shows && self.providers.is_none() && self.listing_providers.is_none() {
            self.list_providers(cx);
        }
    }

    /// What the select shows: the choice being written or waiting to be, else `[models]`'s
    /// default as written.
    pub(super) fn own_model(&self) -> Option<&ModelChoice> {
        match (&self.queued_model, &self.choosing_model) {
            (Some(Queued(choice)), _) | (None, Some((choice, _))) => choice.as_ref(),
            (None, None) => self.models.default.as_ref(),
        }
    }

    /// The model the briefs take as `providers.toml` is written: their own, when `[models]` gives
    /// them one; else the default; none when they are off. A choice not written yet is not
    /// theirs: what says what uses a provider follows the file, not the select.
    fn brief_model(&self) -> Option<&ModelChoice> {
        self.models.for_role(Role::Brief)
    }

    /// Why the briefs do not take the model of the select, when they do not: a model of their
    /// own in `providers.toml`, or theirs left out there.
    pub(super) fn brief_override(&self) -> Option<SharedString> {
        if self.models.off.contains(&Role::Brief) {
            return Some(text("settings.providers.model.brief_off"));
        }
        let own = self.models.roles.get(&Role::Brief)?;
        let provider = self
            .provider(&own.provider)
            .map_or(own.provider.as_str(), |provider| provider.provider.name.as_str());
        Some(
            rust_i18n::t!(
                "settings.providers.model.brief_own",
                model = format!("{provider} · {}", own.model)
            )
            .into_owned()
            .into(),
        )
    }

    /// Whether removing provider `id` turns the briefs off. A prediction: a choice being written,
    /// or waiting to be, lands first (the engine makes one change of `providers.toml` at a time,
    /// in order), so it counts, as [`Self::own_model`] says. The briefs are on, and every model
    /// they could take then names it (its models go with it).
    pub(super) fn briefs_off_without(&self, id: &str) -> bool {
        if self.models.off.contains(&Role::Brief) {
            return false;
        }
        let own = self.models.roles.get(&Role::Brief);
        let default = self.own_model();
        if own.or(default).is_none() {
            return false;
        }
        let elsewhere = |choice: Option<&ModelChoice>| choice.is_some_and(|choice| choice.provider != id);
        !elsewhere(own) && !elsewhere(default)
    }

    /// What uses provider `id`: the briefs, when their model is one of its; the agents reaching
    /// their model through it.
    pub(super) fn provider_users(&self, id: &str) -> Vec<String> {
        let briefs = self
            .brief_model()
            .filter(|choice| choice.provider == id)
            .map(|_| text("settings.provider.used.briefs").to_string());
        briefs
            .into_iter()
            .chain(
                self.agents()
                    .iter()
                    .filter(|agent| agent.provider.as_deref() == Some(id))
                    .map(|agent| agent.name.clone()),
            )
            .collect()
    }

    /// Sets the model of Gargouille's own calls (`[models]`'s default, which the briefs, the
    /// suggested actions and the next prompts take) to `choice`, or removes it (none), through
    /// the engine: the briefs follow at once.
    /// One write at a time: a choice made while one is written waits for it, the last one
    /// only, so that the file ends with the last choice.
    pub(super) fn choose_model(&mut self, choice: Option<ModelChoice>, window: &mut Window, cx: &mut Context<Self>) {
        if self.choosing_model.is_some() {
            self.queued_model = Some(Queued(choice));
            cx.notify();
            return;
        }
        self.write_model(choice, window, cx);
    }

    fn write_model(&mut self, choice: Option<ModelChoice>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else { return };
        let call = engine.set_model(None, choice.clone());
        let written_choice = choice.clone();
        let task = cx.spawn_in(window, async move |settings, cx| {
            let written = call.await;
            let _ = settings.update_in(cx, |settings, window, cx| {
                match written {
                    // As the file says now: shown until the models are read again.
                    Ok(()) => settings.models.default = written_choice,
                    Err(error) => push_notification(
                        window,
                        cx,
                        Notification::new(AlertVariant::Destructive, error.to_string()),
                    ),
                }
                settings.choosing_model = None;
                match settings.queued_model.take() {
                    Some(Queued(next)) if !same_model(next.as_ref(), settings.models.default.as_ref()) => {
                        settings.write_model(next, window, cx);
                    }
                    _ => settings.list_providers(cx),
                }
                cx.notify();
            });
        });
        self.choosing_model = Some((choice, task));
        cx.notify();
    }

    /// Tests provider `id` with its stored key: the "Test connection". The forms it found are
    /// recorded by the engine.
    pub fn test_provider(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else {
            self.provider_checks.insert(
                id.to_owned(),
                ProviderCheck::Failed(text("settings.provider.test.no_engine")),
            );
            cx.notify();
            return;
        };
        let call = engine.test_provider(id.to_owned());
        let key = id.to_owned();
        let task = cx.spawn(async move |settings, cx| {
            let outcome = call.await;
            let _ = settings.update(cx, |settings, cx| {
                let check = match outcome {
                    Ok(test) => {
                        // What the engine recorded: an edit starts from it, not from the list as
                        // it was read.
                        if let Some(Ok(providers)) = &mut settings.providers
                            && let Some(listed) = providers.iter_mut().find(|listed| listed.provider.id == key)
                        {
                            listed.provider.forms = test.recorded(&listed.provider.forms);
                        }
                        ProviderCheck::Tested(test)
                    }
                    Err(error) => ProviderCheck::Failed(error.to_string().into()),
                };
                settings.provider_testing.remove(&key);
                settings.provider_checks.insert(key, check);
                cx.notify();
            });
        });
        self.provider_checks.insert(id.to_owned(), ProviderCheck::Testing);
        self.provider_testing.insert(id.to_owned(), task);
        cx.notify();
    }

    /// Provider `id` was added or changed, `test` being what the dialog's test found for it as
    /// saved (none: it is tested again once listed).
    fn provider_saved(&mut self, id: &str, test: Option<ProviderTest>, cx: &mut Context<Self>) {
        self.provider_testing.remove(id);
        match test {
            Some(test) => {
                self.provider_checks.insert(id.to_owned(), ProviderCheck::Tested(test));
            }
            None => {
                self.provider_checks.remove(id);
            }
        }
        self.list_providers(cx);
        // What the agents through it said is of the provider as it was: asked again.
        let through: Vec<String> = self
            .agents()
            .iter()
            .filter(|agent| agent.provider.as_deref() == Some(id))
            .map(|agent| agent.id.clone())
            .filter(|agent| self.agent_checks.contains_key(agent))
            .collect();
        for agent in through {
            self.check_agent(&agent, cx);
        }
    }

    /// The sign-in under way, or why the last one gave no key.
    pub(super) fn signing_in(&self) -> Option<&SigningIn> {
        self.signing_in.as_ref()
    }

    /// The provider whose key a sign-in to `known` gave, if the keychain still holds it.
    pub(super) fn signed_in(&self, known: &KnownProvider) -> Option<&ConfiguredProvider> {
        self.providers
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|configured| configured.has_key && configured.provider.sign_in.as_deref() == Some(known.id))
    }

    /// Signs in to `known`: the engine listens on this machine, the browser opens the provider's
    /// page, and the key it gives once the user approved is stored as a provider's. A sign-in
    /// already under way is replaced (its listener closes).
    pub fn sign_in_provider(&mut self, known: &'static KnownProvider, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else { return };
        let start = engine.sign_in_provider(known.id.to_owned());
        let task = cx.spawn(async move |settings, cx| {
            let signed_in = async {
                let sign_in = start.await?;
                // Kept while the browser is away: dropping it closes the listener.
                let _ = settings.update(cx, |_, cx| cx.open_url(&sign_in.url));
                sign_in.done.await
            }
            .await;
            let _ = settings.update(cx, |settings, cx| {
                match signed_in {
                    Ok(id) => {
                        settings.signing_in = None;
                        settings.provider_saved(&id, None, cx);
                    }
                    Err(error) => {
                        settings.signing_in = Some(SigningIn {
                            known,
                            state: SignInState::Failed(error.to_string().into()),
                        });
                    }
                }
                cx.notify();
            });
        });
        self.signing_in = Some(SigningIn {
            known,
            state: SignInState::Waiting { _task: task },
        });
        cx.notify();
    }

    /// Gives the sign-in under way up, and forgets why the last one failed.
    pub fn cancel_sign_in(&mut self, cx: &mut Context<Self>) {
        self.signing_in = None;
        cx.notify();
    }

    /// Opens the page where the user manages (revokes) the key provider `id` signed in for.
    pub fn manage_key(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else { return };
        let call = engine.provider_key_page(id.to_owned());
        self.opening_key_page = Some(cx.spawn_in(window, async move |settings, cx| {
            let page = call.await;
            let _ = cx.update(|window, cx| match page {
                Ok(Some(page)) => cx.open_url(&page),
                // Its key went since it was listed: the row says so once read again.
                Ok(None) => {
                    let _ = settings.update(cx, |settings, cx| settings.list_providers(cx));
                }
                Err(error) => push_notification(
                    window,
                    cx,
                    Notification::new(AlertVariant::Destructive, error.to_string()),
                ),
            });
        }));
    }

    /// Removes provider `id`, and its key, through the engine.
    fn remove_provider(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else { return };
        let call = engine.remove_provider(id.to_owned());
        let key = id.to_owned();
        self.removing_provider = Some(cx.spawn_in(window, async move |settings, cx| {
            let removed = call.await;
            let _ = settings.update_in(cx, |settings, window, cx| {
                settings.removing_provider = None;
                match removed {
                    Ok(()) => {
                        settings.provider_checks.remove(&key);
                        settings.provider_testing.remove(&key);
                    }
                    Err(error) => push_notification(
                        window,
                        cx,
                        Notification::new(AlertVariant::Destructive, error.to_string()),
                    ),
                }
                settings.list_providers(cx);
            });
        }));
    }
}

/// Asks before removing provider `id` from `settings`, then removes it and its key.
pub fn confirm_remove_provider(settings: &Entity<Settings>, id: &str, window: &mut Window, cx: &mut App) {
    let name = settings
        .read(cx)
        .provider(id)
        .map_or_else(|| id.to_owned(), |provider| provider.provider.name.clone());
    let mut description = text("settings.provider.remove.description").to_string();
    // Removing it here never revokes a key its provider minted: only its owner can, there.
    let signed_in = settings
        .read(cx)
        .provider(id)
        // Without its key, there is nothing to manage there, and no menu entry to point at.
        .filter(|provider| provider.has_key)
        .and_then(|provider| provider.provider.sign_in.as_deref())
        .and_then(KnownProvider::by_id);
    if let Some(known) = signed_in {
        description.push(' ');
        description.push_str(&rust_i18n::t!(
            "settings.provider.remove.signed_in",
            provider = known.name
        ));
    }
    if settings.read(cx).briefs_off_without(id) {
        description.push(' ');
        description.push_str(&text("settings.provider.remove.briefs"));
    }
    let description: SharedString = description.into();
    let (settings, id) = (settings.downgrade(), id.to_owned());
    open_alert_dialog(window, cx, move |_, _| {
        let (settings, id) = (settings.clone(), id.clone());
        AlertDialog::new(
            rust_i18n::t!("settings.provider.remove.title", provider = name).into_owned(),
            description.clone(),
            text("settings.remove.ok"),
            text("dialog.cancel"),
        )
        .destructive()
        .on_confirm(move |window, cx| {
            let _ = settings.update(cx, |settings, cx| settings.remove_provider(&id, window, cx));
        })
    });
}

/// A sign-in to a known provider in the browser.
pub(crate) struct SigningIn {
    /// The provider signed in to.
    pub(super) known: &'static KnownProvider,
    /// Where it stands.
    pub(super) state: SignInState,
}

/// Where a sign-in stands.
pub(crate) enum SignInState {
    /// The browser is at the provider's page.
    Waiting {
        /// Held: dropping it gives the sign-in up.
        _task: Task<()>,
    },
    /// It gave no key: why.
    Failed(SharedString),
}

/// How `known` looks, for what draws a mark.
pub(super) fn brand(known: &KnownProvider) -> gargouille_model::SourceIdentity {
    gargouille_model::SourceIdentity {
        id: known.id,
        name: known.name,
        mark: known.mark,
        color_light: known.color_light,
        color_dark: known.color_dark,
        reactions: &[],
    }
}

// Adding and editing a provider.

/// What the dialog is for.
enum Mode {
    /// A new provider.
    Add,
    /// Provider `id`, as listed: its URL, the forms recorded, whether it has a key.
    Edit {
        id: String,
        url: String,
        forms: Vec<ApiForm>,
        has_key: bool,
        /// The known provider its key was signed in for: its URL and key are the sign-in's, only
        /// its name is the user's.
        signed_in: Option<&'static KnownProvider>,
    },
}

/// What the dialog's test said of the provider as the form describes it.
enum Tested {
    Found(ProviderTest),
    Failed(SharedString),
}

/// The "add a provider" (or "edit") dialog's state. It holds the key only in its field: it is
/// never shown again once typed, nor printed.
struct ProviderForm {
    settings: WeakEntity<Settings>,
    engine: Option<Arc<Engine>>,
    mode: Mode,
    /// The stored key is to be removed: the provider takes none.
    remove_key: bool,
    name: Entity<InputState>,
    url: Entity<InputState>,
    key: Entity<InputState>,
    name_error: Option<SharedString>,
    url_error: Option<SharedString>,
    key_error: Option<SharedString>,
    /// What went wrong saving.
    error: Option<SharedString>,
    tested: Option<Tested>,
    testing: Option<Task<()>>,
    saving: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

/// What a test or a save is asked with: the fields, checked.
struct Described {
    name: String,
    /// As stored: without `/v1`.
    url: String,
    /// The key typed, if any.
    key: Option<ApiKey>,
}

impl ProviderForm {
    /// The form changed: what a test said no longer holds.
    fn forget_test(&mut self, cx: &mut Context<Self>) {
        self.tested = None;
        self.testing = None;
        self.key_error = None;
        cx.notify();
    }

    /// The fields, checked (the name only when `named`); `None` with the reasons shown.
    fn described(&mut self, named: bool, cx: &mut Context<Self>) -> Option<Described> {
        let name = self.name.read(cx).value().trim().to_owned();
        let url = self.url.read(cx).value().trim().to_owned();
        let key = self.key.read(cx).value().trim().to_owned();
        self.name_error = (named && name.is_empty()).then(|| text("settings.provider.error.name"));
        let url = normalize_url(&url).map_err(|error| SharedString::from(error.to_string()));
        self.url_error = url.as_ref().err().cloned();
        self.key_error = None;
        self.error = None;
        cx.notify();
        let url = url.ok()?;
        // A new address never goes with the old address's key: it is typed again.
        if let Mode::Edit {
            url: stored,
            has_key: true,
            ..
        } = &self.mode
            && *stored != url
            && key.is_empty()
            && !self.remove_key
        {
            self.key_error = Some(text("settings.provider.error.key_again"));
            return None;
        }
        if self.name_error.is_some() {
            return None;
        }
        Some(Described {
            name,
            url,
            key: (!key.is_empty() && !self.remove_key).then(|| ApiKey::new(key)),
        })
    }

    /// The forms to record. At the stored address: what was recorded, as the test changed it (a
    /// form it could not ask stays as it was). Elsewhere: what the test found.
    fn forms(&self, url: &str) -> Vec<ApiForm> {
        let found = match &self.tested {
            Some(Tested::Found(test)) => Some(test),
            _ => None,
        };
        match (&self.mode, found) {
            (Mode::Edit { url: stored, forms, .. }, Some(test)) if stored == url => test.recorded(forms),
            (Mode::Edit { url: stored, forms, .. }, None) if stored == url => forms.clone(),
            (_, Some(test)) => test.forms(),
            (_, None) => Vec::new(),
        }
    }
}

/// Tests the provider `form` describes, as it is; nothing is written, unless it is a provider
/// already saved tested as it is (the engine then records the forms it found).
fn test(form: &Entity<ProviderForm>, window: &mut Window, cx: &mut App) {
    if form.read(cx).testing.is_some() || form.read(cx).saving.is_some() {
        return;
    }
    let Some(described) = form.update(cx, |form, cx| form.described(false, cx)) else {
        window.refresh();
        return;
    };
    let state = form.read(cx);
    let Some(engine) = state.engine.clone() else {
        form.update(cx, |form, cx| {
            form.tested = Some(Tested::Failed(text("settings.provider.test.no_engine")));
            cx.notify();
        });
        window.refresh();
        return;
    };
    let call = match &state.mode {
        Mode::Edit { id, url, .. } if *url == described.url && described.key.is_none() && !state.remove_key => {
            engine.test_provider(id.clone())
        }
        _ => engine.test_new_provider(described.url, described.key),
    };
    let weak = form.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let tested = match call.await {
            Ok(test) => Tested::Found(test),
            Err(error) => Tested::Failed(error.to_string().into()),
        };
        let _ = cx.update(|window, cx| {
            let _ = weak.update(cx, |form, cx| {
                form.testing = None;
                form.tested = Some(tested);
                cx.notify();
            });
            window.refresh();
        });
    });
    form.update(cx, |form, cx| {
        form.tested = None;
        form.testing = Some(task);
        cx.notify();
    });
    window.refresh();
}

/// Saves the provider `form` describes through the engine (its key to the keychain), then closes
/// the dialog; or says why not, the dialog staying open.
fn submit(form: &Entity<ProviderForm>, window: &mut Window, cx: &mut App) {
    if form.read(cx).saving.is_some() {
        return;
    }
    let Some(described) = form.update(cx, |form, cx| form.described(true, cx)) else {
        window.refresh();
        return;
    };
    let state = form.read(cx);
    let Some(engine) = state.engine.clone() else {
        form.update(cx, |form, cx| {
            form.error = Some(text("settings.provider.test.no_engine"));
            cx.notify();
        });
        window.refresh();
        return;
    };
    let forms = state.forms(&described.url);
    let test = match &state.tested {
        Some(Tested::Found(test)) => Some(test.clone()),
        _ => None,
    };
    let Described { name, url, key } = described;
    let edited = match &state.mode {
        Mode::Add => None,
        Mode::Edit { id, .. } => Some(id.clone()),
    };
    let key_change = match key {
        Some(key) => KeyChange::Replace(key),
        None if state.remove_key => KeyChange::Remove,
        None => KeyChange::Keep,
    };
    let (settings, weak) = (state.settings.clone(), form.downgrade());
    let task = window.spawn(cx, async move |cx| {
        let saved = async {
            let Some(id) = edited else {
                // The ids taken as the file is now: another may have come since the dialog opened.
                let taken: Vec<String> = engine
                    .providers()
                    .await?
                    .into_iter()
                    .map(|listed| listed.provider.id)
                    .collect();
                let id = id_from(&name, "provider", &taken);
                let key = match key_change {
                    KeyChange::Replace(key) => Some(key),
                    KeyChange::Keep | KeyChange::Remove => None,
                };
                let provider = NewProvider {
                    id: id.clone(),
                    name,
                    url,
                    forms,
                };
                engine.add_provider(provider, key).await?;
                return Ok(id);
            };
            let provider = NewProvider {
                id: id.clone(),
                name,
                url,
                forms,
            };
            engine.edit_provider(provider, key_change).await?;
            Ok::<_, gargouille_engine::Error>(id)
        }
        .await
        .map_err(|error| SharedString::from(error.to_string()));
        let _ = cx.update(|window, cx| {
            let _ = weak.update(cx, |form, cx| {
                form.saving = None;
                form.error = saved.as_ref().err().cloned();
                cx.notify();
            });
            if let Ok(id) = &saved {
                let _ = settings.update(cx, |settings, cx| settings.provider_saved(id, test, cx));
                close_dialog(window, cx);
            }
            window.refresh();
        });
    });
    form.update(cx, |form, cx| {
        form.saving = Some(task);
        cx.notify();
    });
    window.refresh();
}

/// Which field has the focus when the dialog opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// The name, the first field.
    Name,
    /// The key: "Replace key…".
    Key,
}

/// Opens the "add a provider" dialog; once added, the provider is in `providers.toml` and its key
/// in the keychain.
pub fn add_provider(settings: &Entity<Settings>, window: &mut Window, cx: &mut App) {
    open_form(settings, Mode::Add, Focus::Name, window, cx);
}

/// Opens the dialog editing provider `id`, `focus` in it; its key stays unless another is typed.
pub fn edit_provider(settings: &Entity<Settings>, id: &str, focus: Focus, window: &mut Window, cx: &mut App) {
    let Some(provider) = settings.read(cx).provider(id).cloned() else {
        return;
    };
    let mode = Mode::Edit {
        id: provider.provider.id.clone(),
        url: provider.provider.url.clone(),
        forms: provider.provider.forms.clone(),
        has_key: provider.has_key,
        signed_in: provider
            .provider
            .sign_in
            .as_deref()
            .and_then(KnownProvider::by_id)
            .filter(|_| provider.has_key),
    };
    open_form(settings, mode, focus, window, cx);
}

fn open_form(settings: &Entity<Settings>, mode: Mode, focus: Focus, window: &mut Window, cx: &mut App) {
    let (engine, existing) = {
        let settings = settings.read(cx);
        let existing = match &mode {
            Mode::Edit { id, .. } => settings.provider(id).map(|provider| provider.provider.name.clone()),
            Mode::Add => None,
        };
        (settings.engine(), existing)
    };
    let (stored_url, has_key) = match &mode {
        Mode::Edit { url, has_key, .. } => (url.clone(), *has_key),
        Mode::Add => (String::new(), false),
    };
    let name_value = existing.clone().unwrap_or_default();
    let name = cx.new(|cx| InputState::new(window, cx).default_value(name_value));
    let url = cx.new(|cx| InputState::new(window, cx).default_value(stored_url));
    let key = cx.new(|cx| {
        let key = InputState::new(window, cx).masked(true);
        if has_key {
            key.placeholder(text("settings.provider.key.unchanged"))
        } else {
            key
        }
    });
    let form = cx.new(|cx| {
        let forget =
            |form: &mut ProviderForm, _: Entity<InputState>, event: &InputEvent, cx: &mut Context<ProviderForm>| {
                if matches!(event, InputEvent::Change) {
                    form.forget_test(cx);
                }
            };
        let subscriptions = vec![cx.subscribe(&url, forget), cx.subscribe(&key, forget)];
        ProviderForm {
            settings: settings.downgrade(),
            engine,
            mode,
            remove_key: false,
            name: name.clone(),
            url,
            key: key.clone(),
            name_error: None,
            url_error: None,
            key_error: None,
            error: None,
            tested: None,
            testing: None,
            saving: None,
            _subscriptions: subscriptions,
        }
    });
    let editing = existing.is_some();
    let title: SharedString = match &existing {
        Some(name) => rust_i18n::t!("settings.provider.edit.title", provider = name)
            .into_owned()
            .into(),
        None => text("settings.provider.add.title"),
    };
    open_dialog(window, cx, move |_, cx| {
        let (body, save) = (form.clone(), form.clone());
        let saving = form.read(cx).saving.is_some();
        let dialog = Dialog::new(title.clone());
        let dialog = if editing {
            dialog
        } else {
            dialog.description(text("settings.provider.add.description"))
        };
        let action = match (editing, saving) {
            (_, true) => "settings.provider.saving",
            (true, false) => "settings.provider.edit.save",
            (false, false) => "settings.add.button",
        };
        dialog
            .body(move |_, cx| render_form(&body, cx))
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .checked_action(text(action), true, move |_, window, cx| {
                submit(&save, window, cx);
                false
            })
    });
    let focused = match focus {
        Focus::Name => name,
        Focus::Key => key,
    };
    let handle = focused.read(cx).focus_handle(cx);
    window.focus(&handle, cx);
}

/// One line of a test: an API form, and what it found.
fn tested_line(form: ApiForm, found: &FormTest, cx: &App) -> AnyElement {
    let (icon, color) = if found.speaks() {
        (IconName::CircleCheck, cx.colors().success)
    } else {
        (IconName::CircleX, cx.colors().muted_foreground)
    };
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .child(div().flex().text_color(color).child(icon))
        .child(
            Label::new(format!("{} · {}", form_name(form), form_said(found)))
                .id(format!("provider-test-{}", form.as_str()))
                .typography(Typography::Sm),
        )
        .into_any_element()
}

/// Testing the provider before saving it, and what the test found, form by form.
fn test_part(form: &Entity<ProviderForm>, state: &ProviderForm, cx: &App) -> AnyElement {
    let said: Vec<AnyElement> = match &state.tested {
        Some(Tested::Found(test)) => SHOWN_FORMS
            .into_iter()
            .map(|shown| tested_line(shown, test.form(shown), cx))
            .collect(),
        Some(Tested::Failed(error)) => vec![
            Label::new(error.clone())
                .id("provider-test-error")
                .typography(Typography::Sm)
                .text_color(cx.colors().danger)
                .into_any_element(),
        ],
        None => Vec::new(),
    };
    let form = form.clone();
    column()
        .gap(Space::Sm)
        .child(
            div().flex().child(
                Button::new("provider-test", text("settings.check"))
                    .size(ControlSize::Sm)
                    .loading(state.testing.is_some())
                    .on_click(move |_, window, cx| test(&form, window, cx)),
            ),
        )
        .children(said)
        .into_any_element()
}

/// The fields of a provider the user signed in to: its name. Its URL and its key are the
/// sign-in's.
fn signed_in_form(state: &ProviderForm, known: &KnownProvider, cx: &App) -> AnyElement {
    column()
        .gap(Space::Lg)
        .child(
            Field::new("provider-name-field", text("settings.provider.name"))
                .error(state.name_error.clone())
                .control(Input::new(
                    "provider-name-input",
                    &state.name,
                    text("settings.provider.name"),
                )),
        )
        .child(
            Label::secondary(rust_i18n::t!("settings.provider.signed_in.about", provider = known.name).into_owned())
                .id("provider-signed-in"),
        )
        .children(state.error.clone().map(|error| {
            Label::new(error)
                .id("provider-error")
                .typography(Typography::Sm)
                .text_color(cx.colors().danger)
        }))
        .into_any_element()
}

/// The dialog's fields.
fn render_form(form: &Entity<ProviderForm>, cx: &App) -> AnyElement {
    let state = form.read(cx);
    let has_key = matches!(state.mode, Mode::Edit { has_key: true, .. });
    if let Mode::Edit {
        signed_in: Some(known), ..
    } = &state.mode
    {
        return signed_in_form(state, known, cx);
    }
    column()
        .gap(Space::Lg)
        .child(
            Field::new("provider-name-field", text("settings.provider.name"))
                .error(state.name_error.clone())
                .control(Input::new(
                    "provider-name-input",
                    &state.name,
                    text("settings.provider.name"),
                )),
        )
        .child(
            Field::new("provider-url-field", text("settings.provider.url"))
                .error(state.url_error.clone())
                .control(Input::new(
                    "provider-url-input",
                    &state.url,
                    text("settings.provider.url"),
                )),
        )
        .child(
            Field::new("provider-key-field", text("settings.provider.key"))
                .description(text(if has_key {
                    "settings.provider.key.kept"
                } else {
                    "settings.provider.key.description"
                }))
                .error(state.key_error.clone())
                .control(Input::new(
                    "provider-key-input",
                    &state.key,
                    text("settings.provider.key"),
                )),
        )
        .when(has_key, |fields| {
            let form = form.clone();
            fields.child(
                Checkbox::new("provider-key-remove", text("settings.provider.key.remove"))
                    .checked(state.remove_key)
                    .on_change(move |remove, window, cx| {
                        form.update(cx, |form, cx| {
                            form.remove_key = *remove;
                            form.forget_test(cx);
                        });
                        window.refresh();
                    }),
            )
        })
        .child(test_part(form, state, cx))
        .children(state.error.clone().map(|error| {
            Label::new(error)
                .id("provider-error")
                .typography(Typography::Sm)
                .text_color(cx.colors().danger)
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_endpoint_is_its_address_without_the_scheme() {
        assert_eq!(endpoint("https://llm.example.com"), "llm.example.com");
        assert_eq!(endpoint("http://localhost:11434/"), "localhost:11434");
        assert_eq!(endpoint("https://openrouter.ai/api"), "openrouter.ai/api");
    }

    #[test]
    fn a_provider_speaking_no_form_says_the_most_telling_reason() {
        let test = ProviderTest {
            openai: FormTest::NotFound,
            anthropic: FormTest::KeyRefused { message: "no".into() },
        };
        assert_eq!(why_not(&test), "the key was refused");
        assert_eq!(models(1), "1 model");
        assert_eq!(models(31), "31 models");
    }

    #[test]
    fn a_known_providers_mark_never_takes_a_sources() {
        // Marks are kept by id, the sources' and the providers' together.
        let sources = [
            gargouille_github::IDENTITY.id,
            gargouille_gitlab::IDENTITY.id,
            gargouille_jira::IDENTITY.id,
        ];
        for known in gargouille_engine::KNOWN {
            assert!(!sources.contains(&known.id), "{}", known.id);
            assert_eq!(brand(known).id, known.id);
        }
    }
}
