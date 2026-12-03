//! Coding agents: which ones there are (`agents.toml`), checking them, signing in and out, and
//! their sessions: one agent process per session, in memory only.
//!
//! - `config`: `agents.toml` read, over Gargouille's own agents (`defaults.toml`);
//! - `file`: `agents.toml` changed in place.
//!
//! Nothing here depends on which agent it is: what one needs is in its configuration.

mod config;
mod file;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use gargouille_agent::{AgentCommand, Connection};
use gargouille_model::agent::{AgentFailure, AgentReport, ConfiguredAgent, Event, SessionId, StopReason};
use tokio::sync::broadcast;

pub use config::{AGENTS_VERSION, AgentConfig, AgentsConfig};
pub use file::{AgentsFile, NewAgent};

use crate::{Error, Result, Shared};

/// The running sessions.
#[derive(Default)]
pub(crate) struct Sessions(Mutex<HashMap<SessionId, Arc<Connection>>>);

impl Sessions {
    fn get(&self, session: &SessionId) -> Result<Arc<Connection>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(session)
            .cloned()
            .ok_or_else(|| Error::UnknownSession(session.clone()))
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

/// Agent `id`, started for a question about itself: in the temporary directory, no session.
async fn started(shared: &Shared, id: &str) -> Result<Connection> {
    Ok(Connection::spawn(&command(shared, id)?, &std::env::temp_dir(), |_| {}).await?)
}

/// Stops `connection`, then gives `result`.
async fn stopped<T>(connection: Connection, result: gargouille_agent::Result<T>) -> Result<T> {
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
    let events = shared.agent_events.clone();
    // An agent speaks for its own session only: what it says about another is dropped.
    let own = Arc::new(OnceLock::new());
    let connection = Connection::spawn(&command, &folder, {
        let own = Arc::clone(&own);
        move |event: Event| {
            if own.get() == Some(&event.session) {
                let _ = events.send(event);
            }
        }
    })
    .await?;
    let session = connection.new_session(&folder).await;
    // Signed out, say: the agent is ended, the failure told.
    let session = match session {
        Ok(session) => session,
        Err(error) => return stopped(connection, Err(error)).await,
    };
    let _ = own.set(session.clone());
    let mut sessions = shared.sessions.0.lock().unwrap_or_else(PoisonError::into_inner);
    if sessions.contains_key(&session) {
        // Dropping the connection ends its agent.
        return Err(Error::Agent(AgentFailure::Other {
            code: None,
            message: format!("session {session} is already running"),
        }));
    }
    sessions.insert(session.clone(), Arc::new(connection));
    Ok(session)
}

pub(crate) async fn prompt(shared: &Shared, session: SessionId, text: String) -> Result<StopReason> {
    let connection = shared.sessions.get(&session)?;
    Ok(connection.prompt(&session, &text).await?)
}

pub(crate) fn cancel(shared: &Shared, session: &SessionId) -> Result<()> {
    Ok(shared.sessions.get(session)?.cancel(session)?)
}

pub(crate) async fn stop(shared: &Shared, session: SessionId) -> Result<()> {
    let connection = shared
        .sessions
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&session)
        .ok_or(Error::UnknownSession(session))?;
    Ok(connection.stop().await?)
}

/// The channel agent events are published on.
pub(crate) fn channel() -> broadcast::Sender<Event> {
    broadcast::channel(1024).0
}
