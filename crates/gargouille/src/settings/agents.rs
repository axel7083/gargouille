//! The coding agents in the settings: `agents.toml` (with Gargouille's own), whether each one's
//! program is found, and what each said about itself when it was started; making one the
//! default, adding one in a dialog, removing one the user added.

use std::sync::Arc;

use gargouille_engine::{AgentConfig, AgentsConfig, AgentsFile, NewAgent};
use gargouille_model::agent::{AgentReport, PromptSupport, SessionSupport, SignInKind, SignInMethod};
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
    /// What it said.
    Said(AgentReport),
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
        self.installed.contains(id)
    }

    /// Reads `agents.toml` again, and looks each agent's program up.
    pub(super) fn reload_agents(&mut self) {
        self.agents = AgentsConfig::load(&self.setup.agents).map_err(|error| error.to_string().into());
        let found: Vec<String> = self
            .agents()
            .iter()
            .filter(|agent| self.setup.programs.find(&agent.command).is_some())
            .map(|agent| agent.id.clone())
            .collect();
        self.installed = found.into_iter().collect();
    }

    /// Asks the running engine what agent `id` says about itself: the "Check again". Its program
    /// is looked up first; one not found is not started.
    pub fn check_agent(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(agent) = self.agent(id) else { return };
        if self.setup.programs.find(&agent.command).is_none() {
            self.installed.remove(id);
            self.agent_checks.remove(id);
            self.agent_checking.remove(id);
            cx.notify();
            return;
        }
        self.installed.insert(id.to_owned());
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
                    Ok(report) => AgentCheck::Said(report),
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

    /// Changes `agents.toml` with `change`, saves it and starts the engine again on it; or says
    /// why not.
    fn change_agents(
        &mut self,
        change: impl FnOnce(&mut AgentsFile) -> gargouille_engine::Result<()>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = AgentsFile::open(&self.setup.agents).and_then(|mut file| {
            change(&mut file)?;
            file.save()
        });
        match changed {
            Ok(()) => self.changed(cx),
            Err(error) => push_notification(
                window,
                cx,
                Notification::new(AlertVariant::Destructive, error.to_string()),
            ),
        }
    }

    /// Makes agent `id` the one a session starts with when none is chosen.
    pub(super) fn make_default(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = id.to_owned();
        self.change_agents(|file| file.set_default(Some(&id)), window, cx);
    }

    /// Removes agent `id`, one the user added: no longer the default if it was.
    fn remove_agent(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let was_default = self.is_default_agent(id);
        let key = id.to_owned();
        self.change_agents(
            |file| {
                if was_default {
                    file.set_default(None)?;
                }
                file.remove_agent(&key)
            },
            window,
            cx,
        );
        self.agent_checks.remove(id);
        self.agent_checking.remove(id);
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
                let _ = self.settings.update(cx, |settings, cx| settings.changed(cx));
                true
            }
            Err(error) => {
                self.error = Some(error.to_string().into());
                false
            }
        }
    }
}

/// Opens the "add an agent" dialog; once added, the agent is in `agents.toml` and the engine
/// starts again with it.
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

/// A command line as one reads it: `program arg…`, an argument with a space quoted.
fn command_line<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    parts
        .into_iter()
        .map(|part| {
            if part.is_empty() || part.contains(char::is_whitespace) {
                format!("{part:?}")
            } else {
                part.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// How agent `agent` is started: its program and arguments.
pub(super) fn agent_command(agent: &AgentConfig) -> String {
    command_line(std::iter::once(agent.command.as_str()).chain(agent.args.iter().map(String::as_str)))
}

/// How the agent called `name` reaches its model, as far as it said: the sign-in methods it
/// advertises, or none (it manages it).
pub(super) fn model_access(report: &AgentReport, name: &str) -> String {
    if report.sign_in.is_empty() {
        rust_i18n::t!("settings.agent.access.managed", agent = name).into_owned()
    } else {
        let methods: Vec<&str> = report.sign_in.iter().map(|method| method.name.as_str()).collect();
        rust_i18n::t!("settings.agent.access.own", methods = methods.join(", ")).into_owned()
    }
}

/// Its program and version, as it said: `claude-agent-acp 0.114.0`.
pub(super) fn program(report: &AgentReport) -> Option<String> {
    report
        .info
        .as_ref()
        .map(|info| format!("{} {}", info.name, info.version))
}

/// What the Agents' row of agent `name` says of it: how it reaches its model, its version, an
/// ACP 1 deprecated.
pub(super) fn agent_about(report: &AgentReport, name: &str) -> String {
    let mut parts = vec![model_access(report, name)];
    parts.extend(program(report));
    if report.deprecated_protocol() {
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

/// How sign-in method `method` of agent `agent` is done: what the agent says of it, and the
/// command to run in a terminal for one run there.
pub(super) fn sign_in_about(method: &SignInMethod, agent: &AgentConfig) -> String {
    match &method.kind {
        SignInKind::Agent => method
            .description
            .clone()
            .unwrap_or_else(|| text("settings.agent.sign_in.agent").to_string()),
        SignInKind::Terminal { args, env } => {
            let line = command_line(
                env.iter()
                    .map(|(name, value)| format!("{name}={value}"))
                    .collect::<Vec<_>>()
                    .iter()
                    .map(String::as_str)
                    .chain(std::iter::once(agent.command.as_str()))
                    .chain(agent.args.iter().map(String::as_str))
                    .chain(args.iter().map(String::as_str)),
            );
            let run = rust_i18n::t!("settings.agent.sign_in.terminal", command = line).into_owned();
            match &method.description {
                Some(description) => format!("{description} · {run}"),
                None => run,
            }
        }
        SignInKind::Other => method.description.clone().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use gargouille_model::agent::AgentInfo;

    use super::*;

    fn agent(args: &[&str]) -> AgentConfig {
        AgentConfig {
            id: "mine".into(),
            name: "Mine".into(),
            command: "mine-acp".into(),
            args: args.iter().map(|arg| (*arg).to_owned()).collect(),
            env: BTreeMap::new(),
            built_in: false,
        }
    }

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

    #[test]
    fn an_agents_row_says_how_it_reaches_its_model_its_version_and_an_old_protocol() {
        assert_eq!(
            agent_about(&report(2, Vec::new()), "Mine"),
            "Sign-in managed by Mine · mine-acp 1.2.3"
        );
        let methods = vec![
            method("a", SignInKind::Agent, None),
            method("b", SignInKind::Other, None),
        ];
        assert_eq!(
            agent_about(&report(1, methods), "Mine"),
            "Its own sign-in: a login, b login · mine-acp 1.2.3 · ACP 1, deprecated"
        );
        let unnamed = AgentReport {
            info: None,
            protocol_version: 2,
            ..AgentReport::default()
        };
        assert_eq!(agent_about(&unnamed, "Mine"), "Sign-in managed by Mine");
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
    fn a_command_line_quotes_what_has_spaces() {
        assert_eq!(agent_command(&agent(&[])), "mine-acp");
        assert_eq!(
            agent_command(&agent(&["--acp", "a b", ""])),
            "mine-acp --acp \"a b\" \"\""
        );
        assert_eq!(split_args("  --acp   --x 2 "), ["--acp", "--x", "2"]);
    }

    #[test]
    fn a_sign_in_in_a_terminal_says_what_to_run() {
        let terminal = method(
            "t",
            SignInKind::Terminal {
                args: vec!["--login".into()],
                env: vec![("LOGIN".into(), "1".into())],
            },
            None,
        );
        assert_eq!(
            sign_in_about(&terminal, &agent(&["--acp"])),
            "Run in a terminal: LOGIN=1 mine-acp --acp --login"
        );
        let agent_method = method("a", SignInKind::Agent, Some("With a browser"));
        assert_eq!(sign_in_about(&agent_method, &agent(&[])), "With a browser");
        let plain = method("a", SignInKind::Agent, None);
        assert_eq!(sign_in_about(&plain, &agent(&[])), "The agent signs in itself");
    }
}
