//! The coding agents in the settings: `agents.toml` (with Gargouille's own), whether each one's
//! program is found, and what each said about itself when it was started; making one the
//! default, adding one in a dialog, removing one the user added.

use std::sync::Arc;

use gargouille_engine::{AgentConfig, AgentsConfig, AgentsFile, NewAgent};
use gargouille_model::agent::{
    Account, AgentReport, CheckedAgent, ModelAccess, PromptSupport, SessionSupport, SignInState,
};
use gargouille_ui::tokens::Space;
use gargouille_ui::{
    AlertDialog, AlertVariant, Dialog, Field, Input, InputState, Notification, close_dialog, open_alert_dialog,
    open_dialog, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, SharedString, WeakEntity, Window};

use super::feeds::id_from;
use super::layout::column;
use super::{Settings, SettingsPage};
use crate::{Setup, text};

/// What an agent said about itself, asked to the running engine: which starts it, then stops it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum AgentCheck {
    /// Being asked.
    Checking,
    /// What it said, and how it reaches its model.
    Said(Box<CheckedAgent>),
    /// It did not start, or did not say: why.
    Failed(SharedString),
}

impl Settings {
    /// The agents, Gargouille's own and `agents.toml`'s; none when it cannot be read.
    pub(crate) fn agents(&self) -> &[AgentConfig] {
        self.agents.as_ref().map_or(&[][..], |agents| agents.agents.as_slice())
    }

    /// The agent `id`, if there is one.
    pub(crate) fn agent(&self, id: &str) -> Option<&AgentConfig> {
        self.agents().iter().find(|agent| agent.id == id)
    }

    /// Whether `id` is the agent a session starts with when none is chosen.
    pub(super) fn is_default_agent(&self, id: &str) -> bool {
        self.agents
            .as_ref()
            .is_ok_and(|agents| agents.default.as_deref() == Some(id))
    }

    /// Whether agent `id`'s program was found, the last time it was looked up.
    pub(super) fn installed(&self, id: &str) -> bool {
        self.found.contains_key(id)
    }

    /// Where agent `id`'s program was found on the login shell's `PATH`, the last time it was
    /// looked up.
    pub(super) fn found_at(&self, id: &str) -> Option<&std::path::Path> {
        self.found.get(id).map(std::path::PathBuf::as_path)
    }

    /// Reads `agents.toml` again, and looks each agent's program up on the login shell's `PATH`
    /// as resolved (never waiting for it).
    pub(super) fn reload_agents(&mut self) {
        self.agents = AgentsConfig::load(&self.setup.agents).map_err(|error| error.to_string().into());
        let programs = self.setup.programs.current();
        self.found = self
            .agents()
            .iter()
            .filter_map(|agent| programs.find(&agent.command).map(|found| (agent.id.clone(), found)))
            .collect();
    }

    /// Once the login shell's `PATH` is resolved (it is, off the UI thread, as the app starts),
    /// the agents' programs are looked up on it, and those found since are asked what they are.
    pub(super) fn follow_programs(&mut self, cx: &mut Context<Self>) {
        let programs = self.setup.programs.clone();
        let resolved = cx.background_executor().spawn(async move { programs.wait_resolved() });
        self.resolving = Some(cx.spawn(async move |settings, cx| {
            resolved.await;
            let _ = settings.update(cx, |settings, cx| settings.programs_changed(cx));
        }));
    }

    /// The login shell's `PATH` changed: looked up again; an agent found since is asked what it
    /// is, one no longer found says nothing.
    fn programs_changed(&mut self, cx: &mut Context<Self>) {
        let before: Vec<String> = self.found.keys().cloned().collect();
        self.reload_agents();
        self.agent_checks.retain(|id, _| self.found.contains_key(id));
        let new: Vec<String> = self.found.keys().filter(|id| !before.contains(id)).cloned().collect();
        for id in new {
            self.check_agent(&id, cx);
        }
        cx.notify();
    }

    /// The command row's "Check again": the login shell asked again (an install added a
    /// directory to it), `agents.toml` read again and given to the running engine, then agent
    /// `id` asked what it is.
    pub(super) fn look_again(&mut self, id: &str, cx: &mut Context<Self>) {
        let programs = self.setup.programs.clone();
        let refreshed = cx.background_executor().spawn(async move { programs.refresh() });
        let id = id.to_owned();
        self.resolving = Some(cx.spawn(async move |settings, cx| {
            refreshed.await;
            let _ = settings.update(cx, |settings, cx| {
                settings.agents_written(cx);
                settings.check_agent(&id, cx);
            });
        }));
    }

    /// Asks the running engine what agent `id` says about itself: the "Check again". Its program
    /// is looked up first; one not found is not started.
    pub fn check_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(agent) = self.agent(id) else { return };
        let Some(found) = self.setup.programs.find(&agent.command) else {
            self.found.remove(id);
            self.agent_checks.remove(id);
            self.agent_checking.remove(id);
            cx.notify();
            return;
        };
        self.found.insert(id.to_owned(), found);
        let Some((engine, _)) = &self.engine else {
            self.agent_checks
                .insert(id.to_owned(), AgentCheck::Failed(text("settings.agent.no_engine")));
            cx.notify();
            return;
        };
        let call = engine.check_agent(id.to_owned());
        let key = id.to_owned();
        let task = cx.spawn(async move |settings, cx| {
            let outcome = call.await;
            let _ = settings.update(cx, |settings, cx| {
                let check = match outcome {
                    Ok(checked) => AgentCheck::Said(Box::new(checked)),
                    Err(error) => AgentCheck::Failed(error.to_string().into()),
                };
                settings.agent_checking.remove(&key);
                settings.agent_checks.insert(key, check);
                cx.notify();
            });
        });
        self.agent_checks.insert(id.to_owned(), AgentCheck::Checking);
        self.agent_checking.insert(id.to_owned(), task);
        cx.notify();
    }

    /// Asks what the agents `page` shows say about themselves, once per engine: every installed
    /// agent for the Agents, one for an agent's tab.
    pub(super) fn check_agents_once(&mut self, page: &SettingsPage, cx: &mut Context<Self>) {
        if self.engine.is_none() {
            return;
        }
        let ids: Vec<String> = match page {
            SettingsPage::Section(super::Section::Agents) => self
                .agents()
                .iter()
                .filter(|agent| self.installed(&agent.id))
                .map(|agent| agent.id.clone())
                .collect(),
            SettingsPage::Agent(id) if self.installed(id) => vec![id.clone()],
            _ => Vec::new(),
        };
        for id in ids {
            if !self.agent_checks.contains_key(&id) {
                self.check_agent(&id, cx);
            }
        }
    }

    /// `agents.toml` was written: read again, and given to the running engine, which keeps
    /// running: an agent's next session starts as the file now says, a running one keeps what it
    /// started with.
    pub(super) fn agents_written(&mut self, cx: &mut Context<Self>) {
        let before: Vec<AgentConfig> = self.agents().to_vec();
        self.reload_agents();
        // What an agent said is of how it started: one added, or started otherwise now, is asked
        // again; one gone says nothing.
        let changed: Vec<String> = self
            .agents()
            .iter()
            .filter(|agent| !before.iter().any(|old| old.id == agent.id && old.starts_like(agent)))
            .map(|agent| agent.id.clone())
            .collect();
        self.agent_checks.retain(|id, _| {
            !changed.contains(id) && self.agents.as_ref().is_ok_and(|agents| agents.agent(id).is_some())
        });
        if let (Some((engine, _)), Ok(config)) = (&self.engine, &self.agents) {
            let call = engine.set_agents(config.clone());
            self.applying_agents = Some(cx.spawn(async move |settings, cx| {
                if call.await.is_ok() {
                    let _ = settings.update(cx, |settings, cx| {
                        for id in changed {
                            if settings.installed(&id) {
                                settings.check_agent(&id, cx);
                            }
                        }
                    });
                }
            }));
        }
        cx.notify();
    }

    /// How many sessions of agent `id` run with old settings: the engine's agents, as the
    /// workspace's bridge reads them (again on each change of `agents.toml`, and as sessions start
    /// and end).
    pub(super) fn outdated(&self, id: &str, cx: &App) -> usize {
        let Some(workspace) = self.workspace.upgrade() else {
            return 0;
        };
        let workspace = workspace.read(cx);
        let Some(shell) = workspace.shell() else { return 0 };
        let list = shell.read(cx).sessions().read(cx).list().read(cx);
        list.agents()
            .iter()
            .find(|agent| agent.id == id)
            .map_or(0, |agent| agent.outdated_sessions)
    }

    /// Changes `agents.toml` with `change`, saves it and gives it to the running engine; or says
    /// why not. Whether it was saved.
    pub(super) fn change_agents(
        &mut self,
        change: impl FnOnce(&mut AgentsFile) -> gargouille_engine::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let changed = AgentsFile::open(&self.setup.agents).and_then(|mut file| {
            change(&mut file)?;
            file.save()
        });
        match changed {
            Ok(()) => {
                self.agents_written(cx);
                true
            }
            Err(error) => {
                push_notification(
                    window,
                    cx,
                    Notification::new(AlertVariant::Destructive, error.to_string()),
                );
                false
            }
        }
    }

    /// Makes agent `id` the one a session starts with when none is chosen.
    pub(super) fn make_default(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_owned();
        let _ = self.change_agents(|file| file.set_default(Some(&id)), window, cx);
    }

    /// Agent `id` reaches its model through provider `provider` (of `providers.toml`), or its own
    /// sign-in (`None`): written to `agents.toml`, the engine started again on it, which sets the
    /// provider each time it starts the agent.
    pub(super) fn choose_provider(
        &mut self,
        id: &str,
        provider: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let chosen = self.agent(id).and_then(|agent| agent.provider.as_deref());
        if chosen == provider {
            return;
        }
        let (key, provider) = (id.to_owned(), provider.map(str::to_owned));
        let _ = self.change_agents(|file| file.set_provider(&key, provider.as_deref()), window, cx);
    }

    /// Removes agent `id`, one the user added: no longer the default if it was. What it said
    /// goes only once it is gone from the file.
    fn remove_agent(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let key = id.to_owned();
        let removed = self.change_agents(
            |file| {
                // The file's default, not the one read before: it may have changed since.
                if file.config()?.default.as_deref() == Some(key.as_str()) {
                    file.set_default(None)?;
                }
                file.remove_agent(&key)
            },
            window,
            cx,
        );
        if removed {
            self.agent_checks.remove(id);
            self.agent_checking.remove(id);
            cx.notify();
        }
    }
}

/// Asks before removing agent `id` from `settings`, then removes it.
pub fn confirm_remove_agent(settings: &Entity<Settings>, id: &str, window: &mut Window, cx: &mut App) {
    let name = settings
        .read(cx)
        .agent(id)
        .map_or_else(|| id.to_owned(), |agent| agent.name.clone());
    let (settings, id) = (settings.downgrade(), id.to_owned());
    open_alert_dialog(window, cx, move |_, _| {
        let (settings, id) = (settings.clone(), id.clone());
        AlertDialog::new(
            rust_i18n::t!("settings.agent.remove.title", agent = name).into_owned(),
            text("settings.agent.remove.description"),
            text("settings.remove.ok"),
            text("dialog.cancel"),
        )
        .destructive()
        .on_confirm(move |window, cx| {
            let _ = settings.update(cx, |settings, cx| settings.remove_agent(&id, window, cx));
        })
    });
}

// Adding an agent.

/// The "add an agent" dialog's state.
struct AgentForm {
    settings: WeakEntity<Settings>,
    setup: Arc<Setup>,
    name: Entity<InputState>,
    command: Entity<InputState>,
    args: Entity<InputState>,
    name_error: Option<SharedString>,
    command_error: Option<SharedString>,
    /// What went wrong writing `agents.toml`.
    error: Option<SharedString>,
}

impl AgentForm {
    /// Writes the agent to `agents.toml`; true once it is there.
    fn add(&mut self, cx: &mut Context<Self>) -> bool {
        let read = |input: &Entity<InputState>, cx: &App| input.read(cx).value().trim().to_owned();
        let (name, command, args) = (read(&self.name, cx), read(&self.command, cx), read(&self.args, cx));
        self.name_error = name.is_empty().then(|| text("settings.agent.error.name"));
        self.command_error = command.is_empty().then(|| text("settings.agent.error.command"));
        self.error = None;
        cx.notify();
        if self.name_error.is_some() || self.command_error.is_some() {
            return false;
        }
        let added = AgentsFile::open(&self.setup.agents).and_then(|mut file| {
            let taken: Vec<String> = file.config()?.agents.into_iter().map(|agent| agent.id).collect();
            file.set_agent(&NewAgent {
                id: id_from(&name, "agent", &taken),
                name,
                command,
                args: split_args(&args),
                env: Vec::new(),
            })?;
            file.save()
        });
        match added {
            Ok(()) => {
                let _ = self.settings.update(cx, |settings, cx| settings.agents_written(cx));
                true
            }
            Err(error) => {
                self.error = Some(error.to_string().into());
                false
            }
        }
    }
}

/// Opens the "add an agent" dialog; once added, the agent is in `agents.toml` and the running
/// engine has it.
pub fn add_agent(settings: &Entity<Settings>, window: &mut Window, cx: &mut App) {
    let setup = Arc::clone(settings.read(cx).setup());
    let name = cx.new(|cx| InputState::new(window, cx));
    let command = cx.new(|cx| InputState::new(window, cx));
    let args = cx.new(|cx| InputState::new(window, cx));
    let form = cx.new(|_| AgentForm {
        settings: settings.downgrade(),
        setup,
        name: name.clone(),
        command,
        args,
        name_error: None,
        command_error: None,
        error: None,
    });
    open_dialog(window, cx, move |_, _| {
        let (body, add) = (form.clone(), form.clone());
        Dialog::new(text("settings.agent.add.title"))
            .description(text("settings.agent.add.description"))
            .body(move |_, cx| render_form(&body, cx))
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .checked_action(text("settings.add.button"), true, move |_, window, cx| {
                let added = add.update(cx, |form, cx| form.add(cx));
                if added {
                    close_dialog(window, cx);
                }
                window.refresh();
                false
            })
    });
    // The first field has the focus.
    let focus = name.read(cx).focus_handle(cx);
    window.focus(&focus, cx);
}

/// The dialog's fields.
fn render_form(form: &Entity<AgentForm>, cx: &App) -> AnyElement {
    let form = form.read(cx);
    column()
        .gap(Space::Lg)
        .child(
            Field::new("add-agent-name-field", text("settings.agent.name"))
                .error(form.name_error.clone())
                .control(Input::new("add-agent-name", &form.name, text("settings.agent.name"))),
        )
        .child(
            Field::new("add-agent-command-field", text("settings.agent.command"))
                .description(text("settings.agent.command.description"))
                .error(form.command_error.clone())
                .control(Input::new(
                    "add-agent-command",
                    &form.command,
                    text("settings.agent.command"),
                )),
        )
        .child(
            Field::new("add-agent-args-field", text("settings.agent.args"))
                .description(text("settings.agent.args.description"))
                .error(form.error.clone())
                .control(Input::new("add-agent-args", &form.args, text("settings.agent.args"))),
        )
        .into_any_element()
}

// What is said of an agent.

/// The arguments typed in one field, separated by spaces.
fn split_args(args: &str) -> Vec<String> {
    args.split_whitespace().map(str::to_owned).collect()
}

/// `items` in a sentence: `a`, `a or b`, `a, b or c`.
fn either(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [first @ .., last] => {
            rust_i18n::t!("settings.agent.either", first = first.join(", "), last = last).into_owned()
        }
    }
}

/// Who an account is, for display: its e-mail address or name, and its label.
fn account(account: &Account) -> String {
    let who = account.email.as_ref().or(account.name.as_ref());
    who.map_or_else(|| account.label.clone(), |who| format!("{who}, {}", account.label))
}

/// The models a provider lists, in a few words: `a, b, c`, `a, b, c and 4 more`.
pub(super) fn models_line(models: &[String]) -> String {
    const SHOWN: usize = 3;
    let shown = models
        .iter()
        .take(SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if models.len() > SHOWN {
        rust_i18n::t!(
            "settings.agent.models.more",
            models = shown,
            count = models.len() - SHOWN
        )
        .into_owned()
    } else {
        shown
    }
}

/// How the agent called `name` reaches its model, in a few words: through a provider and its
/// models, its own sign-in and its state or accounts, or managed by it.
pub(super) fn model_access(checked: &CheckedAgent, name: &str) -> String {
    let report = &checked.report;
    match &checked.access {
        ModelAccess::Provider(through) if through.models.is_empty() => {
            rust_i18n::t!("settings.agent.access.through", provider = through.name).into_owned()
        }
        ModelAccess::Provider(through) => rust_i18n::t!(
            "settings.agent.access.through_models",
            provider = through.name,
            models = models_line(&through.models)
        )
        .into_owned(),
        ModelAccess::SignIn(status) => {
            // The state decides: an account listed may have expired.
            let state = match status.state {
                SignInState::Authenticated if !status.accounts.is_empty() => {
                    Some(status.accounts.iter().map(account).collect::<Vec<_>>().join("; "))
                }
                SignInState::Authenticated => Some(text("settings.agent.access.signed_in").to_string()),
                SignInState::Unauthenticated => Some(text("settings.agent.access.not_signed_in").to_string()),
                SignInState::NotRequired => Some(text("settings.agent.access.not_required").to_string()),
                SignInState::Unknown => None,
            };
            let own = text("settings.agent.own_sign_in").to_string();
            state.map_or(own.clone(), |state| format!("{own} · {state}"))
        }
        ModelAccess::Managed if report.sign_in.is_empty() => {
            rust_i18n::t!("settings.agent.access.managed", agent = name).into_owned()
        }
        ModelAccess::Managed => {
            let methods: Vec<&str> = report.sign_in.iter().map(|method| method.name.as_str()).collect();
            rust_i18n::t!("settings.agent.access.own", methods = methods.join(", ")).into_owned()
        }
    }
}

/// What the agent called `name` says of its own sign-in: its state and accounts, and how it signs
/// in; or that it manages it, when it says nothing.
pub(super) fn own_sign_in(report: &AgentReport, name: &str) -> String {
    let state = report.sign_in_status.as_ref().and_then(|status| {
        let accounts: Vec<String> = status.accounts.iter().map(account).collect();
        // The state decides: an account listed may have expired.
        match status.state {
            SignInState::Authenticated if !accounts.is_empty() => {
                Some(rust_i18n::t!("settings.agent.own.signed_in_as", accounts = accounts.join("; ")).into_owned())
            }
            SignInState::Authenticated => Some(text("settings.agent.own.signed_in").to_string()),
            SignInState::Unauthenticated => Some(text("settings.agent.own.not_signed_in").to_string()),
            SignInState::NotRequired => Some(text("settings.agent.own.not_required").to_string()),
            SignInState::Unknown => None,
        }
    });
    let methods: Vec<&str> = report.sign_in.iter().map(|method| method.name.as_str()).collect();
    let how = (!methods.is_empty())
        .then(|| rust_i18n::t!("settings.agent.own.methods", agent = name, methods = either(&methods)).into_owned());
    let said: Vec<String> = state.into_iter().chain(how).collect();
    if said.is_empty() {
        rust_i18n::t!("settings.agent.own_sign_in.description", agent = name).into_owned()
    } else {
        said.join(" ")
    }
}

/// Its program and version, as it said: `claude-agent-acp 0.114.0`.
pub(super) fn program(report: &AgentReport) -> Option<String> {
    report
        .info
        .as_ref()
        .map(|info| format!("{} {}", info.name, info.version))
}

/// What the Agents' row of agent `name` says of it: how it reaches its model, an ACP 1
/// deprecated.
pub(super) fn agent_about(checked: &CheckedAgent, name: &str) -> String {
    let mut parts = vec![model_access(checked, name)];
    if checked.report.deprecated_protocol() {
        parts.push(text("settings.agent.acp1").to_string());
    }
    parts.join(" · ")
}

/// Capitalises the first letter of `line`.
fn sentence(line: &str) -> String {
    let mut chars = line.chars();
    chars
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// What a prompt may hold: `Text, images, embedded files`.
pub(super) fn prompts(support: PromptSupport) -> String {
    let mut parts = vec![text("settings.agent.prompt.text").to_string()];
    for (has, key) in [
        (support.image, "settings.agent.prompt.image"),
        (support.audio, "settings.agent.prompt.audio"),
        (support.embedded_context, "settings.agent.prompt.embedded"),
    ] {
        if has {
            parts.push(text(key).to_string());
        }
    }
    parts.join(", ")
}

/// What it does with sessions beyond opening them: `Resume, list, close`.
pub(super) fn sessions(support: SessionSupport) -> String {
    let parts: Vec<String> = [
        (support.load, "settings.agent.session.load"),
        (support.resume, "settings.agent.session.resume"),
        (support.list, "settings.agent.session.list"),
        (support.close, "settings.agent.session.close"),
        (support.delete, "settings.agent.session.delete"),
        (support.system_prompt, "settings.agent.session.system_prompt"),
        (support.additional_directories, "settings.agent.session.directories"),
    ]
    .into_iter()
    .filter(|(has, _)| *has)
    .map(|(_, key)| text(key).to_string())
    .collect();
    if parts.is_empty() {
        text("settings.agent.session.none").to_string()
    } else {
        sentence(&parts.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use gargouille_model::agent::{AgentInfo, ProviderAccess, ProviderForm, SignInKind, SignInMethod, SignInStatus};

    use super::*;

    fn method(id: &str, kind: SignInKind, description: Option<&str>) -> SignInMethod {
        SignInMethod {
            id: id.into(),
            name: format!("{id} login"),
            description: description.map(str::to_owned),
            kind,
        }
    }

    fn report(protocol_version: u16, sign_in: Vec<SignInMethod>) -> AgentReport {
        AgentReport {
            info: Some(AgentInfo {
                name: "mine-acp".into(),
                title: None,
                version: "1.2.3".into(),
            }),
            protocol_version,
            sign_in,
            ..AgentReport::default()
        }
    }

    fn checked(report: AgentReport, access: ModelAccess) -> CheckedAgent {
        CheckedAgent { report, access }
    }

    fn status(state: SignInState, accounts: Vec<Account>) -> SignInStatus {
        SignInStatus { state, accounts }
    }

    fn chatgpt() -> Account {
        Account {
            label: "ChatGPT".into(),
            description: None,
            name: None,
            email: Some("ada@acme.example".into()),
            organisation: None,
            active: Some(true),
        }
    }

    #[test]
    fn an_agents_row_says_how_it_reaches_its_model_and_an_old_protocol() {
        assert_eq!(
            agent_about(&checked(report(2, Vec::new()), ModelAccess::Managed), "Mine"),
            "Sign-in managed by Mine"
        );
        let methods = vec![
            method("a", SignInKind::Agent, None),
            method("b", SignInKind::Other, None),
        ];
        assert_eq!(
            agent_about(&checked(report(1, methods), ModelAccess::Managed), "Mine"),
            "Its own sign-in: a login, b login · ACP 1, deprecated"
        );
        let through = |models: Vec<String>, failure: Option<String>| {
            ModelAccess::Provider(ProviderAccess {
                provider: "acme".into(),
                name: "Acme LiteLLM".into(),
                form: Some(ProviderForm::Anthropic),
                models,
                failure,
            })
        };
        let models = ["opus", "sonnet", "haiku", "fable", "other"].map(String::from).to_vec();
        assert_eq!(
            agent_about(&checked(report(2, Vec::new()), through(models, None)), "Mine"),
            "Through Acme LiteLLM · opus, sonnet, haiku and 2 more"
        );
        assert_eq!(
            agent_about(&checked(report(2, Vec::new()), through(Vec::new(), None)), "Mine"),
            "Through Acme LiteLLM"
        );
        let signed = ModelAccess::SignIn(status(SignInState::Authenticated, vec![chatgpt()]));
        assert_eq!(
            agent_about(&checked(report(2, Vec::new()), signed), "Codex"),
            "Its own sign-in · ada@acme.example, ChatGPT"
        );
        let expired = ModelAccess::SignIn(status(SignInState::Unauthenticated, vec![chatgpt()]));
        assert_eq!(
            agent_about(&checked(report(2, Vec::new()), expired), "Codex"),
            "Its own sign-in · not signed in",
            "the state decides, not the accounts listed"
        );
        let not_signed = ModelAccess::SignIn(status(SignInState::Unauthenticated, Vec::new()));
        assert_eq!(
            agent_about(&checked(report(2, Vec::new()), not_signed), "Claude"),
            "Its own sign-in · not signed in"
        );
    }

    #[test]
    fn its_own_sign_in_says_its_state_and_how_it_signs_in() {
        let mut claude = report(
            2,
            vec![
                method("subscription", SignInKind::Agent, None),
                method("console", SignInKind::Agent, None),
            ],
        );
        claude.sign_in_status = Some(status(SignInState::Unauthenticated, Vec::new()));
        assert_eq!(
            own_sign_in(&claude, "Claude"),
            "Not signed in. Claude signs in with subscription login or console login."
        );
        let mut codex = report(2, Vec::new());
        codex.sign_in_status = Some(status(SignInState::Authenticated, vec![chatgpt()]));
        assert_eq!(own_sign_in(&codex, "Codex"), "Signed in as ada@acme.example, ChatGPT.");
        codex.sign_in_status = Some(status(SignInState::Unauthenticated, vec![chatgpt()]));
        assert_eq!(
            own_sign_in(&codex, "Codex"),
            "Not signed in.",
            "an account listed, expired: the state decides"
        );
        assert_eq!(
            own_sign_in(&report(1, Vec::new()), "OpenCode"),
            "Managed by OpenCode: its providers and logins are set up in OpenCode."
        );
    }

    #[test]
    fn what_an_agent_supports_is_said_in_a_few_words() {
        assert_eq!(prompts(PromptSupport::default()), "Text");
        assert_eq!(
            prompts(PromptSupport {
                image: true,
                audio: false,
                embedded_context: true
            }),
            "Text, images, embedded files"
        );
        assert_eq!(sessions(SessionSupport::default()), "New sessions only");
        assert_eq!(
            sessions(SessionSupport {
                load: true,
                ..SessionSupport::default()
            }),
            "Load"
        );
        assert_eq!(
            sessions(SessionSupport {
                resume: true,
                list: true,
                close: true,
                system_prompt: true,
                ..SessionSupport::default()
            }),
            "Resume, list, close, system prompt"
        );
    }

    #[test]
    fn arguments_are_separated_by_spaces() {
        assert_eq!(split_args("  --acp   --x 2 "), ["--acp", "--x", "2"]);
    }
}
