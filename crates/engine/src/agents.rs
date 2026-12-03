//! Sessions with coding agents: one agent process per session, in memory only.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use gargouille_agent::{AgentCommand, Connection};
use gargouille_model::agent::{Event, SessionId, StopReason};
use tokio::sync::broadcast;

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

pub(crate) async fn start(shared: Arc<Shared>, command: AgentCommand, folder: PathBuf) -> Result<SessionId> {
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
    let session = connection.new_session(&folder).await?;
    let _ = own.set(session.clone());
    let mut sessions = shared.sessions.0.lock().unwrap_or_else(PoisonError::into_inner);
    if sessions.contains_key(&session) {
        // Dropping the connection ends its agent.
        return Err(Error::Agent(gargouille_agent::Error::Agent(format!(
            "session {session} is already running"
        ))));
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
