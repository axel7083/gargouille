//! Coding agents: which ones there are (`agents.toml`), checking them, signing in and out, and
//! their sessions: one agent process per session, in memory only. What an agent asks the user
//! waits for their answer, routed back to it by request id.
//!
//! The config options the user sets (model, effort…) are remembered per agent in the store, and
//! set again on each new session of that agent while it offers them ([`remembered`]).
//!
//! - `config`: `agents.toml` read, over Gargouille's own agents (`defaults.toml`);
//! - `file`: `agents.toml` changed in place.
//!
//! Nothing here depends on which agent it is: what one needs is in its configuration.

mod config;
mod file;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use gargouille_agent::{AgentCommand, Connection};
use gargouille_model::Timestamp;
use gargouille_model::agent::{
    AgentFailure, AgentReport, ConfigOption, ConfigValue, ConfiguredAgent, Event, PermissionAnswer, QuestionAnswer,
    RequestId, SessionId, StopReason, Update,
};
use tokio::sync::broadcast;

pub use config::{AGENTS_VERSION, AgentConfig, AgentsConfig};
pub use file::{AgentsFile, NewAgent};

use crate::{Error, Result, Shared};

/// The running sessions, and the agent each request waiting for the user came from.
#[derive(Default)]
pub(crate) struct Sessions {
    running: Mutex<HashMap<SessionId, Running>>,
    /// Kept up to date by the agents' events; weak, so an agent ends with its session.
    requests: Arc<Mutex<Routes>>,
}

/// Each request's agent, set once it initialised: a request may arrive before.
type Routes = HashMap<RequestId, Agent>;

type Agent = Arc<OnceLock<Weak<Connection>>>;

/// A running session: its agent's connection, and the agent's id in `agents.toml`.
#[derive(Clone)]
struct Running {
    connection: Arc<Connection>,
    agent: String,
}

impl Sessions {
    fn get(&self, session: &SessionId) -> Result<Arc<Connection>> {
        Ok(self.running(session)?.connection)
    }

    fn running(&self, session: &SessionId) -> Result<Running> {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(session)
            .cloned()
            .ok_or_else(|| Error::UnknownSession(session.clone()))
    }

    /// How many sessions run.
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.running.lock().unwrap_or_else(PoisonError::into_inner).len()
    }

    /// The agent request `id` waits on.
    fn asking(&self, id: RequestId) -> Result<Arc<Connection>> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .and_then(|agent| agent.get())
            .and_then(Weak::upgrade)
            .ok_or(Error::UnknownRequest(id))
    }
}

/// Every configured agent, and whether its program is found.
pub(crate) fn list(shared: &Shared) -> Vec<ConfiguredAgent> {
    let path = gargouille_platform::ProgramPath::from_env();
    shared
        .agents
        .agents
        .iter()
        .map(|agent| ConfiguredAgent {
            id: agent.id.clone(),
            name: agent.name.clone(),
            command: agent.command.clone(),
            installed: path.find(&agent.command).is_some(),
            is_default: shared.agents.default.as_ref() == Some(&agent.id),
            built_in: agent.built_in,
        })
        .collect()
}

/// How to start agent `id`: its program found, its arguments and environment.
fn command(shared: &Shared, id: &str) -> Result<AgentCommand> {
    let agent = shared
        .agents
        .agent(id)
        .ok_or_else(|| Error::UnknownAgent(id.to_owned()))?;
    let program = gargouille_platform::find_program(&agent.command).ok_or_else(|| {
        Error::Agent(AgentFailure::NotInstalled {
            command: agent.command.clone(),
        })
    })?;
    Ok(AgentCommand {
        program,
        args: agent.args.clone(),
        env: agent
            .env
            .iter()
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    })
}

/// How many events about a session are held until the agent's session is known.
const HELD: usize = 256;

/// What an agent streams, published: about its own session once known, and about none; its
/// requests routed back to it. The rest is dropped: an agent speaks for its own session only.
///
/// Events about a session before its own is known are held, then the ones about it given in
/// order: the agent may speak about its new session before `session/new` has returned here.
struct Publish {
    events: broadcast::Sender<Event>,
    routes: Arc<Mutex<Routes>>,
    this: Agent,
    own: Mutex<Own>,
}

#[derive(Default)]
struct Own {
    session: Option<SessionId>,
    held: Vec<Event>,
}

impl Publish {
    fn event(&self, event: Event) {
        let mut own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
        match (&event.session, &own.session) {
            (Some(_), None) => {
                // Beyond, a runaway agent: dropped.
                if own.held.len() < HELD {
                    own.held.push(event);
                }
            }
            (Some(session), Some(own)) if session != own => {}
            // Published while `own` is locked: in order with the held ones.
            _ => self.publish(event),
        }
    }

    /// The agent's session is `session`: what was held about it is published, the rest dropped.
    fn own(&self, session: &SessionId) {
        let mut own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
        if own.session.is_some() {
            return;
        }
        for event in std::mem::take(&mut own.held) {
            if event.session.as_ref() == Some(session) {
                self.publish(event);
            }
        }
        own.session = Some(session.clone());
    }

    fn publish(&self, event: Event) {
        let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        match &event.update {
            Update::PermissionRequested(request) => {
                routes.insert(request.id, Arc::clone(&self.this));
            }
            Update::QuestionAsked(question) => {
                routes.insert(question.id, Arc::clone(&self.this));
            }
            Update::RequestClosed { id, .. } => {
                routes.remove(id);
            }
            _ => {}
        }
        drop(routes);
        let _ = self.events.send(event);
    }
}

/// Starts `command` in `folder`, what it streams published ([`Publish`]): its session is told
/// to the [`Publish`] once known.
async fn spawn(shared: &Shared, command: &AgentCommand, folder: &Path) -> Result<(Arc<Connection>, Arc<Publish>)> {
    let publish = Arc::new(Publish {
        events: shared.agent_events.clone(),
        routes: Arc::clone(&shared.sessions.requests),
        this: Agent::default(),
        own: Mutex::default(),
    });
    let connection = Connection::spawn(command, folder, {
        let publish = Arc::clone(&publish);
        move |event: Event| publish.event(event)
    })
    .await?;
    let connection = Arc::new(connection);
    let _ = publish.this.set(Arc::downgrade(&connection));
    Ok((connection, publish))
}

/// Agent `id`, started for a question about itself: in the temporary directory, no session. What
/// it asks meanwhile (signing in, say) is published.
async fn started(shared: &Shared, id: &str) -> Result<Arc<Connection>> {
    let (connection, _) = spawn(shared, &command(shared, id)?, &std::env::temp_dir()).await?;
    Ok(connection)
}

/// Stops `connection`, then gives `result`.
async fn stopped<T>(connection: Arc<Connection>, result: gargouille_agent::Result<T>) -> Result<T> {
    if let Err(error) = connection.stop().await {
        tracing::warn!("{error}");
    }
    Ok(result?)
}

pub(crate) async fn check(shared: &Shared, id: &str) -> Result<AgentReport> {
    let connection = started(shared, id).await?;
    let report = connection.report().clone();
    stopped(connection, Ok(report)).await
}

pub(crate) async fn sign_in(shared: &Shared, id: &str, method: &str) -> Result<()> {
    let connection = started(shared, id).await?;
    let signed_in = connection.sign_in(method).await;
    stopped(connection, signed_in).await
}

pub(crate) async fn sign_out(shared: &Shared, id: &str) -> Result<()> {
    let connection = started(shared, id).await?;
    let signed_out = connection.sign_out().await;
    stopped(connection, signed_out).await
}

pub(crate) async fn start(shared: Arc<Shared>, agent: String, folder: PathBuf) -> Result<SessionId> {
    let command = command(&shared, &agent)?;
    let (connection, publish) = spawn(&shared, &command, &folder).await?;
    let session = connection.new_session(&folder).await;
    // Signed out, say: the agent is ended, the failure told.
    let session = match session {
        Ok(session) => session,
        Err(error) => return stopped(connection, Err(error)).await,
    };
    // The agent gone meanwhile: ended, the failure told.
    if let Err(error) = remembered(&shared, &agent, &connection, &session).await {
        return stopped(connection, Err(error)).await;
    }
    let mut sessions = shared.sessions.running.lock().unwrap_or_else(PoisonError::into_inner);
    if sessions.contains_key(&session) {
        // Dropping the connection ends its agent.
        return Err(Error::Agent(AgentFailure::Other {
            code: None,
            message: format!("session {session} is already running"),
        }));
    }
    publish.own(&session);
    sessions.insert(session.clone(), Running { connection, agent });
    Ok(session)
}

/// Sets on `session`, new, the config options the user chose for `agent` and it still offers
/// with that value, where they differ: in the agent's order, the options read again after each
/// one, since one may change the others (a model, its efforts). A choice not offered is kept for
/// later sessions. A choice refused is logged; only the agent stopping or crashing fails the
/// session.
async fn remembered(
    shared: &Shared,
    agent: &str,
    connection: &Connection,
    session: &SessionId,
) -> gargouille_agent::Result<()> {
    let id = agent.to_owned();
    let choices = match shared.store(move |store| store.read(|r| r.agent_choices(&id))).await {
        Ok(choices) => choices.into_iter().collect::<HashMap<_, _>>(),
        Err(error) => {
            tracing::warn!(agent, "cannot read the agent's remembered choices: {error}");
            return Ok(());
        }
    };
    // Each option is set once at most: an agent changing it back cannot loop.
    let mut tried = HashSet::new();
    while let Some((id, value)) = next_choice(&connection.config_options(session), &choices, &tried) {
        tried.insert(id.clone());
        match connection.set_config_option(session, &id, value).await {
            Ok(_) => {}
            Err(
                error @ (gargouille_agent::Error::Stopped
                | gargouille_agent::Error::Failure(AgentFailure::Crashed { .. })),
            ) => {
                return Err(error);
            }
            Err(error) => tracing::warn!(agent, %session, option = id, "cannot set a remembered choice: {error}"),
        }
    }
    Ok(())
}

/// The first of `options` with a choice it allows and does not have, not `tried` yet.
fn next_choice(
    options: &[ConfigOption],
    choices: &HashMap<String, ConfigValue>,
    tried: &HashSet<String>,
) -> Option<(String, ConfigValue)> {
    options.iter().find_map(|option| {
        let value = choices.get(&option.id)?;
        (!tried.contains(&option.id) && option.check(value).is_ok() && option.current() != *value)
            .then(|| (option.id.clone(), value.clone()))
    })
}

pub(crate) async fn prompt(shared: &Shared, session: SessionId, text: String) -> Result<StopReason> {
    let connection = shared.sessions.get(&session)?;
    Ok(connection.prompt(&session, &text).await?)
}

/// Sets config option `id` of `session`, then remembers it for its agent's next sessions.
pub(crate) async fn set_config_option(
    shared: &Shared,
    session: SessionId,
    id: String,
    value: ConfigValue,
) -> Result<Vec<ConfigOption>> {
    let Running { connection, agent } = shared.sessions.running(&session)?;
    let options = connection.set_config_option(&session, &id, value.clone()).await?;
    shared
        .store(move |store| store.write(|w| w.set_agent_choice(&agent, &id, &value, Timestamp::now())))
        .await?;
    Ok(options)
}

pub(crate) fn cancel(shared: &Shared, session: &SessionId) -> Result<()> {
    Ok(shared.sessions.get(session)?.cancel(session)?)
}

pub(crate) async fn stop(shared: &Shared, session: SessionId) -> Result<()> {
    let connection = shared
        .sessions
        .running
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&session)
        .ok_or(Error::UnknownSession(session))?
        .connection;
    Ok(connection.stop().await?)
}

pub(crate) fn answer_permission(shared: &Shared, id: RequestId, answer: PermissionAnswer) -> Result<()> {
    Ok(shared.sessions.asking(id)?.answer_permission(id, answer)?)
}

pub(crate) fn answer_question(shared: &Shared, id: RequestId, answer: QuestionAnswer) -> Result<()> {
    Ok(shared.sessions.asking(id)?.answer_question(id, answer)?)
}

/// The channel agent events are published on.
pub(crate) fn channel() -> broadcast::Sender<Event> {
    broadcast::channel(1024).0
}
