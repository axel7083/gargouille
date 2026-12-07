//! Sessions with coding agents: the Agents place's list ([`SessionsView`]), a session's tab
//! ([`SessionPanel`]: its conversation, config options, commands and usage) and its details
//! ([`SessionDetails`]: its sub-agents and background work), starting a session
//! ([`new_session`]), and what can be done to one ([`act`]: rename, mark done, close, delete). Every change goes through the engine; the views
//! see it through the bridge.

mod conversation;
mod details;
mod panel;

use std::path::PathBuf;
use std::sync::Arc;

use gargouille_engine::{AgentFailure, Engine, Error};
use gargouille_model::agent::{
    ConfiguredAgent, SessionAbout, SessionKey, SessionState, SessionStatus, StartOptions, StopReason,
};
use gargouille_model::{ItemKey, ItemState, ItemType, SourceIdentity};
use gargouille_ui::{
    AgentState, AlertDialog, AlertVariant, Dialog, Empty, Field, Form, GroupedList, IconName, IndexPath, Input,
    InputState, ItemMark, ListBox, ListGroup, Menu, MenuItem, Notification, SearchableVec, Select, SelectState,
    SessionRow as SessionRowView, open_alert_dialog, open_dialog, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Task, Window, div};

pub use self::details::SessionDetails;
pub use self::panel::SessionPanel;
use crate::state::{Bridge, SessionList, SessionRow, reference};
use crate::text;

/// What can be done to a session, from its tab or its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    /// Give it a title of the user's own.
    Rename,
    /// Mark it done, or not.
    ToggleDone,
    /// End its agent; it stays, closed, and may be resumed.
    Close,
    /// Delete it and its transcript, once confirmed.
    Delete,
}

/// A session chosen in the list, to open in its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenSession(pub SessionKey);

/// The user asked for a new session, from the empty list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartSession;

/// How a session's state shows: what its agent is doing, in a word.
#[must_use]
pub fn agent_state(status: SessionStatus, state: Option<&SessionState>, unread: bool) -> (AgentState, SharedString) {
    let (state, key) = match (status, state) {
        (SessionStatus::Closed, _) => (AgentState::Done, "session.state.closed"),
        (SessionStatus::Detached, _) => (AgentState::Done, "session.state.detached"),
        (SessionStatus::Open, Some(SessionState::RequiresAction)) => (AgentState::NeedsYou, "session.state.needs_you"),
        (SessionStatus::Open, Some(SessionState::Running)) => (AgentState::Working, "session.state.running"),
        (SessionStatus::Open, Some(SessionState::Idle { error: Some(_), .. })) => {
            (AgentState::Failed, "session.state.failed")
        }
        (SessionStatus::Open, Some(SessionState::Idle { stop_reason, .. })) => match stop_reason {
            StopReason::EndTurn => (AgentState::Done, "session.state.idle"),
            StopReason::Cancelled => (AgentState::Done, "session.state.cancelled"),
            StopReason::MaxTokens => (AgentState::Failed, "session.state.max_tokens"),
            StopReason::MaxTurnRequests => (AgentState::Failed, "session.state.max_turn_requests"),
            StopReason::Refusal => (AgentState::Failed, "session.state.refused"),
            StopReason::Error => (AgentState::Failed, "session.state.failed"),
            StopReason::Other => (AgentState::Done, "session.state.stopped"),
        },
        (SessionStatus::Open, Some(SessionState::Unknown) | None) => (AgentState::Done, "session.state.idle"),
    };
    let label = text(key);
    if unread && state != AgentState::Working && state != AgentState::NeedsYou {
        return (
            state,
            rust_i18n::t!("session.state.unread", state = label).into_owned().into(),
        );
    }
    (state, label)
}

/// What went wrong with an engine call, as the user is told.
#[must_use]
pub fn explain(error: &Error) -> SharedString {
    match error {
        Error::Agent(AgentFailure::NotInstalled { command }) => {
            rust_i18n::t!("session.error.not_installed", command = command)
                .into_owned()
                .into()
        }
        Error::Agent(AgentFailure::SignInRequired { .. }) => text("session.error.sign_in"),
        Error::NotRunning(_) => text("session.error.not_running"),
        Error::Prompt(error) => rust_i18n::t!("session.error.prompt", why = error.to_string())
            .into_owned()
            .into(),
        error => error.to_string().into(),
    }
}

/// Does `action` to `session` (called `title`, `done` or not): a dialog first for renaming and
/// deleting. What goes wrong is told in a notification.
pub fn act(
    engine: &Arc<Engine>,
    session: SessionKey,
    title: SharedString,
    done: bool,
    action: SessionAction,
    window: &mut Window,
    cx: &mut App,
) {
    match action {
        SessionAction::Rename => rename(Arc::clone(engine), session, title, window, cx),
        SessionAction::ToggleDone => run(engine.mark_session_done(session, !done), window, cx),
        SessionAction::Close => run(engine.close_session(session), window, cx),
        SessionAction::Delete => {
            let engine = Arc::clone(engine);
            open_alert_dialog(window, cx, move |_, _| {
                let engine = Arc::clone(&engine);
                AlertDialog::new(
                    rust_i18n::t!("session.delete.title", session = title).into_owned(),
                    text("session.delete.description"),
                    text("session.delete.confirm"),
                    text("dialog.cancel"),
                )
                .destructive()
                .on_confirm(move |window, cx| run(engine.delete_session(session), window, cx))
            });
        }
    }
}

/// Waits for `call`; tells what went wrong.
fn run<T: Send + 'static>(call: gargouille_engine::Handle<T>, window: &mut Window, cx: &mut App) {
    // One-shot: it ends with the engine's answer, which the bridge shows; only a failure is told.
    #[allow(
        clippy::disallowed_methods,
        reason = "one-shot engine call; its result shows through the bridge"
    )]
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = call.await {
                let said = explain(&error);
                let _ = cx.update(|window, cx| {
                    push_notification(window, cx, Notification::new(AlertVariant::Destructive, said));
                });
            }
        })
        .detach();
}

/// Asks for a new title for `session`.
fn rename(engine: Arc<Engine>, session: SessionKey, title: SharedString, window: &mut Window, cx: &mut App) {
    let input = cx.new(|cx| InputState::new(window, cx).default_value(title));
    open_dialog(window, cx, move |_, _| {
        let (engine, field, input) = (Arc::clone(&engine), input.clone(), input.clone());
        Dialog::new(text("session.rename.title"))
            .body(move |_, _| {
                Form::new("rename-form", text("session.rename.title"))
                    .field(
                        Field::new("rename-field", text("session.rename.label")).control(Input::new(
                            "rename-input",
                            &field,
                            text("session.rename.label"),
                        )),
                    )
                    .into_any_element()
            })
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .action(text("session.rename.save"), true, move |_, window, cx| {
                let title = input.read(cx).value().trim().to_owned();
                run(engine.rename_session(session, Some(title)), window, cx);
            })
    });
}

/// A session just started from the form: what its tab shows before the session is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartedSession {
    /// The session.
    pub key: SessionKey,
    /// Its agent's name.
    pub agent: SharedString,
    /// The item it is about.
    pub about: Option<ItemKey>,
}

/// What opens a session once it started.
type Started = std::rc::Rc<dyn Fn(StartedSession, &mut Window, &mut App)>;

/// The form starting a session: the agent, the folder, what went wrong with each.
struct NewSessionForm {
    /// The agents, in the picker's order.
    agents: Vec<ConfiguredAgent>,
    agent: Entity<SelectState<SearchableVec<SharedString>>>,
    folder: Entity<InputState>,
    about: Option<ItemKey>,
    /// What is wrong with the agent: none chosen, or it could not start.
    agent_error: Option<SharedString>,
    /// What is wrong with the folder.
    folder_error: Option<SharedString>,
    starting: Option<Task<()>>,
    /// Following the list until the agents are read.
    following: Option<Subscription>,
}

/// Offers the configured agents in `form`'s picker, the default one chosen.
fn fill_agents(form: &Entity<NewSessionForm>, list: &Entity<SessionList>, window: &mut Window, cx: &mut App) {
    let agents = list.read(cx).agents().to_vec();
    if agents.is_empty() {
        return;
    }
    let names: Vec<SharedString> = agents
        .iter()
        .map(|agent| {
            if agent.installed {
                agent.name.clone().into()
            } else {
                rust_i18n::t!("session.new.not_installed", agent = agent.name)
                    .into_owned()
                    .into()
            }
        })
        .collect();
    let chosen = agents.iter().position(|agent| agent.is_default).unwrap_or_default();
    let picker = form.read(cx).agent.clone();
    picker.update(cx, |picker, cx| {
        picker.set_items(SearchableVec::new(names), window, cx);
        picker.set_selected_index(Some(IndexPath::default().row(chosen)), window, cx);
    });
    form.update(cx, |form, cx| {
        form.agents = agents;
        cx.notify();
    });
}

/// Opens the form starting a session (about `about`, when it is about an item); once it
/// started, `started` opens it.
pub fn new_session(
    bridge: &Entity<Bridge>,
    about: Option<&ItemKey>,
    started: impl Fn(StartedSession, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let (engine, list) = {
        let bridge = bridge.read(cx);
        (Arc::clone(bridge.engine()), bridge.sessions().clone())
    };
    let folder = list
        .read(cx)
        .last_folder()
        .map(PathBuf::from)
        .or_else(std::env::home_dir)
        .map_or_else(String::new, |folder| folder.display().to_string());
    let agent = cx.new(|cx| SelectState::new(SearchableVec::new(Vec::new()), None, window, cx));
    let folder = cx.new(|cx| InputState::new(window, cx).default_value(folder));
    let form = cx.new(|_| NewSessionForm {
        agents: Vec::new(),
        agent,
        folder,
        about: about.cloned(),
        agent_error: None,
        folder_error: None,
        starting: None,
        following: None,
    });
    fill_agents(&form, &list, window, cx);
    // The agents are read with the first sessions: a form opened before shows them once read.
    let weak = form.downgrade();
    let following = window.observe(&list, cx, move |list, window, cx| {
        if let Some(form) = weak.upgrade()
            && form.read(cx).agents.is_empty()
        {
            fill_agents(&form, &list, window, cx);
        }
    });
    form.update(cx, |form, _| form.following = Some(following));
    let started: Started = std::rc::Rc::new(started);
    let title = match about {
        Some(key) => rust_i18n::t!("session.new.title_about", item = reference(key)).into_owned(),
        None => text("session.new.title").to_string(),
    };
    open_dialog(window, cx, move |_, cx| {
        let (body, start, engine, started) = (form.clone(), form.clone(), Arc::clone(&engine), started.clone());
        let starting = form.read(cx).starting.is_some();
        Dialog::new(title.clone())
            .description(text("session.new.description"))
            .body(move |_, cx| {
                let form = body.read(cx);
                Form::new("new-session-form", text("session.new.title"))
                    .field(
                        Field::new("new-session-agent", text("session.new.agent"))
                            .error(form.agent_error.clone())
                            .control(Select::new(
                                "new-session-agent-select",
                                &form.agent,
                                text("session.new.agent"),
                            )),
                    )
                    .field(
                        Field::new("new-session-folder", text("session.new.folder"))
                            .description(text("session.new.folder.description"))
                            .error(form.folder_error.clone())
                            .control(Input::new(
                                "new-session-folder-input",
                                &form.folder,
                                text("session.new.folder"),
                            )),
                    )
                    .into_any_element()
            })
            .action(text("dialog.cancel"), false, |_, _, _| {})
            .checked_action(
                text(if starting {
                    "session.new.starting"
                } else {
                    "session.new.start"
                }),
                true,
                move |_, window, cx| {
                    start_from(&start, &engine, started.clone(), window, cx);
                    false
                },
            )
    });
}

/// Starts the session `form` describes; closes the dialog once it started, or says why not.
fn start_from(
    form: &Entity<NewSessionForm>,
    engine: &Arc<Engine>,
    started: Started,
    window: &mut Window,
    cx: &mut App,
) {
    let (agent, folder, about) = {
        let state = form.read(cx);
        if state.starting.is_some() {
            return;
        }
        // By its place in the picker: two agents may share a name.
        let agent = state
            .agent
            .read(cx)
            .selected_index(cx)
            .and_then(|chosen| state.agents.get(chosen.row))
            .map(|agent| (agent.id.clone(), SharedString::from(agent.name.clone())));
        let folder = PathBuf::from(state.folder.read(cx).value().trim());
        (agent, folder, state.about.clone())
    };
    let agent_error = agent.is_none().then(|| text("session.new.no_agent"));
    let folder_error = (!folder.is_dir()).then(|| text("session.new.no_folder"));
    let Some((agent, name)) = agent.filter(|_| agent_error.is_none() && folder_error.is_none()) else {
        form.update(cx, |form, cx| {
            form.agent_error = agent_error;
            form.folder_error = folder_error;
            cx.notify();
        });
        return;
    };
    let options = StartOptions {
        about: about.clone().map(SessionAbout::Item),
        ..StartOptions::default()
    };
    let start = engine.start_session(agent, folder, options);
    let weak = form.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let outcome = start.await;
        let _ = cx.update(|window, cx| {
            let _ = weak.update(cx, |form, cx| {
                form.starting = None;
                // The folder was checked: what fails now is the agent's start.
                form.agent_error = outcome.as_ref().err().map(explain);
                cx.notify();
            });
            if let Ok(key) = outcome {
                gargouille_ui::close_dialog(window, cx);
                started(
                    StartedSession {
                        key,
                        agent: name,
                        about,
                    },
                    window,
                    cx,
                );
            }
            window.refresh();
        });
    });
    form.update(cx, |form, cx| {
        form.agent_error = None;
        form.folder_error = None;
        form.starting = Some(task);
        cx.notify();
    });
    window.refresh();
}

/// The Agents place's list: the sessions in progress, then those done; choosing one opens it in
/// a tab ([`OpenSession`]).
pub struct SessionsView {
    engine: Arc<Engine>,
    list: Entity<SessionList>,
    /// The sources' marks, by kind, for the rows of sessions about an item.
    sources: Vec<SourceIdentity>,
    selected: Option<SessionKey>,
    /// The rows of each group, as indices into the list's rows; computed when it changes.
    groups: [Vec<usize>; 2],
    focus: FocusHandle,
    _list: Subscription,
}

impl std::fmt::Debug for SessionsView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionsView")
            .field("selected", &self.selected)
            .field("groups", &self.groups)
            .finish_non_exhaustive()
    }
}

impl EventEmitter<OpenSession> for SessionsView {}
impl EventEmitter<StartSession> for SessionsView {}

impl SessionsView {
    /// The sessions of `bridge`; rows about an item show the mark of its source among `sources`.
    pub fn new(bridge: &Entity<Bridge>, sources: Vec<SourceIdentity>, cx: &mut Context<Self>) -> Self {
        let (engine, list) = {
            let bridge = bridge.read(cx);
            (Arc::clone(bridge.engine()), bridge.sessions().clone())
        };
        let observe = cx.observe(&list, |view, _, cx| {
            view.regroup(cx);
            cx.notify();
        });
        let mut view = Self {
            engine,
            list,
            sources,
            selected: None,
            groups: [Vec::new(), Vec::new()],
            focus: cx.focus_handle(),
            _list: observe,
        };
        view.regroup(cx);
        view
    }

    /// The list it shows.
    #[must_use]
    pub fn list(&self) -> &Entity<SessionList> {
        &self.list
    }

    /// Whether the keyboard is in the list: its panel's actions show.
    #[must_use]
    pub fn has_focus(&self, window: &Window, cx: &App) -> bool {
        self.focus.contains_focused(window, cx)
    }

    /// How many sessions are in progress (not done).
    #[must_use]
    pub fn count(&self) -> usize {
        self.groups[0].len()
    }

    /// How many sessions wait for the user.
    #[must_use]
    pub fn needs_me(&self, cx: &App) -> usize {
        self.list
            .read(cx)
            .rows()
            .iter()
            .filter(|row| matches!(row.state, Some(SessionState::RequiresAction)) && !row.done)
            .count()
    }

    /// Chooses `key`: it is selected, and opened in its tab.
    pub fn select(&mut self, key: SessionKey, cx: &mut Context<Self>) {
        self.set_selected(Some(key), cx);
        cx.emit(OpenSession(key));
    }

    /// Selects `key` without opening it: the list follows the active tab.
    pub fn set_selected(&mut self, key: Option<SessionKey>, cx: &mut Context<Self>) {
        if self.selected != key {
            self.selected = key;
            cx.notify();
        }
    }

    fn regroup(&mut self, cx: &mut Context<Self>) {
        let rows = self.list.read(cx).rows();
        let (done, open): (Vec<usize>, Vec<usize>) = (0..rows.len()).partition(|&at| rows[at].done);
        self.groups = [open, done];
    }

    fn selected_place(&self, cx: &App) -> Option<(usize, usize)> {
        let selected = self.selected?;
        let rows = self.list.read(cx).rows();
        self.groups.iter().enumerate().find_map(|(group, members)| {
            members
                .iter()
                .position(|&at| rows.get(at).is_some_and(|row| row.key == selected))
                .map(|place| (group, place))
        })
    }

    fn render_row(&self, row: &SessionRow, keyboard: bool, cx: &mut Context<Self>) -> SessionRowView {
        let key = row.key;
        let (state, label) = agent_state(row.status, row.state.as_ref(), row.unread);
        let selected = self.selected == Some(key);
        let source = row
            .about
            .as_ref()
            .and_then(|about| self.sources.iter().find(|source| source.id == about.kind()).copied());
        let mut view = SessionRowView::new(format!("session-row-{}", key.0), row.title.clone(), state, label)
            .last(format!("{} · {}", row.agent, row.folder))
            .selected(selected)
            .highlighted(selected && keyboard)
            .on_click(cx.listener(move |view, _, _, cx| view.select(key, cx)));
        if let (Some(about), Some(source)) = (&row.about, source) {
            view = view.about(ItemMark::new(kind_of(about), ItemState::Unknown, source));
        }
        let (engine, title, done) = (Arc::clone(&self.engine), row.title.clone(), row.done);
        let open = row.status == SessionStatus::Open;
        let weak = cx.entity().downgrade();
        view.context_menu(move |_, _| {
            let item = |label: &str, icon: IconName, action: SessionAction| {
                let (engine, title) = (Arc::clone(&engine), title.clone());
                MenuItem::new(text(label))
                    .icon(icon)
                    .on_click(move |_, window, cx| act(&engine, key, title.clone(), done, action, window, cx))
            };
            let view = weak.clone();
            let menu = Menu::new()
                .item(
                    MenuItem::new(text("session.open"))
                        .icon(IconName::Bot)
                        .on_click(move |_, _, cx| {
                            let _ = view.update(cx, |view, cx| view.select(key, cx));
                        }),
                )
                .separator()
                .item(item("session.rename", IconName::FilePen, SessionAction::Rename))
                .item(item(
                    if done { "session.not_done" } else { "session.done" },
                    IconName::Check,
                    SessionAction::ToggleDone,
                ));
            // Only an open session's agent can be ended, as in its tab.
            let menu = if open {
                menu.item(item("session.close", IconName::CircleX, SessionAction::Close))
            } else {
                menu
            };
            menu.separator()
                .item(item("session.delete", IconName::Trash, SessionAction::Delete).destructive())
        })
    }
}

/// The kind an item's key says, before the item is read.
fn kind_of(key: &ItemKey) -> ItemType {
    match key.item() {
        gargouille_model::ItemRef::Issue(_) => ItemType::Issue,
        gargouille_model::ItemRef::Change(_) => ItemType::PullRequest,
        gargouille_model::ItemRef::Ticket(_) => ItemType::Ticket,
    }
}

impl Render for SessionsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list.read(cx);
        if list.rows().is_empty() {
            let (title, description) = if list.loaded() {
                (text("agents.empty.title"), text("agents.empty.description"))
            } else {
                (text("agents.loading"), SharedString::default())
            };
            let id = if list.loaded() {
                "agents-empty"
            } else {
                "agents-loading"
            };
            return div().id("sessions").size_full().child(
                Empty::new(id, IconName::Bot, title).description(description).action(
                    gargouille_ui::Button::new("agents-empty-new", text("session.new.title"))
                        .variant(gargouille_ui::ButtonVariant::Primary)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(StartSession))),
                ),
            );
        }
        let keyboard = ListBox::shows_focus(&self.focus, window);
        let rows = list.rows().to_vec();
        let groups = self.groups.clone();
        let titles = ["agents.group.open", "agents.group.done"];
        let mut grouped = GroupedList::new("session-rows", text("agents.list"));
        for (at, members) in groups.iter().enumerate() {
            let views: Vec<_> = members
                .iter()
                .filter_map(|&row| rows.get(row))
                .map(|row| self.render_row(row, keyboard, cx))
                .collect();
            grouped = grouped.group(
                ListGroup::new(format!("session-group-{at}"), text(titles[at]))
                    .count(views.len())
                    .open(at == 0)
                    .rows(views),
            );
        }
        let selected = self.selected_place(cx);
        let places = groups.clone();
        let keys = rows.iter().map(|row| row.key).collect::<Vec<_>>();
        div().id("sessions").size_full().child(grouped.keys(
            &self.focus,
            selected,
            cx.listener(move |view, &(group, place): &(usize, usize), _, cx| {
                if let Some(key) = places
                    .get(group)
                    .and_then(|members| members.get(place))
                    .and_then(|&row| keys.get(row))
                {
                    view.select(*key, cx);
                }
            }),
        ))
    }
}
