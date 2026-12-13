//! Sessions with coding agents: the Agents place's list ([`SessionsView`]), a session's tab
//! ([`SessionPanel`]: its head (agent, folder, state, actions), its conversation, config options,
//! commands, usage and background work; for a session working in git, its changes
//! ([`SessionChanges`]) and pushing its worktree) and its details ([`SessionDetails`]: where it
//! works, its sub-agents), the items linked to
//! it ([`Margin`]: those its turns opened or pushed offered first), starting a session
//! ([`new_session`], in a worktree for an item of a repository Gargouille's git reaches), and what
//! can be done to one ([`act`]: rename, mark done, close, delete). Every change goes through the
//! engine; the views see it through the bridge.

mod attachments;
mod background;
mod changes;
mod conversation;
mod details;
mod draft;
mod links;
mod panel;
mod push;
mod repository;
mod start;
mod workplace;

use std::path::PathBuf;
use std::sync::Arc;

use gargouille_engine::{AgentFailure, Engine, Error};
use gargouille_model::agent::{
    ConfiguredAgent, SessionAbout, SessionKey, SessionState, SessionStatus, StartOptions, StopReason, UnsavedWork,
    Workplace, WorktreeAt, WorktreeRequest,
};
use gargouille_model::{ItemKey, ItemRef, ItemState, ItemType, SourceIdentity};
use gargouille_ui::tokens::ControlSize;
use gargouille_ui::{
    AgentState, AlertDialog, AlertVariant, Button, ButtonVariant, Dialog, DropdownMenu, Empty, Field, Form,
    GroupedList, IconName, IndexPath, Input, InputState, ItemMark, ListBox, ListGroup, Menu, MenuItem, Notification,
    RadioGroup, SearchableVec, Select, SelectState, SessionRow as SessionRowView, SessionSetting, open_alert_dialog,
    open_dialog, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Task, Window, div};

pub use self::background::SessionBackground;
pub use self::changes::SessionChanges;
pub use self::details::SessionDetails;
pub use self::draft::{DraftEvent, DraftPanel};
pub use self::links::{Linked, Listed, Margin, OpenHandler};
pub use self::panel::{SessionPanel, SessionView};
pub(crate) use self::start::{Reads, conversation_start, start_column};
use crate::state::{Bridge, SessionList, SessionRow};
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
        Error::Attachment(error) => rust_i18n::t!("session.error.attachment", why = error.to_string())
            .into_owned()
            .into(),
        // A first message that did not start its session: why.
        Error::Unsent(unsent) => explain(&unsent.error),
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
        SessionAction::Delete => confirm_delete(Arc::clone(engine), session, title, window, cx),
    }
}

/// Asks before deleting `session`, once its worktree is checked: what would be lost of it said
/// first (changes not committed, untracked files, commits never pushed), or the usual question.
fn confirm_delete(engine: Arc<Engine>, session: SessionKey, title: SharedString, window: &mut Window, cx: &mut App) {
    if checking_delete(session, cx) {
        return;
    }
    let checking = engine.unsaved_work(session);
    let task = window.spawn(cx, async move |cx| {
        let checked = checking.await;
        // Deleted meanwhile (elsewhere, or by an earlier question): nothing to ask.
        let there = engine.session(session).await.map_or(true, |stored| stored.is_some());
        let _ = cx.update(|window, cx| {
            if cx.has_global::<DeleteCheck>() {
                cx.global_mut::<DeleteCheck>().0.take();
            }
            window.refresh();
            if !there {
                return;
            }
            let (description, confirm) = delete_question(&checked);
            open_alert_dialog(window, cx, move |_, _| {
                let engine = Arc::clone(&engine);
                AlertDialog::new(
                    rust_i18n::t!("session.delete.title", session = title).into_owned(),
                    description.clone(),
                    confirm.clone(),
                    text("dialog.cancel"),
                )
                .destructive()
                .on_confirm(move |window, cx| run(engine.delete_session(session), window, cx))
            });
        });
    });
    // One check at a time: one asked for another session replaces it (dropped, it is cancelled).
    cx.set_global(DeleteCheck(Some((session, task))));
    window.refresh();
}

/// The worktree being checked before a session is deleted, one at a time.
#[derive(Default)]
struct DeleteCheck(Option<(SessionKey, Task<()>)>);

impl gpui_kit::Global for DeleteCheck {}

/// Whether `session`'s worktree is being checked before it is deleted: its delete action waits.
#[must_use]
pub fn checking_delete(session: SessionKey, cx: &App) -> bool {
    cx.try_global::<DeleteCheck>()
        .and_then(|check| check.0.as_ref())
        .is_some_and(|(checked, _)| *checked == session)
}

/// What the question deleting a session says, as its worktree was `checked`, and its verb.
fn delete_question(checked: &Result<Option<UnsavedWork>, Error>) -> (SharedString, SharedString) {
    let work = match checked {
        Ok(None) => return (text("session.delete.description"), text("session.delete.confirm")),
        Ok(Some(work)) => work,
        Err(error) => {
            return (
                rust_i18n::t!("session.delete.unchecked", why = explain(error).to_string())
                    .into_owned()
                    .into(),
                text("session.delete.anyway"),
            );
        }
    };
    let count = |count: usize, one: &str, other: &str| {
        (count > 0).then(|| {
            if count == 1 {
                text(one).to_string()
            } else {
                rust_i18n::t!(other, count = count).into_owned()
            }
        })
    };
    let mut parts: Vec<String> = [
        count(
            work.changed,
            "session.delete.changed.one",
            "session.delete.changed.other",
        ),
        count(
            work.untracked,
            "session.delete.untracked.one",
            "session.delete.untracked.other",
        ),
        count(
            work.unpushed,
            "session.delete.unpushed.one",
            "session.delete.unpushed.other",
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    let lost = match parts.pop() {
        Some(last) if !parts.is_empty() => {
            rust_i18n::t!("session.delete.and", rest = parts.join(", "), last = last).into_owned()
        }
        Some(last) => last,
        None => String::new(),
    };
    let mut said = match &work.branch {
        Some(branch) => rust_i18n::t!("session.delete.unsaved", lost = lost, branch = branch).into_owned(),
        None => rust_i18n::t!("session.delete.unsaved_no_branch", lost = lost).into_owned(),
    };
    if work.unpushed > 0 {
        said.push(' ');
        said.push_str(&text("session.delete.push_first"));
    }
    (said.into(), text("session.delete.anyway"))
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

/// Where a session about an item may work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// In git, the folder being a clone: a worktree of its own, or the clone itself.
    Git(WorktreeAt),
    /// In the folder, without git.
    Folder,
}

impl Place {
    /// What the choice says.
    fn label(self) -> SharedString {
        text(match self {
            Self::Git(WorktreeAt::Change(_)) => "session.new.where.change",
            Self::Git(WorktreeAt::DefaultBranch) => "session.new.where.default_branch",
            Self::Git(WorktreeAt::Clone) => "session.new.where.clone",
            Self::Folder => "session.new.where.folder",
        })
    }
}

/// Where a session about `about` may work, the first the one chosen at first: for a pull or
/// merge request, at its head; for another item of a repository, at its default branch; or in
/// the clone; or, as for any session, in the folder. Nothing in git for an item of no repository.
fn places(about: &ItemKey) -> Vec<Place> {
    let start = match about.item() {
        ItemRef::Change(number) => vec![
            Place::Git(WorktreeAt::Change(*number)),
            Place::Git(WorktreeAt::DefaultBranch),
        ],
        ItemRef::Issue(_) => vec![Place::Git(WorktreeAt::DefaultBranch)],
        ItemRef::Ticket(_) => return Vec::new(),
    };
    start
        .into_iter()
        .chain([Place::Git(WorktreeAt::Clone), Place::Folder])
        .collect()
}

/// A session about an item, started from it: the item, and the connection Gargouille's git
/// reaches its repository through, when it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// The item.
    pub key: ItemKey,
    /// The connection it is read through, when Gargouille's git reaches its repositories.
    pub git: Option<String>,
}

/// The form starting a session: the agent, the folder, where it works, what went wrong with each.
struct NewSessionForm {
    /// The agents, in the picker's order.
    agents: Vec<ConfiguredAgent>,
    agent: Entity<SelectState<SearchableVec<SharedString>>>,
    folder: Entity<InputState>,
    /// The item it is about.
    about: ItemKey,
    /// The connection a worktree is made through; where it may work, and the one chosen.
    git: Option<String>,
    places: Vec<Place>,
    place: usize,
    /// The repository it works in, for an item Gargouille's git reaches: picked, cloned on
    /// demand.
    repository: Option<repository::RepositoryPicker>,
    /// What the form last wrote in the folder field (a clone it found): replaced when another
    /// is found, unless the user wrote their own.
    folder_suggested: String,
    engine: Arc<Engine>,
    /// What is wrong with the agent: none chosen, or it could not start.
    agent_error: Option<SharedString>,
    /// What is wrong with the folder.
    folder_error: Option<SharedString>,
    /// What is wrong with where it works: the clone, the worktree.
    place_error: Option<SharedString>,
    starting: Option<Task<()>>,
    /// Following the list until the agents are read.
    following: Option<Subscription>,
}

/// How agent `agent` is offered: its name, said not installed when its program is not found.
pub(crate) fn agent_label(agent: &ConfiguredAgent) -> SharedString {
    if agent.installed {
        agent.name.clone().into()
    } else {
        rust_i18n::t!("session.new.not_installed", agent = agent.name)
            .into_owned()
            .into()
    }
}

/// What the agent picker where a conversation starts says, among `agents` with `chosen` chosen:
/// the agents are being read (none yet), none is installed, or the agent the session starts
/// with.
pub(crate) fn start_picker_label(agents: &[ConfiguredAgent], chosen: Option<&str>) -> SharedString {
    match crate::state::agent_for(agents, chosen) {
        None => text("start.agent.loading"),
        Some(_) if !agents.iter().any(|agent| agent.installed) => text("start.agent.none"),
        Some(agent) => agent_label(agent),
    }
}

/// The agent picker where a conversation starts, its button `id`: the agents of `list`, the one
/// `chosen` (the default until the user chooses) checked, each given to `choose`; the way to
/// Settings › Agents after them (`settings`). It says when the agents are being read, and when
/// none is installed.
pub(crate) fn agent_picker(
    id: &'static str,
    list: Entity<SessionList>,
    chosen: Option<String>,
    choose: impl Fn(String, &mut Window, &mut App) + 'static,
    settings: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> DropdownMenu {
    let label = start_picker_label(list.read(cx).agents(), chosen.as_deref());
    let menu = agent_menu(list, chosen, choose, settings);
    DropdownMenu::new(
        Button::new(id, label)
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm),
        move |window, cx| menu(window, cx),
    )
}

/// The agent a new session starts with, as the first of its settings under its composer
/// ([`SessionSetting`]), its button `id`: what [`agent_picker`] offers, named "Agent".
pub(crate) fn agent_setting(
    id: &'static str,
    list: Entity<SessionList>,
    chosen: Option<String>,
    choose: impl Fn(String, &mut Window, &mut App) + 'static,
    settings: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> SessionSetting {
    let label = start_picker_label(list.read(cx).agents(), chosen.as_deref());
    let menu = agent_menu(list, chosen, choose, settings);
    SessionSetting::new(id, text("start.agent.name"), IconName::Bot, label).menu(move |window, cx| menu(window, cx))
}

/// The menu of an agent picker: the agents of `list`, `chosen` (or the default one) checked,
/// each given to `choose`, then the way to Settings › Agents (`settings`). Read as it opens, not
/// on every frame.
fn agent_menu(
    list: Entity<SessionList>,
    chosen: Option<String>,
    choose: impl Fn(String, &mut Window, &mut App) + 'static,
    settings: impl Fn(&mut Window, &mut App) + 'static,
) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
    let (choose, settings) = (std::rc::Rc::new(choose), std::rc::Rc::new(settings));
    move |_, cx| {
        let list = list.read(cx);
        let checked = list.agent_for(chosen.as_deref()).map(|agent| agent.id.clone());
        let menu = list.agents().iter().fold(Menu::new(), |menu, agent| {
            let (choose, id) = (std::rc::Rc::clone(&choose), agent.id.clone());
            menu.item(
                MenuItem::new(agent_label(agent))
                    .checked(Some(&agent.id) == checked.as_ref())
                    .on_click(move |_, window, cx| choose(id.clone(), window, cx)),
            )
        });
        let menu = if list.agents().is_empty() {
            menu
        } else {
            menu.separator()
        };
        let settings = std::rc::Rc::clone(&settings);
        menu.item(
            MenuItem::new(text("start.agent.settings"))
                .icon(IconName::Settings2)
                .on_click(move |_, window, cx| settings(window, cx)),
        )
    }
}

/// Offers the configured agents in `form`'s picker, `chosen` (the user's choice, where the
/// conversation starts) selected, or else the default one.
fn fill_agents(
    form: &Entity<NewSessionForm>,
    list: &Entity<SessionList>,
    chosen: Option<&str>,
    window: &mut Window,
    cx: &mut App,
) {
    let agents = list.read(cx).agents().to_vec();
    if agents.is_empty() {
        return;
    }
    let names: Vec<SharedString> = agents.iter().map(agent_label).collect();
    let chosen = crate::state::agent_for(&agents, chosen)
        .and_then(|chosen| agents.iter().position(|agent| agent.id == chosen.id))
        .unwrap_or_default();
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

/// Opens the form starting a session about item `about` (in a worktree when Gargouille's git
/// reaches its repository), agent `chosen` selected in it (the default one when none is); once
/// it started, `started` opens it. A session about no item starts from a draft
/// ([`DraftPanel`]).
pub fn new_session(
    bridge: &Entity<Bridge>,
    about: &About,
    chosen: Option<String>,
    started: impl Fn(StartedSession, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let git = about.git.clone();
    let picked = git
        .as_ref()
        .map(|connection| (connection.clone(), about.key.path().to_owned()));
    let places = if git.is_some() { places(&about.key) } else { Vec::new() };
    let about = &about.key;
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
    let suggested = folder.clone();
    let folder = cx.new(|cx| InputState::new(window, cx).default_value(folder));
    let form_engine = Arc::clone(&engine);
    let form = cx.new(|cx| NewSessionForm {
        agents: Vec::new(),
        agent,
        folder,
        about: about.clone(),
        git,
        places,
        place: 0,
        repository: picked.map(|(connection, item)| repository::RepositoryPicker::new(connection, item, window, cx)),
        folder_suggested: suggested,
        engine: form_engine,
        agent_error: None,
        folder_error: None,
        place_error: None,
        starting: None,
        following: None,
    });
    form.update(cx, |form, cx| {
        form.list_repositories(false, window, cx);
        form.check_clone(window, cx);
    });
    fill_agents(&form, &list, chosen.as_deref(), window, cx);
    // The agents are read with the first sessions: a form opened before shows them once read.
    let weak = form.downgrade();
    let following = window.observe(&list, cx, move |list, window, cx| {
        if let Some(form) = weak.upgrade()
            && form.read(cx).agents.is_empty()
        {
            fill_agents(&form, &list, chosen.as_deref(), window, cx);
        }
    });
    form.update(cx, |form, _| form.following = Some(following));
    let started: Started = std::rc::Rc::new(started);
    let title = rust_i18n::t!("session.new.title_about", item = engine.reference(about)).into_owned();
    open_dialog(window, cx, move |_, cx| {
        let (body, start, engine, started) = (form.clone(), form.clone(), Arc::clone(&engine), started.clone());
        let starting = {
            let form = form.read(cx);
            form.starting.is_some()
                || form
                    .repository
                    .as_ref()
                    .is_some_and(repository::RepositoryPicker::cloning)
        };
        Dialog::new(title.clone())
            .description(text("session.new.description"))
            .body(move |_, cx| render_new_session(&body, cx))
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

/// The form starting a session: the agent, the folder, and where it works for an item in git.
fn render_new_session(body: &Entity<NewSessionForm>, cx: &App) -> gpui_kit::AnyElement {
    let chooser = body.clone();
    let form = body.read(cx);
    let place = form.places.get(form.place).copied();
    let folder_said = match place {
        Some(Place::Git(WorktreeAt::Clone)) => "session.new.folder.clone",
        Some(Place::Git(_)) if form.repository.is_some() => "session.new.folder.worktree_or_clone",
        Some(Place::Git(_)) => "session.new.folder.worktree",
        Some(Place::Folder) | None => "session.new.folder.description",
    };
    let fields = Form::new("new-session-form", text("session.new.title")).field(
        Field::new("new-session-agent", text("session.new.agent"))
            .error(form.agent_error.clone())
            .control(Select::new(
                "new-session-agent-select",
                &form.agent,
                text("session.new.agent"),
            )),
    );
    let fields = if form.repository.is_some() {
        fields.field(repository::render_repository(body, cx))
    } else {
        fields
    };
    let fields = fields.field(
        Field::new("new-session-folder", text("session.new.folder"))
            .description(text(folder_said))
            .error(form.folder_error.clone())
            .control(Input::new(
                "new-session-folder-input",
                &form.folder,
                text("session.new.folder"),
            )),
    );
    if form.places.is_empty() {
        return fields.into_any_element();
    }
    let choice = form
        .places
        .iter()
        .fold(
            RadioGroup::new("new-session-where", text("session.new.where")),
            |group, place| group.option(place.label()),
        )
        .selected(Some(form.place))
        .on_change(move |index, window, cx| {
            chooser.update(cx, |form, cx| {
                form.place = *index;
                form.place_error = None;
                cx.notify();
            });
            window.refresh();
        });
    fields
        .field(
            Field::new("new-session-where-field", text("session.new.where"))
                .error(form.place_error.clone())
                .control(choice),
        )
        .into_any_element()
}

/// What comes before starting the session `form` describes: nothing while a start or a clone
/// runs; in git with no folder written, Gargouille's clone (cloned first, `started` called once
/// the session started, when it is not there: `None`, as when the agent cannot start).
fn before_start(
    form: &Entity<NewSessionForm>,
    engine: &Arc<Engine>,
    started: Started,
    window: &mut Window,
    cx: &mut App,
) -> Option<(Started, Option<PathBuf>)> {
    let (busy, cannot_start) = {
        let state = form.read(cx);
        let busy = state.starting.is_some()
            || state
                .repository
                .as_ref()
                .is_some_and(repository::RepositoryPicker::cloning);
        // By its place in the picker: two agents may share a name. What would keep it from
        // starting, said before anything is cloned for it.
        let chosen = match state
            .agent
            .read(cx)
            .selected_index(cx)
            .and_then(|chosen| state.agents.get(chosen.row))
        {
            None => Some(text("session.new.no_agent")),
            Some(agent) if !agent.installed => Some(
                rust_i18n::t!("session.error.not_installed", command = agent.command)
                    .into_owned()
                    .into(),
            ),
            Some(_) => None,
        };
        (busy, chosen)
    };
    if busy {
        return None;
    }
    // In git with no folder written: in Gargouille's own clone, cloned first when it is not.
    let (in_git, own_clone) = {
        let state = form.read(cx);
        let in_git = matches!(state.places.get(state.place), Some(Place::Git(_)))
            && state.folder.read(cx).value().trim().is_empty();
        let own_clone = state.repository.as_ref().map(|repository| match &repository.clone {
            repository::CloneState::Cloned(path) => Some(path.clone()),
            _ => None,
        });
        (in_git, own_clone)
    };
    let own_clone = match (in_git, own_clone) {
        (true, Some(Some(path))) => Some(path),
        // Nothing is cloned for a start that would fail.
        (true, Some(None)) if cannot_start.is_some() => {
            form.update(cx, |form, cx| {
                form.agent_error = cannot_start;
                cx.notify();
            });
            window.refresh();
            return None;
        }
        (true, Some(None)) => {
            let engine = Arc::clone(engine);
            form.update(cx, |form, cx| {
                form.clone_repository(Some((engine, started)), window, cx);
            });
            return None;
        }
        _ => None,
    };
    Some((started, own_clone))
}

/// Starts the session `form` describes; closes the dialog once it started, or says why not.
fn start_from(
    form: &Entity<NewSessionForm>,
    engine: &Arc<Engine>,
    started: Started,
    window: &mut Window,
    cx: &mut App,
) {
    let Some((started, own_clone)) = before_start(form, engine, started, window, cx) else {
        return;
    };
    let (agent, folder, about, worktree) = {
        let state = form.read(cx);
        // By its place in the picker: two agents may share a name.
        let agent = state
            .agent
            .read(cx)
            .selected_index(cx)
            .and_then(|chosen| state.agents.get(chosen.row))
            .map(|agent| (agent.id.clone(), SharedString::from(agent.name.clone())));
        let folder = own_clone.unwrap_or_else(|| PathBuf::from(state.folder.read(cx).value().trim()));
        // In git: through the item's connection, in its repository.
        let worktree = match (state.places.get(state.place), &state.git) {
            (Some(Place::Git(at)), Some(connection)) => Some(WorktreeRequest {
                connection: connection.clone(),
                repository: state
                    .repository
                    .as_ref()
                    .map_or_else(|| state.about.path().to_owned(), |repository| repository.chosen.clone()),
                at: *at,
            }),
            _ => None,
        };
        (agent, folder, state.about.clone(), worktree)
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
    let in_git = worktree.is_some();
    let options = StartOptions {
        about: Some(SessionAbout::Item(about.clone())),
        ..StartOptions::default()
    };
    let workplace = match worktree {
        Some(request) => Workplace::Worktree { clone: folder, request },
        None => Workplace::Folder(folder),
    };
    let start = engine.start_session(agent, workplace, options);
    let weak = form.downgrade();
    let task = window.spawn(cx, async move |cx| {
        let outcome = start.await;
        let _ = cx.update(|window, cx| {
            let _ = weak.update(cx, |form, cx| {
                form.starting = None;
                // The folder was checked: what fails now is the agent's start, or, in git, the
                // clone or the worktree.
                match outcome.as_ref().err() {
                    Some(error @ (Error::Agent(_) | Error::UnknownAgent(_))) => form.agent_error = Some(explain(error)),
                    Some(error) if in_git => form.place_error = Some(crate::state::explain_git(error)),
                    Some(error) => form.agent_error = Some(explain(error)),
                    None => {}
                }
                cx.notify();
            });
            if let Ok(key) = outcome {
                gargouille_ui::close_dialog(window, cx);
                started(
                    StartedSession {
                        key,
                        agent: name,
                        about: Some(about),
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
        form.place_error = None;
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
        let view = cx.entity();
        for (at, members) in groups.iter().enumerate() {
            // Built as they show: only the rows in view.
            let members: Vec<_> = members.iter().filter_map(|&row| rows.get(row)).cloned().collect();
            let view = view.clone();
            grouped = grouped.group(
                ListGroup::new(format!("session-group-{at}"), text(titles[at]))
                    .count(members.len())
                    .open(at == 0)
                    .rows(members.len(), move |row, _, cx| {
                        view.update(cx, |view, cx| view.render_row(&members[row], keyboard, cx))
                    }),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, installed: bool, is_default: bool) -> ConfiguredAgent {
        ConfiguredAgent {
            id: id.into(),
            name: id.to_uppercase(),
            command: id.into(),
            installed,
            is_default,
            built_in: false,
            provider: None,
            outdated_sessions: 0,
        }
    }

    #[test]
    fn the_chosen_agent_else_the_default_else_the_first() {
        let agents = [agent("a", true, false), agent("b", true, true), agent("c", true, false)];
        let id = |chosen| crate::state::agent_for(&agents, chosen).map(|agent| agent.id.as_str());
        assert_eq!(id(Some("c")), Some("c"));
        assert_eq!(id(Some("gone")), Some("b"), "a removed one: the default");
        assert_eq!(id(None), Some("b"));
        let no_default = [agent("a", true, false), agent("c", true, false)];
        assert_eq!(
            crate::state::agent_for(&no_default, None).map(|agent| agent.id.as_str()),
            Some("a")
        );
        assert!(crate::state::agent_for(&[], None).is_none());
    }

    #[test]
    fn the_start_picker_says_what_it_knows() {
        assert_eq!(start_picker_label(&[], None), "Reading the agents…", "not read yet");
        let none = [agent("a", false, true), agent("b", false, false)];
        assert_eq!(start_picker_label(&none, None), "No agent installed");
        let some = [agent("a", false, true), agent("b", true, false)];
        assert_eq!(
            start_picker_label(&some, None),
            "A (not installed)",
            "the default, not installed"
        );
        assert_eq!(start_picker_label(&some, Some("b")), "B");
    }
}
