//! One agent: its ACP connection, what it can do, its sessions and turns, its process.

use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gargouille_model::agent::{Event, SessionId, SessionState, StopReason, Update};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, BufReader};

use crate::process::{self, Process};
use crate::{AgentCommand, Error, Result, lock, v1};

/// How long `stop` waits for the agent to close each session.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// Where what an agent streams goes.
pub(crate) type OnEvent = Arc<dyn Fn(Event) + Send + Sync>;

/// What an agent said it can do, as far as this crate uses it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgentCapabilities {
    /// It closes a session on request (`session/close`).
    pub close_session: bool,
}

/// One agent, connected and initialised.
///
/// [`Connection::stop`] closes its sessions and ends its process and every process it started.
/// Dropping it without stopping it kills them all at once.
pub struct Connection {
    wire: v1::Wire,
    on_event: OnEvent,
    capabilities: AgentCapabilities,
    /// The sessions opened, closed by `stop`.
    sessions: Mutex<Vec<SessionId>>,
    /// The sessions whose turn was cancelled.
    cancelled: Mutex<HashSet<SessionId>>,
    /// The agent's process, when it runs as one.
    process: Mutex<Option<Process>>,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("capabilities", &self.capabilities)
            .finish_non_exhaustive()
    }
}

impl Connection {
    /// Starts `command` in `folder` and initialises ACP with it. Its standard error goes to the
    /// log.
    ///
    /// Each update the agent streams is given to `on_event`, in order, before the turn it belongs
    /// to ends. `on_event` runs on the connection's dispatch loop: it must not block.
    ///
    /// # Errors
    ///
    /// When the process cannot start, or does not initialise.
    pub async fn spawn(
        command: &AgentCommand,
        folder: &Path,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self> {
        let program = command.program.display().to_string();
        let mut process = tokio::process::Command::new(&command.program);
        process
            .args(&command.args)
            .envs(command.env.iter().map(|(name, value)| (name, value)))
            .current_dir(folder);
        let (process, (stdin, stdout, stderr)) = Process::spawn(process).map_err(|source| Error::Spawn {
            program: program.clone(),
            source,
        })?;
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                tracing::debug!(agent = program, "{line}");
            }
        });
        // Dropped on failure, which kills the process.
        let connection = Self::connect(stdout, stdin, on_event).await?;
        *lock(&connection.process) = Some(process);
        Ok(connection)
    }

    /// Initialises ACP with an agent writing to `reader` and reading from `writer`: a process's
    /// pipes, or an in-process pipe in tests. `on_event` as in [`Connection::spawn`].
    ///
    /// # Errors
    ///
    /// When the agent does not initialise, or speaks another protocol version.
    pub async fn connect<R, W>(reader: R, writer: W, on_event: impl Fn(Event) + Send + Sync + 'static) -> Result<Self>
    where
        R: AsyncRead + Send + 'static,
        W: AsyncWrite + Send + 'static,
    {
        let on_event: OnEvent = Arc::new(on_event);
        let (wire, capabilities) = v1::Wire::connect(reader, writer, Arc::clone(&on_event)).await?;
        Ok(Self {
            wire,
            on_event,
            capabilities,
            sessions: Mutex::new(Vec::new()),
            cancelled: Mutex::new(HashSet::new()),
            process: Mutex::new(None),
        })
    }

    /// What the agent said it can do.
    #[must_use]
    pub fn capabilities(&self) -> AgentCapabilities {
        self.capabilities
    }

    /// Opens a session in `folder`.
    ///
    /// # Errors
    ///
    /// When the agent refuses, or stopped.
    pub async fn new_session(&self, folder: &Path) -> Result<SessionId> {
        let folder = std::path::absolute(folder).map_err(|error| Error::Agent(error.to_string()))?;
        let session = self.wire.new_session(&folder).await?;
        lock(&self.sessions).push(session.clone());
        Ok(session)
    }

    /// Sends `text` to `session`; resolves when the turn ends, after its updates were given to
    /// `on_event`. The session's state is given too: [`SessionState::Running`] first, then
    /// [`SessionState::Idle`] with the stop reason, [`StopReason::Error`] when the turn failed.
    ///
    /// # Errors
    ///
    /// When the agent fails the turn, or stopped.
    pub async fn prompt(&self, session: &SessionId, text: &str) -> Result<StopReason> {
        lock(&self.cancelled).remove(session);
        self.state(session, SessionState::Running);
        let result = self.wire.prompt(session, text).await;
        let cancelled = lock(&self.cancelled).remove(session);
        let stop_reason = match &result {
            Ok(stop_reason) => *stop_reason,
            // An agent may fail a cancelled turn instead of ending it: it ended all the same.
            Err(Error::Agent(_)) if cancelled => StopReason::Cancelled,
            Err(_) => StopReason::Error,
        };
        self.state(session, SessionState::Idle { stop_reason });
        match result {
            Err(error) if stop_reason == StopReason::Error => Err(error),
            _ => Ok(stop_reason),
        }
    }

    /// Asks the agent to end `session`'s current turn: its prompt resolves with
    /// [`StopReason::Cancelled`]. Updates sent until then still arrive.
    ///
    /// # Errors
    ///
    /// When the agent stopped.
    pub fn cancel(&self, session: &SessionId) -> Result<()> {
        lock(&self.cancelled).insert(session.clone());
        self.wire.cancel(session)
    }

    /// Closes the sessions (when the agent can), closes the agent's input and gives it two seconds
    /// to exit, then ends every process it started; resolves once they all ended.
    ///
    /// # Errors
    ///
    /// When the processes cannot be signalled.
    pub async fn stop(&self) -> Result<()> {
        if self.capabilities.close_session {
            let sessions = std::mem::take(&mut *lock(&self.sessions));
            for session in sessions {
                let closed = tokio::time::timeout(CLOSE_WAIT, self.wire.close_session(&session)).await;
                if !matches!(closed, Ok(Ok(()))) {
                    tracing::debug!(%session, "the agent did not close the session");
                }
            }
        }
        self.wire.end();
        let _ = tokio::time::timeout(process::GRACE, self.wire.terminated()).await;
        let process = lock(&self.process).take();
        if let Some(process) = process {
            process.stop().await.map_err(Error::Kill)?;
        }
        Ok(())
    }

    fn state(&self, session: &SessionId, state: SessionState) {
        (self.on_event)(Event {
            session: session.clone(),
            update: Update::State(state),
        });
    }
}
