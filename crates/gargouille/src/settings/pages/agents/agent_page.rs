//! One agent's page: how it reaches its model, how it starts, what it is and supports, and what
//! can be done to it.

use gargouille_engine::{AgentConfig, ApiForm, FormTest, ProviderConfig, agent_route};
use gargouille_model::agent::{AgentReport, CheckedAgent, ModelAccess, ProviderForm};
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use gargouille_ui::{Button, ChoiceCard, DescriptionList, Empty, IconName, Item, ItemGroup, ItemSize, Label};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Entity, SharedString, Subscription, Window, div};

use super::dialogs::confirm_remove_agent;
use super::start::{StartEditor, start_section};
use super::words::{models_line, own_sign_in, program, prompts, sessions};
use crate::settings::Settings;
use crate::settings::components::{column, eid, form_section, frame, page, problem_line, surface};
use crate::settings::providers::{ProviderCheck, form_name};
use crate::state::{AgentCheck, AgentsStore};
use crate::tell::told;
use crate::text;

/// The page of one coding agent.
pub(in crate::settings) struct AgentPage {
    id: String,
    agents: Entity<AgentsStore>,
    /// The AI providers it can be set to.
    settings: Entity<Settings>,
    /// "How it starts", a row of it edited.
    start: Entity<StartEditor>,
    _changes: [Subscription; 2],
}

impl AgentPage {
    /// The page of `settings`' agent `id`.
    pub(in crate::settings) fn new(settings: &Entity<Settings>, id: String, cx: &mut Context<Self>) -> Self {
        let agents = settings.read(cx).agents.clone();
        let start = cx.new(|_| StartEditor::new(agents.clone(), id.clone()));
        Self {
            // The settings follow the agents: what changes there is told here too.
            _changes: [
                cx.observe(settings, |_, _, cx| cx.notify()),
                cx.observe(&start, |_, _, cx| cx.notify()),
            ],
            id,
            agents,
            settings: settings.clone(),
            start,
        }
    }
}

impl Render for AgentPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agents = self.agents.read(cx);
        let Some(agent) = agents.get(&self.id) else {
            return frame(Empty::new("agent-gone", IconName::Bot, text("settings.agent.gone")));
        };
        let check = agents.check_of(&self.id);
        let access = match check {
            Some(AgentCheck::Said(checked)) => Some(Access::of(agent, checked, self.settings.read(cx))),
            _ => None,
        };
        let can = Can {
            check: agents.installed(&agent.id),
            make_default: !agents.is_default(&agent.id),
            remove: !agent.built_in,
        };
        let sections = access
            .map(|access| access_section(access, &agent.id, &self.agents, cx))
            .into_iter()
            .chain([
                start_section(&self.start, agent, cx),
                about_section(check, can, &agent.id, &self.agents, cx),
            ]);
        frame(page("agent-page", agent.name.clone(), sections))
    }
}

// How it reaches its model: what is shown.

/// How an agent reaches its model, and what it can be set to instead.
#[derive(Debug, PartialEq, Eq)]
struct Access {
    ways: Ways,
    /// Why it cannot be set to a provider.
    why: Option<SharedString>,
    /// Why the provider it is set to does not answer.
    failure: Option<SharedString>,
}

/// The ways an agent can reach its model.
#[derive(Debug, PartialEq, Eq)]
enum Ways {
    /// Its own sign-in, described so: it takes no provider.
    OwnOnly(String),
    /// A choice between these.
    Choice(Vec<Way>),
}

/// A way for an agent to reach its model, in a choice.
#[derive(Debug, PartialEq, Eq)]
struct Way {
    /// The provider's id; `None`: the agent's own sign-in.
    provider: Option<String>,
    name: SharedString,
    about: Option<SharedString>,
    chosen: bool,
    /// The agent can be set to it now.
    offered: bool,
}

impl Access {
    /// How `agent`, which said `checked`, reaches its model: a choice between each provider of
    /// `settings` speaking a form it takes and its own sign-in; its own sign-in only when it takes
    /// none.
    fn of(agent: &AgentConfig, checked: &CheckedAgent, settings: &Settings) -> Self {
        let report = &checked.report;
        let failure = match &checked.access {
            ModelAccess::Provider(through) => through.failure.clone().map(SharedString::from),
            _ => None,
        };
        // A provider it lists with no form this version knows is none it can be set to; nor is an
        // empty list (`providers/list` failed, say).
        let takes = report.providers.as_ref().filter(|takes| {
            takes
                .iter()
                .flat_map(|listed| &listed.forms)
                .any(|form| !matches!(form, ProviderForm::Other(_)))
        });
        let Some(takes) = takes else {
            return Self {
                ways: Ways::without_choice(agent, report, settings),
                why: Some(no_provider(agent, report)),
                failure,
            };
        };
        let providers = match settings.providers() {
            Some(Ok(providers)) => Some(providers.as_slice()),
            _ => None,
        };
        let mut ways: Vec<Way> = providers
            .unwrap_or_default()
            .iter()
            .filter_map(|listed| {
                let (_, form) = agent_route(takes, &listed.provider.forms)?;
                Some(Way::through(&listed.provider, form, agent, checked, settings))
            })
            .collect();
        // Said once the providers are listed: none of them speaks a form the agent takes.
        let none = providers.is_some() && ways.is_empty();
        let why = none.then(|| {
            let mut forms: Vec<&str> = Vec::new();
            for form in takes.iter().flat_map(|listed| &listed.forms) {
                if !forms.contains(&form.as_acp()) {
                    forms.push(form.as_acp());
                }
            }
            rust_i18n::t!(
                "settings.agent.no_compatible",
                agent = agent.name,
                forms = forms.join(", ")
            )
            .into_owned()
            .into()
        });
        ways.push(Way::own(agent, report));
        Self {
            ways: Ways::Choice(ways),
            why,
            failure,
        }
    }
}

impl Ways {
    /// Those of an agent that cannot be set to a provider now: its own sign-in. Still set to one
    /// (by hand, or before it went back to ACP 1), it is a choice: the provider, picked, and its
    /// own sign-in to go back to.
    fn without_choice(agent: &AgentConfig, report: &AgentReport, settings: &Settings) -> Self {
        let Some(chosen) = &agent.provider else {
            return Self::OwnOnly(own_sign_in(report, &agent.name));
        };
        let name = settings
            .provider(chosen)
            .map_or_else(|| chosen.clone(), |listed| listed.provider.name.clone());
        Self::Choice(vec![
            Way {
                provider: Some(chosen.clone()),
                name: name.into(),
                about: None,
                chosen: true,
                offered: false,
            },
            Way::own(agent, report),
        ])
    }
}

impl Way {
    /// `agent`'s own sign-in: chosen when it has no provider.
    fn own(agent: &AgentConfig, report: &AgentReport) -> Self {
        Self {
            provider: None,
            name: text("settings.agent.own_sign_in"),
            about: Some(own_sign_in(report, &agent.name).into()),
            chosen: agent.provider.is_none(),
            offered: true,
        }
    }

    /// `provider`, reached in `form`, for `agent`, which said `checked`: with its models as it
    /// lists them (its last test in `settings`, or the agent's check).
    fn through(
        provider: &ProviderConfig,
        form: ApiForm,
        agent: &AgentConfig,
        checked: &CheckedAgent,
        settings: &Settings,
    ) -> Self {
        let tested = match settings.provider_check(&provider.id) {
            Some(ProviderCheck::Tested(test)) => match test.form(form) {
                FormTest::Speaks { models } => Some(models),
                _ => None,
            },
            _ => None,
        };
        let models = tested.or_else(|| match &checked.access {
            ModelAccess::Provider(through) if through.provider == provider.id => Some(&through.models),
            _ => None,
        });
        let about = match models {
            Some(models) if !models.is_empty() => rust_i18n::t!(
                "settings.agent.provider.about",
                form = form_name(form),
                models = models_line(models)
            )
            .into_owned(),
            _ => form_name(form).to_string(),
        };
        Self {
            provider: Some(provider.id.clone()),
            name: provider.name.clone().into(),
            about: Some(about.into()),
            chosen: agent.provider.as_deref() == Some(provider.id.as_str()),
            offered: true,
        }
    }
}

/// Why `agent` cannot be set to a provider: it lists none it can be set to, or does not advertise
/// `providers`.
fn no_provider(agent: &AgentConfig, report: &AgentReport) -> SharedString {
    if report.providers.is_some() {
        rust_i18n::t!("settings.agent.no_provider_listed", agent = agent.name)
    } else {
        rust_i18n::t!("settings.agent.no_provider", agent = agent.name)
    }
    .into_owned()
    .into()
}

// Drawing it.

/// How agent `id` reaches its model; picking another way writes `agents.toml`.
fn access_section(access: Access, id: &str, agents: &Entity<AgentsStore>, cx: &App) -> AnyElement {
    let ways = match access.ways {
        Ways::OwnOnly(about) => {
            let only = ItemGroup::new("model-access", text("settings.agent.access")).item(
                Item::new("agent-own-sign-in")
                    .size(ItemSize::Sm)
                    .title(text("settings.agent.own_sign_in"))
                    .description(about),
            );
            surface("model-access", text("settings.agent.access"), only, cx)
        }
        Ways::Choice(ways) => column()
            .gap(Space::Sm)
            .children(ways.into_iter().map(|way| way_card(way, id, agents)))
            .into_any_element(),
    };
    form_section(
        "access-section",
        text("settings.agent.access"),
        column()
            .gap(Space::Sm)
            .child(ways)
            .children(access.why.map(|why| Label::secondary(why).id("agent-no-provider")))
            .children(
                access
                    .failure
                    .map(|failure| problem_line("agent-access-problem".into(), failure, cx)),
            ),
    )
}

/// The card of `way`, picked when it is agent `id`'s.
fn way_card(way: Way, id: &str, agents: &Entity<AgentsStore>) -> ChoiceCard {
    let card_id = way
        .provider
        .as_deref()
        .map_or(ElementId::from("access-own"), |provider| {
            eid("access-provider", provider)
        });
    let card = ChoiceCard::new(card_id, way.name).selected(way.chosen);
    let card = match way.about {
        Some(about) => card.description(about),
        None => card,
    };
    if !way.offered {
        return card;
    }
    let (agents, id, provider) = (agents.clone(), id.to_owned(), way.provider);
    card.on_click(move |window, cx| {
        let chosen = agents.update(cx, |agents, cx| agents.choose_provider(&id, provider.as_deref(), cx));
        told(chosen, window, cx);
    })
}

/// What can be done to an agent.
#[derive(Debug, Clone, Copy)]
struct Can {
    /// Its program found: not found, the command's row has its own Check again.
    check: bool,
    make_default: bool,
    /// The user added it.
    remove: bool,
}

/// What agent `id` is and supports, as `check` said, or what is wrong; then what can be done.
fn about_section(check: Option<&AgentCheck>, can: Can, id: &str, agents: &Entity<AgentsStore>, cx: &App) -> AnyElement {
    let facts = match check {
        Some(AgentCheck::Said(checked)) => Some(facts(&checked.report, cx)),
        _ => None,
    };
    let state = match check {
        // Not found: "How it starts" says so, with what to do.
        _ if !can.check => None,
        Some(AgentCheck::Failed(error)) => Some(problem_line("agent-problem".into(), error.clone(), cx)),
        Some(AgentCheck::Checking) => Some(Label::secondary(text("settings.agent.checking")).id("agent-checking")),
        _ => None,
    };
    let checking = matches!(check, Some(AgentCheck::Checking));
    form_section(
        "about-section",
        text("settings.agent.about"),
        column()
            .gap(Space::Md)
            .children(facts)
            .children(state)
            .child(actions(can, checking, id, agents)),
    )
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
            protocol.child(fact("agent-deprecated", text("settings.agent.deprecated")).text_color(cx.colors().warning))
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

/// A fact's value, in the facts' step.
fn fact(id: &'static str, value: impl Into<SharedString>) -> Label {
    Label::new(value).id(id).typography(Typography::Sm)
}

/// Checking agent `id` again (`checking` while it is), making it the default, removing it.
fn actions(can: Can, checking: bool, id: &str, agents: &Entity<AgentsStore>) -> impl IntoElement {
    let check = can.check.then(|| {
        let (agents, id) = (agents.clone(), id.to_owned());
        Button::new("agent-check", text("settings.agent.check"))
            .size(ControlSize::Sm)
            .loading(checking)
            .on_click(move |_, _, cx| agents.update(cx, |agents, cx| agents.check(&id, cx)))
    });
    let make_default = can.make_default.then(|| {
        let (agents, id) = (agents.clone(), id.to_owned());
        Button::new("agent-make-default", text("settings.agent.make_default"))
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| {
                let made = agents.update(cx, |agents, cx| agents.make_default(&id, cx));
                told(made, window, cx);
            })
    });
    let remove = can.remove.then(|| {
        let (agents, id) = (agents.clone(), id.to_owned());
        Button::new("agent-remove", text("settings.agent.remove.open"))
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| confirm_remove_agent(&agents, &id, window, cx))
    });
    div()
        .flex()
        .gap(Space::Sm)
        .children(check)
        .children(make_default)
        .children(remove)
}
