//! The pages of the agents: the Agents (each agent, how it reaches its model, its version, an
//! old protocol or a problem) and one agent's (how it signs in, what it supports, what can be
//! done to it).

use std::rc::Rc;

use gargouille_engine::AgentConfig;
use gargouille_model::agent::AgentReport;
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use gargouille_ui::{
    Button, ButtonVariant, DescriptionList, Empty, IconName, Item, ItemGroup, ItemSize, Label, Menu, MenuItem,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Entity, SharedString, Window, div};

use super::agents::{AgentCheck, agent_about, agent_command, model_access, program, prompts, sessions, sign_in_about};
use super::layout::{column, form_section, page, surface};
use super::page::{eid, note, problem_line};
use super::{Settings, SettingsPage, SettingsPageView, add_agent, confirm_remove_agent};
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
    settings: &Entity<Settings>,
    id: &str,
    is_default: bool,
    built_in: bool,
) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
    let (settings, id) = (settings.clone(), id.to_owned());
    move |_, _| {
        let mut menu = {
            let (settings, id) = (settings.clone(), id.clone());
            Menu::new().item(MenuItem::new(text("settings.agent.check")).on_click(move |_, _, cx| {
                settings.update(cx, |settings, cx| settings.check_agent(&id, cx));
            }))
        };
        if !is_default {
            let (settings, id) = (settings.clone(), id.clone());
            menu = menu.item(
                MenuItem::new(text("settings.agent.make_default")).on_click(move |_, window, cx| {
                    settings.update(cx, |settings, cx| settings.make_default(&id, window, cx));
                }),
            );
        }
        if !built_in {
            let (settings, id) = (settings.clone(), id.clone());
            menu = menu.separator().item(
                MenuItem::new(text("settings.agent.remove.open"))
                    .destructive()
                    .on_click(move |_, window, cx| confirm_remove_agent(&settings, &id, window, cx)),
            );
        }
        menu
    }
}

impl SettingsPageView {
    /// The agents: Gargouille's own and the user's, each with what it said of itself.
    pub(super) fn agents(&self, settings: &Settings, cx: &App) -> AnyElement {
        if let Err(error) = &settings.agents {
            return Empty::new(
                "agents-unreadable",
                IconName::CircleAlert,
                text("settings.agents.unreadable"),
            )
            .description(error.clone())
            .into_any_element();
        }
        let rows = settings.agents().iter().fold(
            ItemGroup::new("agents", text("settings.section.agents")),
            |group, agent| group.item(self.agent_row(settings, agent, cx)),
        );
        let entity = self.settings.clone();
        page(
            "agents-page",
            text("settings.section.agents"),
            [form_section(
                "agents-section",
                text("settings.section.agents"),
                column()
                    .gap(Space::Md)
                    .child(surface("agents", text("settings.section.agents"), rows, cx))
                    .child(
                        div().flex().child(
                            Button::new("add-agent", text("settings.agent.add.open"))
                                .leading_icon(IconName::Plus)
                                .on_click(move |_, window, cx| add_agent(&entity, window, cx)),
                        ),
                    ),
            )],
        )
        .into_any_element()
    }

    /// One agent's row: its name; how it reaches its model, its version and an old protocol, or
    /// what is wrong; whether it is the default. A click opens its tab.
    fn agent_row(&self, settings: &Settings, agent: &AgentConfig, cx: &App) -> Item {
        let id = agent.id.as_str();
        let installed = settings.installed(id);
        let is_default = settings.is_default_agent(id);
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
            .context_menu(agent_menu(&self.settings, id, is_default, agent.built_in));
        let item = match settings.agent_checks.get(id) {
            _ if !installed => item.description(not_found(agent)),
            Some(AgentCheck::Checking) => item
                .description_element(Label::secondary(text("settings.agent.checking")).id(eid("agent-checking", id))),
            Some(AgentCheck::Failed(error)) => {
                item.description_element(problem_line(eid("agent-problem", id), error.clone(), cx))
            }
            Some(AgentCheck::Said(report)) => item.description(agent_about(report, &agent.name)),
            None => item.description(agent_command(agent)),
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

    /// One agent: how it signs in, as it said; what it is and supports; checking it again,
    /// making it the default, removing it.
    pub(super) fn agent(&self, settings: &Settings, id: &str, cx: &App) -> AnyElement {
        let Some(agent) = settings.agent(id) else {
            return Empty::new("agent-gone", IconName::Bot, text("settings.agent.gone")).into_any_element();
        };
        let check = settings.agent_checks.get(id);
        let report = match check {
            Some(AgentCheck::Said(report)) => Some(report),
            _ => None,
        };
        let mut sections = Vec::new();
        if let Some(report) = report {
            sections.push(form_section(
                "access-section",
                text("settings.agent.access"),
                Self::model_access(agent, report, cx),
            ));
        }
        let state = match check {
            _ if !settings.installed(id) => Some(problem_line("agent-problem".into(), not_found(agent), cx)),
            Some(AgentCheck::Failed(error)) => Some(problem_line("agent-problem".into(), error.clone(), cx)),
            Some(AgentCheck::Checking) => Some(Label::secondary(text("settings.agent.checking")).id("agent-checking")),
            _ => None,
        };
        sections.push(form_section(
            "about-section",
            text("settings.agent.about"),
            column()
                .gap(Space::Md)
                .child(Self::facts(agent, report, cx))
                .children(state)
                .child(self.agent_actions(settings, agent, matches!(check, Some(AgentCheck::Checking)))),
        ));
        page("agent-page", agent.name.clone(), sections).into_any_element()
    }

    /// How an agent reaches its model, as it said: the ways it signs in, or that it manages it.
    fn model_access(agent: &AgentConfig, report: &AgentReport, cx: &App) -> AnyElement {
        let label = model_access(report, &agent.name);
        let rows = if report.sign_in.is_empty() {
            ItemGroup::new("model-access", label).item(
                Item::new("agent-own-sign-in")
                    .size(ItemSize::Sm)
                    .title(text("settings.agent.own_sign_in"))
                    .description(
                        rust_i18n::t!("settings.agent.own_sign_in.description", agent = agent.name).into_owned(),
                    ),
            )
        } else {
            report
                .sign_in
                .iter()
                .fold(ItemGroup::new("model-access", label), |group, method| {
                    group.item(
                        Item::new(eid("sign-in", &method.id))
                            .size(ItemSize::Sm)
                            .title(method.name.clone())
                            .description(sign_in_about(method, agent)),
                    )
                })
        };
        surface("model-access", text("settings.agent.access"), rows, cx)
    }

    /// What an agent is and what it supports, as it said when it was checked, two by two; then
    /// its command, whatever it said, on a line of its own (a path is long).
    fn facts(agent: &AgentConfig, report: Option<&AgentReport>, cx: &App) -> impl IntoElement {
        let said = report.map(|report| {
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
                    protocol.child(
                        fact("agent-deprecated", text("settings.agent.deprecated")).text_color(cx.colors().warning),
                    )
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
        });
        column().gap(Space::Xxs).children(said).child(
            DescriptionList::new("agent-command-facts", text("settings.agent.command")).entry(
                text("settings.agent.command"),
                fact("agent-command", agent_command(agent)),
            ),
        )
    }

    /// Checking `agent` again (`checking` while it is), making it the default, removing it when
    /// the user added it.
    fn agent_actions(&self, settings: &Settings, agent: &AgentConfig, checking: bool) -> impl IntoElement {
        let id = agent.id.clone();
        let check = {
            let (entity, id) = (self.settings.clone(), id.clone());
            Button::new("agent-check", text("settings.agent.check"))
                .size(ControlSize::Sm)
                .loading(checking)
                .on_click(move |_, _, cx| entity.update(cx, |settings, cx| settings.check_agent(&id, cx)))
        };
        let make_default = (!settings.is_default_agent(&id)).then(|| {
            let (entity, id) = (self.settings.clone(), id.clone());
            Button::new("agent-make-default", text("settings.agent.make_default"))
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| {
                    entity.update(cx, |settings, cx| settings.make_default(&id, window, cx));
                })
        });
        let remove = (!agent.built_in).then(|| {
            let (entity, id) = (self.settings.clone(), id.clone());
            Button::new("agent-remove", text("settings.agent.remove.open"))
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| confirm_remove_agent(&entity, &id, window, cx))
        });
        div()
            .flex()
            .gap(Space::Sm)
            .child(check)
            .children(make_default)
            .children(remove)
    }
}
