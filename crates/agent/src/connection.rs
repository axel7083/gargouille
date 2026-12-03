//! One agent: its ACP connection, what it said about itself, its sessions and turns, its process.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gargouille_model::agent::{
    AgentFailure, AgentReport, Event, SessionId, SessionState, SignInKind, StopReason, Update,
};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::process::{self, Process, StderrTail};
use crate::{AgentCommand, Error, Result, lock, v1};

/// How long `stop` waits for the agent to close each session.
const CLOSE_WAIT: Duration = Duration::from_secs(2);

/// Where what an agent streams goes.
pub(crate) type OnEvent = Arc<dyn Fn(Event) + Send + Sync>;

/// One agent, connected and initialised.
///
/// [`Connection::stop`] closes its sessions and ends its process and every process it started.
/// Dropping it without stopping it kills them all at once.
pub struct Connection {
    wire: v1::Wire,
    on_event: OnEvent,
    report: AgentReport,
    /// The sessions opened, closed by `stop`.
    sessions: Mutex<Vec<SessionId>>,
    /// The sessions whose turn was cancelled.
    cancelled: Mutex<HashSet<SessionId>>,
    /// The agent's process, when it runs as one.
    process: tokio::sync::Mutex<Option<Running>>,
    /// `stop` was called: the end of the connection is not a crash.
    stopping: AtomicBool,
}

/// The agent's process and the end of its standard error.
struct Running {
    process: Process,
    stderr: StderrTail,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("report", &self.report)
            .finish_non_exhaustive()
    }
}

impl Connection {
    /// Starts `command` in `folder` and initialises ACP with it. Its standard error goes to the
    /// log; its last lines are told if it crashes.
    ///
    /// Each update the agent streams is given to `on_event`, in order, before the turn it belongs
    /// to ends. `on_event` runs on the connection's dispatch loop: it must not block.
    ///
    /// # Errors
    ///
    /// [`AgentFailure::NotInstalled`] when the program cannot be found; another failure when it
    /// cannot start, or does not initialise.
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
        let (process, (stdin, stdout, stderr)) = Process::spawn(process).map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Error::Failure(AgentFailure::NotInstalled {
                    command: program.clone(),
                })
            } else {
                Error::other(format!("cannot start {program}: {error}"))
            }
        })?;
        let mut running = Running {
            process,
            stderr: StderrTail::read(stderr, program),
        };
        match Self::connect(stdout, stdin, on_event).await {
            Ok(connection) => {
                *connection.process.lock().await = Some(running);
                Ok(connection)
            }
            // Dropped, which kills the process.
            Err(error) => Err(crashed(&mut running, error).await),
        }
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
        let (wire, report) = v1::Wire::connect(reader, writer, Arc::clone(&on_event)).await?;
        Ok(Self {
            wire,
            on_event,
            report,
            sessions: Mutex::new(Vec::new()),
            cancelled: Mutex::new(HashSet::new()),
            process: tokio::sync::Mutex::new(None),
            stopping: AtomicBool::new(false),
        })
    }

    /// What the agent said about itself when initialised: who it is, what it can do, how to sign
    /// in.
    #[must_use]
    pub fn report(&self) -> &AgentReport {
        &self.report
    }

    /// Signs in with `method`, one of the agent's own ([`SignInKind::Agent`]). A method run in a
    /// terminal is never sent: the user runs it.
    ///
    /// # Errors
    ///
    /// [`AgentFailure::Unsupported`] for a method the agent did not advertise, or one run in a
    /// terminal; the agent's failure when it refuses.
    pub async fn sign_in(&self, method: &str) -> Result<()> {
        match self.report.sign_in.iter().find(|advertised| advertised.id == method) {
            Some(advertised) if advertised.kind == SignInKind::Agent => {
                let signed_in = self.wire.authenticate(method).await;
                self.explain(signed_in).await
            }
            Some(_) => Err(unsupported(format!(
                "signing in with {method:?} here: run it in a terminal"
            ))),
            None => Err(unsupported(format!("a sign-in method {method:?}"))),
        }
    }

    /// Signs out, when the agent advertised it can.
    ///
    /// # Errors
    ///
    /// [`AgentFailure::Unsupported`] when it did not; the agent's failure when it refuses.
    pub async fn sign_out(&self) -> Result<()> {
        if !self.report.sign_out {
            return Err(unsupported("signing out"));
        }
        let signed_out = self.wire.logout().await;
        self.explain(signed_out).await
    }

    /// Opens a session in `folder`.
    ///
    /// # Errors
    ///
    /// When the agent refuses ([`AgentFailure::SignInRequired`] when signed out), or stopped.
    pub async fn new_session(&self, folder: &Path) -> Result<SessionId> {
        let folder = std::path::absolute(folder).map_err(Error::other)?;
        let session = self.wire.new_session(&folder).await;
        let session = self.explain(session).await?;
        lock(&self.sessions).push(session.clone());
        Ok(session)
    }

    /// Sends `text` to `session`; resolves when the turn ends, after its updates were given to
    /// `on_event`. The session's state is given too: [`SessionState::Running`] first, then
    /// [`SessionState::Idle`] with the stop reason, [`StopReason::Error`] when the turn failed.
    ///
    /// # Errors
    ///
    /// When the agent fails the turn ([`AgentFailure::Crashed`] when its process ended), or
    /// stopped. A cancelled turn is not an error.
    pub async fn prompt(&self, session: &SessionId, text: &str) -> Result<StopReason> {
        lock(&self.cancelled).remove(session);
        self.state(session, SessionState::Running);
        let result = self.wire.prompt(session, text).await;
        let result = self.explain(result).await;
        let cancelled = lock(&self.cancelled).remove(session);
        let stop_reason = match &result {
            Ok(stop_reason) => *stop_reason,
            // An agent may fail a cancelled turn instead of ending it: it ended all the same.
            Err(Error::Failure(AgentFailure::Other { .. })) if cancelled => StopReason::Cancelled,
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
        self.stopping.store(true, Ordering::Relaxed);
        if self.report.sessions.close {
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
        let running = self.process.lock().await.take();
        if let Some(running) = running {
            running.process.stop().await.map_err(Error::Kill)?;
        }
        Ok(())
    }

    /// `result`, its end of the connection told as a crash when the agent's process ended by
    /// itself.
    async fn explain<T>(&self, result: Result<T>) -> Result<T> {
        match result {
            Err(Error::Stopped) if !self.stopping.load(Ordering::Relaxed) => {
                let mut running = self.process.lock().await;
                match running.as_mut() {
                    Some(running) => Err(crashed(running, Error::Stopped).await),
                    None => Err(Error::Stopped),
                }
            }
            result => result,
        }
    }

    fn state(&self, session: &SessionId, state: SessionState) {
        (self.on_event)(Event {
            session: session.clone(),
            update: Update::State(state),
        });
    }
}

/// `error`, as [`AgentFailure::Crashed`] when the connection ended because the process did.
async fn crashed(running: &mut Running, error: Error) -> Error {
    if !matches!(error, Error::Stopped) {
        return error;
    }
    match running.process.exited(process::GRACE).await {
        Some(status) => AgentFailure::Crashed {
            status: status.to_string(),
            stderr: running.stderr.last_lines(process::GRACE).await,
        }
        .into(),
        None => error,
    }
}

fn unsupported(what: impl Into<String>) -> Error {
    AgentFailure::Unsupported { what: what.into() }.into()
}
