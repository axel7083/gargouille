//! Coding agents: which ones there are (`agents.toml`), checking them, signing in and out, and
//! their sessions: one agent process per running session. What an agent asks the user waits for
//! their answer, routed back to it by request id.
//!
//! Sessions are stored ([`gargouille_store`]): each has Gargouille's own key, and its transcript
//! is written from what its agent publishes (`transcript`), so nothing depends on the agent
//! replaying it. A session is opened (`session/new`), reattached (`session/resume` when the agent
//! advertises it; never `session/load`), closed (`session/close` when advertised, then the agent
//! stopped) and deleted (here always; at the agent with `session/delete` when advertised, best
//! effort). A session whose agent cannot resume it stays as history: detached.
//!
//! A session's system prompt goes as ACP's `systemPrompt` when its agent takes one, else before
//! the text of its first prompt, once: [`SystemPromptSent`] remembers how.
//!
//! The config options the user sets (model, effort…) are remembered per agent in the store, and
//! set again on each new session of that agent while it offers them ([`remembered`]).
//!
//! - `config`: `agents.toml` read, over Gargouille's own agents (`defaults.toml`);
//! - `file`: `agents.toml` changed in place;
//! - `transcript`: what agents tell, written to the store in order, in batches.
//!
//! Nothing here depends on which agent it is: what one needs is in its configuration.

mod config;
mod file;
mod transcript;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use gargouille_agent::{AgentCommand, Connection, SessionSetup};
use gargouille_model::Timestamp;
use gargouille_model::agent::{
    AgentDeletion, AgentFailure, AgentReport, AgentSession, ConfigOption, ConfigValue, ConfiguredAgent, Event,
    PermissionAnswer, PromptContent, PromptSupport, QuestionAnswer, RequestId, SessionEvent, SessionId, SessionKey,
    SessionStatus, SessionSummary, StartOptions, StopReason, SystemPromptSent, Update,
};
use gargouille_store::NewSession;
use tokio::sync::broadcast;

pub use config::{AGENTS_VERSION, AgentConfig, AgentsConfig};
pub use file::{AgentsFile, NewAgent};
pub(crate) use transcript::Queue;

use crate::{Error, Result, Shared};

/// The running sessions, and the agent each request waiting for the user came from.
#[derive(Default)]
pub(crate) struct Sessions {
    running: Mutex<HashMap<SessionKey, Running>>,
    /// Kept up to date by the agents' events; weak, so an agent ends with its session.
    requests: Arc<Mutex<Routes>>,
    /// Each running session's registration, so that the end of a former agent does not detach a
    /// later one.
    generation: AtomicU64,
}

/// Each request's agent, set once it initialised (a request may arrive before), and its stored
/// session, if any.
type Routes = HashMap<RequestId, Route>;

#[derive(Clone)]
struct Route {
    agent: Agent,
    session: Option<SessionKey>,
}

type Agent = Arc<OnceLock<Weak<Connection>>>;

/// A running session: its agent's connection, the agent's id in `agents.toml`, and its session.
#[derive(Clone)]
struct Running {
    connection: Arc<Connection>,
    agent: String,
    agent_session: SessionId,
    generation: u64,
}

impl Sessions {
    fn running(&self, session: SessionKey) -> Option<Running> {
        self.lock().get(&session).cloned()
    }

    fn take(&self, session: SessionKey) -> Option<Running> {
        self.lock().remove(&session)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<SessionKey, Running>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// How many sessions run.
    #[cfg(test)]
    pub(crate) fn count(&self) -> usize {
        self.lock().len()
    }

    /// The agent request `id` waits on, and its stored session.
    fn asking(&self, id: RequestId) -> Result<(Arc<Connection>, Option<SessionKey>)> {
        let route = self
            .requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .cloned()
            .ok_or(Error::UnknownRequest(id))?;
        let connection = route
            .agent
            .get()
            .and_then(Weak::upgrade)
            .ok_or(Error::UnknownRequest(id))?;
        Ok((connection, route.session))
    }
}

/// Session `key`'s running agent: [`Error::NotRunning`] when it is stored without one,
/// [`Error::UnknownSession`] when it is not stored.
async fn running(shared: &Shared, key: SessionKey) -> Result<Running> {
    if let Some(running) = shared.sessions.running(key) {
        return Ok(running);
    }
    summary(shared, key).await?;
    Err(Error::NotRunning(key))
}

/// Stored session `key`; [`Error::UnknownSession`] when it is not stored.
async fn summary(shared: &Shared, key: SessionKey) -> Result<SessionSummary> {
    shared
        .store(move |store| store.read(|r| r.session(key)))
        .await?
        .ok_or(Error::UnknownSession(key))
}

/// Writes with `write` and publishes what changed.
async fn written<T: Send + 'static>(
    shared: &Shared,
    write: impl FnOnce(&mut gargouille_store::Writer<'_>) -> gargouille_store::Result<T> + Send + 'static,
) -> Result<T> {
    let (value, commit) = shared.store(move |store| store.write(write)).await?;
    shared.publish(commit);
    Ok(value)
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
/// order: the agent may speak about its new session before `session/new` has returned here. Once
/// known, they are published under the stored session's key, and written to its transcript in
/// the same order.
struct Publish {
    events: broadcast::Sender<SessionEvent>,
    routes: Arc<Mutex<Routes>>,
    transcripts: Queue,
    this: Agent,
    own: Mutex<Own>,
}

#[derive(Default)]
struct Own {
    /// The agent's session, and the stored one.
    session: Option<(SessionId, SessionKey)>,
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
            (Some(session), Some((own, _))) if session != own => {}
            // Published while `own` is locked: in order with the held ones.
            (Some(_), Some((_, key))) => self.publish(Some(*key), event.update),
            (None, _) => self.publish(None, event.update),
        }
    }

    /// The agent's session is `session`, stored as `key`: what was held about it is published,
    /// the rest dropped.
    fn own(&self, session: &SessionId, key: SessionKey) {
        let mut own = self.own.lock().unwrap_or_else(PoisonError::into_inner);
        if own.session.is_some() {
            return;
        }
        for event in std::mem::take(&mut own.held) {
            if event.session.as_ref() == Some(session) {
                self.publish(Some(key), event.update);
            }
        }
        own.session = Some((session.clone(), key));
    }

    fn publish(&self, session: Option<SessionKey>, update: Update) {
        let mut routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner);
        let route = || Route {
            agent: Arc::clone(&self.this),
            session,
        };
        match &update {
            Update::PermissionRequested(request) => {
                routes.insert(request.id, route());
            }
            Update::QuestionAsked(question) => {
                routes.insert(question.id, route());
            }
            Update::RequestClosed { id, .. } => {
                routes.remove(id);
            }
            _ => {}
        }
        drop(routes);
        // Shared, never copied: by the transcript's writer and every listener.
        let update = Arc::new(update);
        if let Some(session) = session {
            self.transcripts.update(session, Arc::clone(&update));
        }
        if self.events.receiver_count() > 0 {
            let _ = self.events.send(SessionEvent { session, update });
        }
    }
}

/// Starts `command` in `folder`, what it streams published ([`Publish`]): its session is told
/// to the [`Publish`] once known.
async fn spawn(shared: &Shared, command: &AgentCommand, folder: &Path) -> Result<(Arc<Connection>, Arc<Publish>)> {
    let publish = Arc::new(Publish {
        events: shared.agent_events.clone(),
        routes: Arc::clone(&shared.sessions.requests),
        transcripts: shared.transcripts.clone(),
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
    end(connection).await;
    Ok(result?)
}

/// Stops `connection`; a failure is only logged.
async fn end(connection: Arc<Connection>) {
    if let Err(error) = connection.stop().await {
        tracing::warn!("{error}");
    }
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

/// `path`, absolute (from the engine's working directory).
fn absolute(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).map_err(|error| Error::Config(format!("{}: {error}", path.display())))
}

pub(crate) async fn start(
    shared: Arc<Shared>,
    agent: String,
    folder: PathBuf,
    options: StartOptions,
) -> Result<SessionKey> {
    let command = command(&shared, &agent)?;
    let folder = absolute(&folder)?;
    let directories = options
        .additional_directories
        .iter()
        .map(|directory| absolute(directory))
        .collect::<Result<Vec<_>>>()?;
    let system_prompt = options.system_prompt.filter(|prompt| !prompt.trim().is_empty());
    let (connection, publish) = spawn(&shared, &command, &folder).await?;
    // Sent with the session when the agent takes it; before the first prompt's text otherwise.
    let sent = (system_prompt.is_some() && connection.report().sessions.system_prompt).then_some(SystemPromptSent::Acp);
    let setup = SessionSetup {
        additional_directories: directories.clone(),
        system_prompt: sent.and(system_prompt.clone()),
    };
    // Signed out, say: the agent is ended, the failure told.
    let session = match connection.open_session(&folder, &setup).await {
        Ok(session) => session,
        Err(error) => return stopped(connection, Err(error)).await,
    };
    // The agent gone meanwhile: ended, the failure told.
    if let Err(error) = remembered(&shared, &agent, &connection, &session).await {
        return stopped(connection, Err(error)).await;
    }
    let (stored_agent, stored_session) = (agent.clone(), session.clone());
    let now = Timestamp::now();
    let key = written(&shared, move |w| {
        w.create_session(&NewSession {
            agent: &stored_agent,
            agent_session: &stored_session,
            folder: &folder,
            additional_directories: &directories,
            about: options.about.as_ref(),
            agent_title: None,
            system_prompt: system_prompt.as_deref(),
            system_prompt_sent: sent,
            status: SessionStatus::Open,
            created_at: now,
            updated_at: now,
        })
    })
    .await;
    let key = match key {
        Ok(key) => key,
        Err(error) => {
            end(connection).await;
            return Err(error);
        }
    };
    publish.own(&session, key);
    register(&shared, key, connection, agent, session);
    Ok(key)
}

/// Session `key` runs with `connection`. When the agent ends by itself (it crashed, say), the
/// session is detached.
fn register(
    shared: &Arc<Shared>,
    key: SessionKey,
    connection: Arc<Connection>,
    agent: String,
    agent_session: SessionId,
) {
    let generation = shared.sessions.generation.fetch_add(1, Ordering::Relaxed);
    let ended = connection.ended();
    let replaced = shared.sessions.lock().insert(
        key,
        Running {
            connection,
            agent,
            agent_session,
            generation,
        },
    );
    if let Some(replaced) = replaced {
        // Two resumes at once: the first agent is not needed (dropping it ends it).
        tracing::debug!(%key, "the session was attached twice");
        drop(replaced);
    }
    let shared = Arc::downgrade(shared);
    tokio::spawn(async move {
        ended.await;
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let gone = {
            let mut running = shared.sessions.lock();
            let ours = running
                .get(&key)
                .is_some_and(|running| running.generation == generation);
            ours.then(|| running.remove(&key))
        };
        if gone.is_some() {
            shared.transcripts.flush().await;
            let now = Timestamp::now();
            if let Err(error) = written(&shared, move |w| {
                w.set_session_status(key, SessionStatus::Detached, now)
            })
            .await
            {
                tracing::warn!(%key, "cannot detach the session: {error}");
            }
        }
    });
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

/// A session's system prompt before the text of its first prompt, for an agent that takes no
/// system prompt: set apart, so that it reads as instructions rather than the user's words. A
/// prompt not starting with text starts with a block of its own, the instructions alone.
fn with_system_prompt(system_prompt: &str, prompt: &[PromptContent]) -> Vec<PromptContent> {
    let instructions = format!("Instructions for this session:\n\n{system_prompt}");
    match prompt {
        [PromptContent::Text(text), rest @ ..] => {
            std::iter::once(PromptContent::Text(format!("{instructions}\n\n---\n\n{text}")))
                .chain(rest.iter().cloned())
                .collect()
        }
        _ => std::iter::once(PromptContent::Text(instructions))
            .chain(prompt.iter().cloned())
            .collect(),
    }
}

/// What session `key`'s agent takes in a prompt beyond text and resource links: the app tells the
/// user before sending what it does not take ([`PromptSupport::check`]).
pub(crate) async fn prompt_support(shared: &Shared, key: SessionKey) -> Result<PromptSupport> {
    Ok(running(shared, key).await?.connection.report().prompt)
}

/// Sends `prompt` to session `key`'s agent; resolves when the turn ends. Checked first, whole,
/// against what the agent takes ([`PromptSupport::accepts`]): a prompt refused claims no system
/// prompt, is not stored and is not sent ([`Error::Prompt`]). The prompt is shared by the
/// transcript and the agent: no payload is copied.
pub(crate) async fn prompt(shared: &Shared, key: SessionKey, prompt: Vec<PromptContent>) -> Result<StopReason> {
    let running = running(shared, key).await?;
    let support = running.connection.report().prompt;
    support.accepts(&prompt)?;
    // The system prompt, when it goes before this prompt's text (still to send: one query):
    // checked with it before it is claimed, once per session (whoever claims it sends it).
    let pending = shared
        .store(move |store| store.read(|r| r.pending_system_prompt(key)))
        .await?;
    let with = pending.map(|system_prompt| with_system_prompt(&system_prompt, &prompt));
    if let Some(with) = &with {
        support.accepts(with)?;
    }
    let claimed = with.is_some() && written(shared, move |w| w.claim_system_prompt(key)).await?;
    let sent = with.filter(|_| claimed);
    let prompt: Arc<[PromptContent]> = prompt.into();
    // Before the turn's updates: in order in the transcript.
    shared.transcripts.user_message(key, Arc::clone(&prompt));
    let stop = running
        .connection
        .prompt(&running.agent_session, sent.as_deref().unwrap_or(&prompt))
        .await;
    shared.transcripts.flush().await;
    Ok(stop?)
}

/// Sets config option `id` of `session`, then remembers it for its agent's next sessions.
pub(crate) async fn set_config_option(
    shared: &Shared,
    session: SessionKey,
    id: String,
    value: ConfigValue,
) -> Result<Vec<ConfigOption>> {
    let Running {
        connection,
        agent,
        agent_session,
        ..
    } = running(shared, session).await?;
    let options = connection.set_config_option(&agent_session, &id, value.clone()).await?;
    shared
        .store(move |store| store.write(|w| w.set_agent_choice(&agent, &id, &value, Timestamp::now())))
        .await?;
    shared.transcripts.flush().await;
    Ok(options)
}

pub(crate) async fn cancel(shared: &Shared, session: SessionKey) -> Result<()> {
    let running = running(shared, session).await?;
    Ok(running.connection.cancel(&running.agent_session)?)
}

/// Reattaches stored session `key` to a new process of its agent (`session/resume`), with the
/// same directories and system prompt when the agent takes them. An agent that does not resume
/// sessions, or no longer knows this one, leaves it as history: detached, and
/// [`Error::NotResumable`]. Already running: nothing to do.
pub(crate) async fn resume(shared: Arc<Shared>, key: SessionKey) -> Result<()> {
    if shared.sessions.running(key).is_some() {
        return Ok(());
    }
    let summary = summary(&shared, key).await?;
    let system_prompt = shared.store(move |store| store.read(|r| r.system_prompt(key))).await?;
    let command = command(&shared, &summary.agent)?;
    let (connection, publish) = spawn(&shared, &command, &summary.folder).await?;
    publish.own(&summary.agent_session, key);
    let supports = connection.report().sessions;
    if !supports.resume {
        end(connection).await;
        return not_resumable(
            &shared,
            key,
            AgentFailure::Unsupported {
                what: "resuming sessions".into(),
            },
        )
        .await;
    }
    if !summary.additional_directories.is_empty() && !supports.additional_directories {
        tracing::warn!(%key, "the agent no longer takes additional directories: resumed without them");
    }
    let setup = SessionSetup {
        additional_directories: if supports.additional_directories {
            summary.additional_directories.clone()
        } else {
            Vec::new()
        },
        // The same as when it was opened: never one it did not get then.
        system_prompt: system_prompt
            .filter(|_| summary.system_prompt_sent == Some(SystemPromptSent::Acp) && supports.system_prompt),
    };
    match connection
        .resume_session(&summary.agent_session, &summary.folder, &setup)
        .await
    {
        Ok(()) => {}
        Err(gargouille_agent::Error::Failure(failure @ AgentFailure::UnknownSession { .. })) => {
            end(connection).await;
            return not_resumable(&shared, key, failure).await;
        }
        Err(error) => {
            end(connection).await;
            return Err(error.into());
        }
    }
    let now = Timestamp::now();
    let status = written(&shared, move |w| w.set_session_status(key, SessionStatus::Open, now)).await;
    if let Err(error) = status {
        end(connection).await;
        return Err(error);
    }
    register(&shared, key, connection, summary.agent, summary.agent_session);
    Ok(())
}

/// Session `key` cannot be reattached: detached, and told why.
async fn not_resumable(shared: &Shared, key: SessionKey, why: AgentFailure) -> Result<()> {
    shared.transcripts.flush().await;
    let now = Timestamp::now();
    written(shared, move |w| w.set_session_status(key, SessionStatus::Detached, now)).await?;
    Err(Error::NotResumable { session: key, why })
}

/// Closes session `key`: `session/close` when its agent can (`-32002` counts as closed), then the
/// agent stopped. The session stays stored, closed.
pub(crate) async fn close(shared: &Shared, key: SessionKey) -> Result<()> {
    let running = shared.sessions.take(key);
    if running.is_none() {
        summary(shared, key).await?;
    }
    if let Some(running) = running {
        if running.connection.report().sessions.close
            && let Err(error) = running.connection.close_session(&running.agent_session).await
        {
            tracing::warn!(%key, "the agent did not close the session: {error}");
        }
        end(running.connection).await;
    }
    shared.transcripts.flush().await;
    let now = Timestamp::now();
    if !written(shared, move |w| w.set_session_status(key, SessionStatus::Closed, now)).await? {
        return Err(Error::UnknownSession(key));
    }
    Ok(())
}

/// Deletes session `key` and its transcript; its agent stops first when it runs. The agent is
/// asked to delete it too (`session/delete`) when it can: started for that when it does not run.
/// What became of it there is told; the local delete happens in any case.
pub(crate) async fn delete(shared: Arc<Shared>, key: SessionKey) -> Result<AgentDeletion> {
    let summary = summary(&shared, key).await?;
    let at_agent = match shared.sessions.take(key) {
        Some(running) => {
            if running.connection.report().sessions.close
                && let Err(error) = running.connection.close_session(&running.agent_session).await
            {
                tracing::debug!(%key, "the agent did not close the session: {error}");
            }
            let deleted = deleted_at(&running.connection, &running.agent_session).await;
            end(running.connection).await;
            deleted
        }
        None => match started(&shared, &summary.agent).await {
            Ok(connection) => {
                let deleted = deleted_at(&connection, &summary.agent_session).await;
                end(connection).await;
                deleted
            }
            Err(error) => AgentDeletion::Failed(failure(error)),
        },
    };
    shared.transcripts.flush().await;
    written(&shared, move |w| w.delete_session(key)).await?;
    Ok(at_agent)
}

/// `session` deleted at the agent of `connection`, when it can.
async fn deleted_at(connection: &Connection, session: &SessionId) -> AgentDeletion {
    if !connection.report().sessions.delete {
        return AgentDeletion::Unsupported;
    }
    match connection.delete_session(session).await {
        Ok(()) => AgentDeletion::Deleted,
        Err(error) => AgentDeletion::Failed(failure(error.into())),
    }
}

/// `error`, as the user is told an agent's failure.
fn failure(error: Error) -> AgentFailure {
    match error {
        Error::Agent(failure) => failure,
        error => AgentFailure::Other {
            code: None,
            message: error.to_string(),
        },
    }
}

/// Agent `agent`'s sessions (`session/list`), in `folder` only when given, each with its stored
/// session when Gargouille has it.
pub(crate) async fn list_sessions(
    shared: &Shared,
    agent: String,
    folder: Option<PathBuf>,
) -> Result<Vec<AgentSession>> {
    let folder = folder.as_deref().map(absolute).transpose()?;
    let connection = started(shared, &agent).await?;
    let listed = connection.list_sessions(folder.as_deref()).await;
    let mut sessions = stopped(connection, listed).await?;
    let ids: Vec<SessionId> = sessions.iter().map(|session| session.id.clone()).collect();
    let stored = shared
        .store(move |store| {
            store.read(|r| {
                ids.iter()
                    .map(|id| r.session_by_agent(&agent, id))
                    .collect::<gargouille_store::Result<Vec<_>>>()
            })
        })
        .await?;
    for (session, stored) in sessions.iter_mut().zip(stored) {
        session.stored = stored;
    }
    Ok(sessions)
}

/// Stores `session`, listed by agent `agent`, as a detached session with an empty transcript: it
/// can be resumed. Already stored: its key.
pub(crate) async fn import(shared: &Shared, agent: String, session: AgentSession) -> Result<SessionKey> {
    shared
        .agents
        .agent(&agent)
        .ok_or_else(|| Error::UnknownAgent(agent.clone()))?;
    let folder = absolute(&session.folder)?;
    let now = Timestamp::now();
    written(shared, move |w| {
        if let Some(key) = w.session_by_agent(&agent, &session.id)? {
            return Ok(key);
        }
        w.create_session(&NewSession {
            agent: &agent,
            agent_session: &session.id,
            folder: &folder,
            additional_directories: &session.additional_directories,
            about: None,
            agent_title: session.title.as_deref(),
            system_prompt: None,
            system_prompt_sent: None,
            status: SessionStatus::Detached,
            created_at: now,
            updated_at: session.updated_at.unwrap_or(now),
        })
    })
    .await
}

pub(crate) fn answer_permission(shared: &Shared, id: RequestId, answer: PermissionAnswer) -> Result<()> {
    let (connection, session) = shared.sessions.asking(id)?;
    connection.answer_permission(id, answer.clone())?;
    if let Some(session) = session {
        shared.transcripts.permission_answer(session, id, answer);
    }
    Ok(())
}

pub(crate) fn answer_question(shared: &Shared, id: RequestId, answer: QuestionAnswer) -> Result<()> {
    let (connection, session) = shared.sessions.asking(id)?;
    connection.answer_question(id, answer.clone())?;
    if let Some(session) = session {
        shared.transcripts.question_answer(session, id, answer);
    }
    Ok(())
}

/// How many agent events the channel keeps for a listener that is behind: past them it lags
/// ([`RecvError::Lagged`](tokio::sync::broadcast::error::RecvError::Lagged)), and reads the
/// transcript again from the store. While anyone listens, the channel keeps the last ones however
/// far listeners are: an event's update is shared ([`SessionEvent::update`]), not copied, but a
/// large tool call stays in memory until this many events came after it. Bounded so, a busy agent
/// pins a few hundred updates at most.
const EVENTS: usize = 256;

/// The channel agent events are published on.
pub(crate) fn channel() -> broadcast::Sender<SessionEvent> {
    broadcast::channel(EVENTS).0
}

#[cfg(test)]
mod tests {
    use gargouille_model::agent::{ToolCall, ToolContent};
    use gargouille_store::Store;

    use super::*;
    use crate::tests::TempDir;

    fn texts(prompt: &[PromptContent]) -> Vec<Option<&str>> {
        prompt
            .iter()
            .map(|block| match block {
                PromptContent::Text(text) => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// The system prompt goes before the first text, set apart; before a prompt not starting
    /// with text, it is a block of its own, the instructions alone.
    #[test]
    fn the_system_prompt_is_set_apart_from_the_users_words() {
        let image = PromptContent::Image {
            data: b"png".as_slice().into(),
            mime_type: "image/png".into(),
            uri: None,
        };
        let text = PromptContent::Text("what is it?".into());

        assert_eq!(
            texts(&with_system_prompt("Be brief.", &[text.clone(), image.clone()])),
            [
                Some("Instructions for this session:\n\nBe brief.\n\n---\n\nwhat is it?"),
                None
            ]
        );
        assert_eq!(
            texts(&with_system_prompt("Be brief.", &[image, text])),
            [
                Some("Instructions for this session:\n\nBe brief."),
                None,
                Some("what is it?")
            ]
        );
    }

    /// What an agent tells is shared by the event every listener receives and the transcript's
    /// writer: one update, never copied.
    #[test]
    fn a_published_update_is_shared_with_the_transcript_not_copied() {
        let dir = TempDir::new();
        let store = Arc::new(Store::open(&dir.0.join("gargouille.db")).unwrap());
        let (transcripts, _writer) = Queue::new(store, broadcast::channel(16).0);
        let events = channel();
        let (mut first, mut second) = (events.subscribe(), events.subscribe());
        let publish = Publish {
            events,
            routes: Arc::default(),
            transcripts: transcripts.clone(),
            this: Agent::default(),
            own: Mutex::default(),
        };

        publish.publish(
            Some(SessionKey(1)),
            Update::ToolCall(ToolCall {
                id: "call-1".into(),
                content: Some(vec![ToolContent::Text("x".repeat(1_000_000))]),
                ..ToolCall::default()
            }),
        );

        let (first, second) = (first.try_recv().unwrap(), second.try_recv().unwrap());
        let queued = transcripts.queued_updates();
        assert!(Arc::ptr_eq(&first.update, &second.update));
        assert!(Arc::ptr_eq(&first.update, &queued[0]));
    }
}
