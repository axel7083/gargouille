//! The pages of the agents: the Agents (each agent, how it reaches its model, its version, an
//! old protocol or a problem) and one agent's (how it signs in, what it supports, what can be
//! done to it).

use std::rc::Rc;

use gargouille_engine::{AgentConfig, ApiForm, FormTest, ProviderConfig, agent_route};
use gargouille_model::agent::{AgentReport, CheckedAgent, ModelAccess, ProviderForm};
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use gargouille_ui::{
    Button, ButtonVariant, ChoiceCard, DescriptionList, Empty, IconName, Item, ItemGroup, ItemSize, Label, Menu,
    MenuItem,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, SharedString, Window, div};

use super::agents::{
    add_agent, agent_about, confirm_remove_agent, models_line, own_sign_in, program, prompts, sessions,
};
use super::layout::{column, form_section, page, surface};
use super::page::{eid, note, problem_line};
use super::providers::{ProviderCheck, form_name};
use super::{Settings, SettingsPageView};
use crate::open_tabs::SettingsPage;
use crate::state::{AgentCheck, AgentsStore};
use crate::tell::told;
use crate::text;

/// "`command` not found".
fn not_found(agent: &AgentConfig) -> SharedString {
    rust_i18n::t!("settings.agent.not_found", command = agent.command)
        .into_owned()
        .into()
}

/// A fact's value, in the facts' step.
fn fact(id: &'static str, value: impl Into<SharedString>) -> Label {
    Label::new(value).id(id).typography(Typography::Sm)
}

/// What can be done to agent `id` from its row's menu.
fn agent_menu(
    agents: &Entity<AgentsStore>,
    id: &str,
    is_default: bool,
    built_in: bool,
) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
    let (agents, id) = (agents.clone(), id.to_owned());
    move |_, _| {
        let mut menu = {
            let (agents, id) = (agents.clone(), id.clone());
            Menu::new().item(MenuItem::new(text("settings.agent.check")).on_click(move |_, _, cx| {
                agents.update(cx, |agents, cx| agents.check(&id, cx));
            }))
        };
        if !is_default {
            let (agents, id) = (agents.clone(), id.clone());
            menu = menu.item(
                MenuItem::new(text("settings.agent.make_default")).on_click(move |_, window, cx| {
                    let made = agents.update(cx, |agents, cx| agents.make_default(&id, cx));
                    told(made, window, cx);
                }),
            );
        }
        if !built_in {
            let (agents, id) = (agents.clone(), id.clone());
            menu = menu.separator().item(
                MenuItem::new(text("settings.agent.remove.open"))
                    .destructive()
                    .on_click(move |_, window, cx| confirm_remove_agent(&agents, &id, window, cx)),
            );
        }
        menu
    }
}

/// "Its own sign-in" as a choice, described by `own`: picked when the agent has no provider.
fn own_card(agents: &Entity<AgentsStore>, agent: &AgentConfig, own: String) -> ChoiceCard {
    let (entity, id) = (agents.clone(), agent.id.clone());
    ChoiceCard::new("access-own", text("settings.agent.own_sign_in"))
        .description(own)
        .selected(agent.provider.is_none())
        .on_click(move |window, cx| {
            let chosen = entity.update(cx, |agents, cx| agents.choose_provider(&id, None, cx));
            told(chosen, window, cx);
        })
}

/// The card of `provider`, reached in `form`, for `agent`: its models as it lists them (its
/// last test, or the agent's check), picked when it is the agent's.
fn provider_card(
    settings: &Settings,
    agent: &AgentConfig,
    checked: &CheckedAgent,
    provider: &ProviderConfig,
    form: ApiForm,
) -> ChoiceCard {
    let chosen = agent.provider.as_deref();
    let listed = match settings.provider_check(&provider.id) {
        Some(ProviderCheck::Tested(test)) => match test.form(form) {
            FormTest::Speaks { models } => Some(models.clone()),
            _ => None,
        },
        _ => None,
    };
    let listed = listed.or_else(|| match &checked.access {
        ModelAccess::Provider(through) if through.provider == provider.id && !through.models.is_empty() => {
            Some(through.models.clone())
        }
        _ => None,
    });
    let about = match listed {
        Some(models) if !models.is_empty() => rust_i18n::t!(
            "settings.agent.provider.about",
            form = form_name(form),
            models = models_line(&models)
        )
        .into_owned(),
        _ => form_name(form).to_string(),
    };
    let (entity, id, provider_id) = (settings.agents().clone(), agent.id.clone(), provider.id.clone());
    ChoiceCard::new(eid("access-provider", &provider.id), provider.name.clone())
        .description(about)
        .selected(chosen == Some(provider.id.as_str()))
        .on_click(move |window, cx| {
            let chosen = entity.update(cx, |agents, cx| agents.choose_provider(&id, Some(&provider_id), cx));
            told(chosen, window, cx);
        })
}

impl SettingsPageView {
    /// The agents: Gargouille's own and the user's, each with what it said of itself.
    pub(super) fn agents(&self, settings: &Settings, cx: &App) -> AnyElement {
        let agents = settings.agents().read(cx);
        if let Some(error) = agents.unreadable() {
            return Empty::new(
                "agents-unreadable",
                IconName::CircleAlert,
                text("settings.agents.unreadable"),
            )
            .description(error.clone())
            .into_any_element();
        }
        let rows = agents.all().iter().fold(
            ItemGroup::new("agents", text("settings.section.agents")),
            |group, agent| group.item(self.agent_row(settings, agent, cx)),
        );
        let store = settings.agents().clone();
        page(
            "agents-page",
            text("settings.section.agents"),
            [
                form_section(
                    "agents-section",
                    text("settings.section.agents"),
                    column()
                        .gap(Space::Md)
                        .child(surface("agents", text("settings.section.agents"), rows, cx))
                        .child(
                            div().flex().child(
                                Button::new("add-agent", text("settings.agent.add.open"))
                                    .leading_icon(IconName::Plus)
                                    .on_click(move |_, window, cx| add_agent(&store, window, cx)),
                            ),
                        ),
                ),
                self.sessions_section(settings, cx),
            ],
        )
        .into_any_element()
    }

    /// One agent's row: its name; how it reaches its model and an old protocol, or what is
    /// wrong; whether it is the default. A click opens its tab.
    fn agent_row(&self, settings: &Settings, agent: &AgentConfig, cx: &App) -> Item {
        let id = agent.id.as_str();
        let agents = settings.agents().read(cx);
        let installed = agents.installed(id);
        let is_default = agents.is_default(id);
        let open = {
            let (open, id) = (Rc::clone(&self.open), id.to_owned());
            Rc::new(move |window: &mut Window, cx: &mut App| open(SettingsPage::Agent(id.clone()), window, cx))
        };
        let item = Item::new(eid("agent", id))
            .size(ItemSize::Sm)
            .title(agent.name.clone())
            .on_click({
                let open = Rc::clone(&open);
                move |_, window, cx| open(window, cx)
            })
            .context_menu(agent_menu(settings.agents(), id, is_default, agent.built_in));
        let item = match agents.check_of(id) {
            _ if !installed => item.description(not_found(agent)),
            Some(AgentCheck::Checking) => item
                .description_element(Label::secondary(text("settings.agent.checking")).id(eid("agent-checking", id))),
            Some(AgentCheck::Failed(error)) => {
                item.description_element(problem_line(eid("agent-problem", id), error.clone(), cx))
            }
            Some(AgentCheck::Said(checked)) => match &checked.access {
                ModelAccess::Provider(through) if let Some(failure) = &through.failure => {
                    item.description_element(problem_line(eid("agent-problem", id), failure.clone().into(), cx))
                }
                _ => item.description(agent_about(checked, &agent.name)),
            },
            None => item.description(text("settings.agent.unchecked")),
        };
        let notes: Vec<String> = [
            is_default.then(|| text("settings.agent.default")),
            (!installed).then(|| text("settings.agent.not_installed")),
        ]
        .into_iter()
        .flatten()
        .map(|line| line.to_string())
        .collect();
        let item = if notes.is_empty() {
            item
        } else {
            item.action(note(eid("agent-note", id), notes.join(" · ").into()))
        };
        item.action(
            Button::icon(
                eid("agent-open", id),
                IconName::ChevronRight,
                rust_i18n::t!("settings.agent.open", agent = agent.name).into_owned(),
            )
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| {
                // Opened once: not again by the row.
                cx.stop_propagation();
                open(window, cx);
            }),
        )
    }

    /// One agent: how it signs in, as it said; how it starts; what it is and supports; checking
    /// it again, making it the default, removing it.
    pub(super) fn agent(&self, settings: &Settings, id: &str, cx: &App) -> AnyElement {
        let agents = settings.agents().read(cx);
        let Some(agent) = agents.get(id) else {
            return Empty::new("agent-gone", IconName::Bot, text("settings.agent.gone")).into_any_element();
        };
        let check = agents.check_of(id);
        let checked = match check {
            Some(AgentCheck::Said(checked)) => Some(checked),
            _ => None,
        };
        let report = checked.map(|checked| &checked.report);
        let mut sections = Vec::new();
        if let Some(checked) = checked {
            sections.push(form_section(
                "access-section",
                text("settings.agent.access"),
                Self::model_access(settings, agent, checked, cx),
            ));
        }
        sections.push(self.start_section(settings, agent, cx));
        // Not found: "How it starts" says so, with what to do.
        let installed = agents.installed(id);
        let state = match check {
            _ if !installed => None,
            Some(AgentCheck::Failed(error)) => Some(problem_line("agent-problem".into(), error.clone(), cx)),
            Some(AgentCheck::Checking) => Some(Label::secondary(text("settings.agent.checking")).id("agent-checking")),
            _ => None,
        };
        sections.push(form_section(
            "about-section",
            text("settings.agent.about"),
            column()
                .gap(Space::Md)
                .children(report.map(|report| Self::facts(report, cx)))
                .children(state)
                .child(Self::agent_actions(
                    settings,
                    agent,
                    installed,
                    matches!(check, Some(AgentCheck::Checking)),
                    cx,
                )),
        ));
        page("agent-page", agent.name.clone(), sections).into_any_element()
    }

    /// How an agent reaches its model: a choice between each provider of Gargouille's speaking a
    /// form it takes (its models, as the provider lists them) and its own sign-in (its state, as
    /// it says), the current one picked; picking another writes `agents.toml`. An agent taking no
    /// provider has its own sign-in only, and says why.
    fn model_access(settings: &Settings, agent: &AgentConfig, checked: &CheckedAgent, cx: &App) -> AnyElement {
        let report = &checked.report;
        let own = own_sign_in(report, &agent.name);
        let failure = match &checked.access {
            ModelAccess::Provider(through) => through
                .failure
                .clone()
                .map(|failure| problem_line("agent-access-problem".into(), failure.into(), cx)),
            _ => None,
        };
        // A provider it lists with no form this version knows is none it can be set to; nor is an
        // empty list (`providers/list` failed, say).
        let offered = report.providers.as_ref().filter(|offered| {
            offered
                .iter()
                .flat_map(|listed| &listed.forms)
                .any(|form| !matches!(form, ProviderForm::Other(_)))
        });
        let Some(offered) = offered else {
            return Self::no_choice(settings, agent, report, own, failure, cx);
        };
        let providers = match settings.providers() {
            Some(Ok(providers)) => Some(providers.as_slice()),
            _ => None,
        };
        let compatible: Vec<_> = providers
            .unwrap_or_default()
            .iter()
            .filter_map(|listed| agent_route(offered, &listed.provider.forms).map(|(_, form)| (&listed.provider, form)))
            .collect();
        let cards = compatible
            .iter()
            .map(|(provider, form)| provider_card(settings, agent, checked, provider, *form));
        let own_card = own_card(settings.agents(), agent, own);
        // Said once the providers are listed: none of them speaks a form the agent takes.
        let none = (providers.is_some() && compatible.is_empty()).then(|| {
            let mut forms: Vec<&str> = Vec::new();
            for form in offered.iter().flat_map(|listed| &listed.forms) {
                if !forms.contains(&form.as_acp()) {
                    forms.push(form.as_acp());
                }
            }
            Label::secondary(
                rust_i18n::t!(
                    "settings.agent.no_compatible",
                    agent = agent.name,
                    forms = forms.join(", ")
                )
                .into_owned(),
            )
            .id("agent-no-provider")
        });
        column()
            .gap(Space::Sm)
            .children(cards)
            .child(own_card)
            .children(none)
            .children(failure)
            .into_any_element()
    }

    /// The model access of an agent that cannot be set to a provider now (it does not advertise
    /// `providers`, or lists none it can be set to): its own sign-in, and why there is no choice.
    /// Still set to one (by hand, or before it went back to ACP 1), it is a choice: the provider,
    /// picked, and its own sign-in to go back to.
    fn no_choice(
        settings: &Settings,
        agent: &AgentConfig,
        report: &AgentReport,
        own: String,
        failure: Option<Label>,
        cx: &App,
    ) -> AnyElement {
        let why = if report.providers.is_some() {
            rust_i18n::t!("settings.agent.no_provider_listed", agent = agent.name)
        } else {
            rust_i18n::t!("settings.agent.no_provider", agent = agent.name)
        };
        let why = Label::secondary(why.into_owned()).id("agent-no-provider");
        let access = if let Some(chosen) = &agent.provider {
            let name = settings
                .provider(chosen)
                .map_or_else(|| chosen.clone(), |listed| listed.provider.name.clone());
            column()
                .gap(Space::Sm)
                .child(ChoiceCard::new(eid("access-provider", chosen), name).selected(true))
                .child(own_card(settings.agents(), agent, own))
        } else {
            let only = ItemGroup::new("model-access", text("settings.agent.access")).item(
                Item::new("agent-own-sign-in")
                    .size(ItemSize::Sm)
                    .title(text("settings.agent.own_sign_in"))
                    .description(own),
            );
            column().child(surface("model-access", text("settings.agent.access"), only, cx))
        };
        column()
            .gap(Space::Sm)
            .child(access)
            .child(why)
            .children(failure)
            .into_any_element()
    }

    /// What an agent is and what it supports, as it said when it was checked.
    fn facts(report: &AgentReport, cx: &App) -> DescriptionList {
        let list = DescriptionList::new("agent-facts", text("settings.agent.facts")).columns(2);
        let list = match program(report) {
            Some(program) => list.entry(text("settings.agent.program"), fact("agent-program", program)),
            None => list,
        };
        let protocol = div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(fact(
                "agent-protocol",
                rust_i18n::t!("settings.agent.acp", version = report.protocol_version).into_owned(),
            ))
            .when(report.deprecated_protocol(), |protocol| {
                protocol
                    .child(fact("agent-deprecated", text("settings.agent.deprecated")).text_color(cx.colors().warning))
            });
        list.entry(text("settings.agent.protocol"), protocol)
            .entry(
                text("settings.agent.prompts"),
                fact("agent-prompts", prompts(report.prompt)),
            )
            .entry(
                text("settings.agent.sessions"),
                fact("agent-sessions", sessions(report.sessions)),
            )
    }

    /// Checking `agent` again (`checking` while it is), making it the default, removing it when
    /// the user added it.
    fn agent_actions(
        settings: &Settings,
        agent: &AgentConfig,
        installed: bool,
        checking: bool,
        cx: &App,
    ) -> impl IntoElement {
        let id = agent.id.clone();
        // Not found, the command's row has its own Check again.
        let check = installed.then(|| {
            let (entity, id) = (settings.agents().clone(), id.clone());
            Button::new("agent-check", text("settings.agent.check"))
                .size(ControlSize::Sm)
                .loading(checking)
                .on_click(move |_, _, cx| entity.update(cx, |agents, cx| agents.check(&id, cx)))
        });
        let make_default = (!settings.agents().read(cx).is_default(&id)).then(|| {
            let (entity, id) = (settings.agents().clone(), id.clone());
            Button::new("agent-make-default", text("settings.agent.make_default"))
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| {
                    let made = entity.update(cx, |agents, cx| agents.make_default(&id, cx));
                    told(made, window, cx);
                })
        });
        let remove = (!agent.built_in).then(|| {
            let (entity, id) = (settings.agents().clone(), id.clone());
            Button::new("agent-remove", text("settings.agent.remove.open"))
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| confirm_remove_agent(&entity, &id, window, cx))
        });
        div()
            .flex()
            .gap(Space::Sm)
            .children(check)
            .children(make_default)
            .children(remove)
    }
}
