//! The coding agents in the settings: what is known of them ([`AgentsStore`]), adding one in a
//! dialog, removing one the user added, and what is said of each.

use gargouille_engine::NewAgent;
use gargouille_model::agent::{
    Account, AgentReport, CheckedAgent, ModelAccess, PromptSupport, SessionSupport, SignInState,
};
use gargouille_ui::tokens::Space;
use gargouille_ui::{AlertDialog, Dialog, Field, Input, InputState, close_dialog, open_alert_dialog, open_dialog};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, Entity, Focusable as _, SharedString, WeakEntity, Window};

use super::agent_start::unwritten;
use super::feeds::id_from;
use super::layout::column;
use crate::state::AgentsStore;
use crate::tell::{once, told};
use crate::text;

/// Asks before removing agent `id` from `agents`, then removes it.
pub(super) fn confirm_remove_agent(agents: &Entity<AgentsStore>, id: &str, window: &mut Window, cx: &mut App) {
    let name = agents
        .read(cx)
        .get(id)
        .map_or_else(|| id.to_owned(), |agent| agent.name.clone());
    let (agents, id) = (agents.downgrade(), id.to_owned());
    open_alert_dialog(window, cx, move |_, _| {
        let (agents, id) = (agents.clone(), id.clone());
        AlertDialog::new(
            rust_i18n::t!("settings.agent.remove.title", agent = name).into_owned(),
            text("settings.agent.remove.description"),
            text("settings.remove.ok"),
            text("dialog.cancel"),
        )
        .destructive()
        .on_confirm(move |window, cx| {
            if let Ok(removed) = agents.update(cx, |agents, cx| agents.remove(&id, cx)) {
                once(
                    removed,
                    |removed, window, cx| {
                        told(removed.map_err(unwritten), window, cx);
                    },
                    window,
                    cx,
                );
            }
        })
    });
}

// Adding an agent.

/// The "add an agent" dialog's state.
struct AgentForm {
    agents: WeakEntity<AgentsStore>,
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
        let added = self.agents.update(cx, |agents, cx| {
            agents.change(
                |file| {
                    let taken: Vec<String> = file.config()?.agents.into_iter().map(|agent| agent.id).collect();
                    file.set_agent(&NewAgent {
                        id: id_from(&name, "agent", &taken),
                        name,
                        command,
                        args: split_args(&args),
                        env: Vec::new(),
                    })
                },
                cx,
            )
        });
        match added {
            // Gone: Gargouille is closing.
            Ok(Ok(())) | Err(_) => true,
            Ok(Err(error)) => {
                self.error = Some(error);
                false
            }
        }
    }
}

/// Opens the "add an agent" dialog; once added, the agent is in `agents.toml` and the running
/// engine has it.
pub(super) fn add_agent(agents: &Entity<AgentsStore>, window: &mut Window, cx: &mut App) {
    let name = cx.new(|cx| InputState::new(window, cx));
    let command = cx.new(|cx| InputState::new(window, cx));
    let args = cx.new(|cx| InputState::new(window, cx));
    let form = cx.new(|_| AgentForm {
        agents: agents.downgrade(),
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
