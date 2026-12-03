//! Gargouille's backend facade, used by the desktop app.
//!
//! The engine owns a tokio runtime, the store and a connector per configured connection. It
//! syncs every feed in the background, answers queries, performs writes, decides what needs the
//! user and tells the frontends what changed. It never depends on gpui.
//!
//! It also runs sessions with coding agents ([`Engine::start_session`]), in memory for now: the
//! agents are configured in `agents.toml` ([`AgentsConfig`]), over Gargouille's own; their failures
//! are explained ([`AgentFailure`]). What an agent asks the user waits for their answer
//! ([`Engine::answer_permission`], [`Engine::answer_question`]): the engine never answers for
//! them. The config options the user sets ([`Engine::set_config_option`]) are remembered per
//! agent, in the store, and set on its next sessions.
//!
//! Every call returns a [`Handle`]: the work runs on the engine's runtime, and the handle can be
//! awaited on any executor (gpui's, a test's), so a UI thread never waits on the network or the
//! database.

mod agents;
mod attention;
mod config;
mod handle;
mod inbox;
mod sources_file;
mod sync;
mod tokens;
mod writes;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use gargouille_model::agent::{
    AgentReport, AnswerError, ConfigError, ConfigOption, ConfigValue, ConfiguredAgent, Event as AgentEvent,
    PermissionAnswer, QuestionAnswer, RequestId, SessionId, StopReason,
};
use gargouille_model::{Action, Care, ItemKey, Timestamp};
use gargouille_source::{Account, Connector, Fetched, Quota, Receipt, SourceKind};
use gargouille_store::Store;
use tokio::sync::{broadcast, watch};

pub use agents::{AGENTS_VERSION, AgentConfig, AgentsConfig, AgentsFile, NewAgent};
pub use attention::{Facts, care};
pub use config::{SOURCES_VERSION, SourcesConfig};
pub use gargouille_model::agent::AgentFailure;
pub use gargouille_store::{Change, Commit, Entity as Changed, Origin};
pub use handle::Handle;
pub use inbox::{InboxQuery, InboxRow, ItemView};
pub use sources_file::{NewConnection, NewFeed, SourcesFile};
pub use tokens::{TokenStore, account};
/// Why receiving a notification or a change failed: missed some (`Lagged`), or the engine stopped.
pub use tokio::sync::broadcast::error::{RecvError, TryRecvError};

/// What the engine needs to start.
pub struct EngineOptions {
    /// The database file.
    pub database: PathBuf,
    /// The connections and feeds (`sources.toml`).
    pub sources: SourcesConfig,
    /// The coding agents (`agents.toml`, over Gargouille's own).
    pub agents: AgentsConfig,
    /// The source kinds this build knows (GitHub, GitLab, Jira…).
    pub kinds: Vec<Arc<dyn SourceKind>>,
    /// Where tokens come from (the system keychain; a fake in tests).
    pub tokens: Arc<dyn TokenStore>,
    /// How often feeds are polled, at least (sources may ask for longer). Feeds are read once
    /// [`Engine::sync_in_background`] is called, after subscribing: a notification sent before
    /// anyone listens is lost.
    pub poll_interval: Duration,
}

impl std::fmt::Debug for EngineOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineOptions")
            .field("database", &self.database)
            .field("sources", &self.sources)
            .field("agents", &self.agents)
            .field("kinds", &self.kinds.iter().map(|kind| kind.id()).collect::<Vec<_>>())
            .field("poll_interval", &self.poll_interval)
            .finish_non_exhaustive()
    }
}

/// What can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The engine stopped before answering.
    #[error("the engine stopped")]
    Stopped,
    /// The configuration is invalid.
    #[error("configuration: {0}")]
    Config(String),
    /// The database failed.
    #[error(transparent)]
    Store(#[from] gargouille_store::Error),
    /// A source failed.
    #[error(transparent)]
    Source(#[from] gargouille_source::Error),
    /// A connection is unknown, or not connected (yet).
    #[error("connection {0:?} is not connected")]
    NotConnected(String),
    /// No such item in the store.
    #[error("unknown item {0}")]
    UnknownItem(ItemKey),
    /// The secret store failed.
    #[error("secrets: {0}")]
    Secrets(String),
    /// A coding agent failed, as the user is told.
    #[error(transparent)]
    Agent(AgentFailure),
    /// No agent with this id in `agents.toml`.
    #[error("unknown agent {0:?}")]
    UnknownAgent(String),
    /// No such agent session (never started, or stopped).
    #[error("unknown agent session {0}")]
    UnknownSession(SessionId),
    /// The session's agent was stopped while it was asked something.
    #[error("the agent stopped")]
    AgentStopped,
    /// No such permission request or question waits: never asked, or closed.
    #[error("no {0} waits for an answer")]
    UnknownRequest(RequestId),
    /// The answer does not fit what was asked, by field: nothing was sent.
    #[error("the answer is refused: {}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    InvalidAnswer(Vec<AnswerError>),
    /// The session does not offer this config option, or this value for it: nothing was sent.
    #[error(transparent)]
    InvalidConfigValue(ConfigError),
}

impl From<gargouille_agent::Error> for Error {
    fn from(error: gargouille_agent::Error) -> Self {
        match error {
            gargouille_agent::Error::Failure(failure) => Self::Agent(failure),
            gargouille_agent::Error::Stopped => Self::AgentStopped,
            gargouille_agent::Error::Kill(error) => Self::Agent(AgentFailure::Other {
                code: None,
                message: format!("cannot stop the agent: {error}"),
            }),
            gargouille_agent::Error::UnknownRequest(id) => Self::UnknownRequest(id),
            gargouille_agent::Error::Answer(problems) => Self::InvalidAnswer(problems),
            gargouille_agent::Error::Config(error) => Self::InvalidConfigValue(error),
        }
    }
}

/// An engine result.
pub type Result<T> = std::result::Result<T, Error>;

/// Something that needs the user now: a new "needs me" item. Told once per item version.
#[derive(Debug, Clone, PartialEq)]
pub struct Notification {
    /// The item.
    pub key: ItemKey,
    /// Its title (untrusted).
    pub title: String,
    /// Its page.
    pub url: String,
}

/// Where syncing stands: what the status bar and diagnostics show.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// Every connection was tried (connected or failed).
    pub ready: bool,
    /// Per connection.
    pub connections: BTreeMap<String, ConnectionStatus>,
    /// Per feed.
    pub feeds: BTreeMap<String, FeedStatus>,
}

/// A connection's state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConnectionStatus {
    /// Connected (tokens read, connector built).
    pub connected: bool,
    /// The last quota a response reported.
    pub quota: Option<Quota>,
    /// Since when it cannot be reached.
    pub offline_since: Option<Timestamp>,
    /// What went wrong last.
    pub error: Option<String>,
}

/// A feed's state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FeedStatus {
    /// Being read right now.
    pub syncing: bool,
    /// How many times it was read since the engine started, successfully or not.
    pub polls: u64,
    /// When it was last read.
    pub last_poll_at: Option<Timestamp>,
    /// When it will be read next.
    pub next_poll_at: Option<Timestamp>,
    /// What went wrong last.
    pub error: Option<String>,
}

/// The engine. Dropping it stops its runtime and every sync.
pub struct Engine {
    shared: Arc<Shared>,
    /// Taken on drop, to shut down without waiting.
    runtime: Option<tokio::runtime::Runtime>,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine")
            .field("status", &*self.shared.status.borrow())
            .finish_non_exhaustive()
    }
}

pub(crate) struct Shared {
    store: Arc<Store>,
    sources: SourcesConfig,
    agents: AgentsConfig,
    connectors: RwLock<HashMap<String, Arc<dyn Connector>>>,
    changes: broadcast::Sender<Commit>,
    notifications: broadcast::Sender<Notification>,
    agent_events: broadcast::Sender<AgentEvent>,
    sessions: agents::Sessions,
    status: watch::Sender<Status>,
    /// Bumped by `sync_now`; each feed loop watches it, so a request made while a feed is being
    /// read is not lost.
    wake: watch::Sender<u64>,
    poll_interval: Duration,
    /// What looks wrong in `sources.toml` without stopping it from loading.
    config_warnings: Vec<String>,
    /// The feeds are read in the background.
    background: std::sync::atomic::AtomicBool,
    /// Items updated before this were known before the engine started: no notification for them.
    /// A few minutes before the start: forges stamp to the second, and their clock and ours differ.
    started_at: Timestamp,
}

impl Shared {
    fn connector(&self, connection: &str) -> Result<Arc<dyn Connector>> {
        self.connectors
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(connection)
            .cloned()
            .ok_or_else(|| Error::NotConnected(connection.to_owned()))
    }

    /// Runs a database call on the blocking pool.
    async fn store<T: Send + 'static>(
        &self,
        call: impl FnOnce(&Store) -> gargouille_store::Result<T> + Send + 'static,
    ) -> Result<T> {
        let store = Arc::clone(&self.store);
        tokio::task::spawn_blocking(move || call(&store))
            .await
            .map_err(|_| Error::Stopped)?
            .map_err(Error::from)
    }

    /// Tells the frontends what a commit changed (nobody listening is fine).
    fn publish(&self, commit: Commit) {
        if !commit.changes.is_empty() {
            let _ = self.changes.send(commit);
        }
    }
}

impl Engine {
    /// Opens the database and starts the engine. Tokens, connections and syncs start in the
    /// background: this returns at once.
    ///
    /// # Errors
    ///
    /// When the runtime cannot start or the database cannot be opened.
    pub fn start(options: EngineOptions) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("gargouille-engine")
            .enable_all()
            .build()
            .map_err(|error| Error::Config(format!("cannot start the runtime: {error}")))?;
        let store = Arc::new(Store::open(&options.database)?);
        let mut config_warnings = options.sources.warnings.clone();
        config_warnings.extend(options.sources.unknown_options(&options.kinds));
        config_warnings.extend(options.agents.warnings.iter().cloned());
        for warning in &config_warnings {
            tracing::warn!("{warning}");
        }
        let shared = Arc::new(Shared {
            store,
            sources: options.sources,
            agents: options.agents,
            connectors: RwLock::new(HashMap::new()),
            changes: broadcast::channel(256).0,
            notifications: broadcast::channel(64).0,
            agent_events: agents::channel(),
            sessions: agents::Sessions::default(),
            status: watch::channel(Status::default()).0,
            wake: watch::channel(0).0,
            poll_interval: options.poll_interval,
            background: std::sync::atomic::AtomicBool::new(false),
            started_at: Timestamp(Timestamp::now().0 - NOTIFY_GRACE_MS),
            config_warnings,
        });
        runtime.spawn(sync::start(Arc::clone(&shared), options.kinds, options.tokens));
        Ok(Self {
            shared,
            runtime: Some(runtime),
        })
    }

    fn spawn<T: Send + 'static>(
        &self,
        work: impl FnOnce(Arc<Shared>) -> futures::future::BoxFuture<'static, Result<T>>,
    ) -> Handle<T> {
        let runtime = self.runtime.as_ref().expect("the runtime lives until drop");
        Handle::spawn(runtime.handle(), work(Arc::clone(&self.shared)))
    }

    /// The inbox: every feed's entries merged per item, with the care the rules give them.
    pub fn inbox(&self, query: InboxQuery) -> Handle<Vec<InboxRow>> {
        self.spawn(move |shared| Box::pin(async move { inbox::query(&shared, query).await }))
    }

    /// One item as the item panel shows it: its row, its cached details, its actions.
    pub fn item(&self, key: ItemKey) -> Handle<Option<ItemView>> {
        self.spawn(move |shared| Box::pin(async move { inbox::item(&shared, key).await }))
    }

    /// Reads `key`'s details from its source and stores them; a change is published when they
    /// differ from the cached ones.
    pub fn refresh_details(&self, key: ItemKey) -> Handle<()> {
        self.spawn(move |shared| {
            Box::pin(async move {
                ready(&shared).await?;
                let lookup = key.clone();
                let (item, cached) = shared
                    .store(move |store| Ok((store.read(|r| r.item(&lookup))?, store.read(|r| r.details(&lookup))?)))
                    .await?;
                let item = item.ok_or_else(|| Error::UnknownItem(key.clone()))?;
                let connector = shared.connector(&item.connection)?;
                let validator = cached
                    .and_then(|cached| cached.validator)
                    .map(gargouille_source::Validator);
                let fetched = connector.details(&key, validator.as_ref()).await?;
                let now = Timestamp::now();
                let ((), commit) = shared
                    .store(move |store| {
                        store.write(|w| match fetched {
                            Fetched::Fresh { value, validator } => {
                                w.put_details(&key, &value, validator.as_ref().map(|v| v.0.as_str()), now)
                            }
                            Fetched::Unchanged => Ok(()),
                        })
                    })
                    .await?;
                shared.publish(commit);
                Ok(())
            })
        })
    }

    /// Resolves once every connection was tried: connected, or its error is in [`Engine::status`].
    pub fn ready(&self) -> Handle<()> {
        self.spawn(|shared| Box::pin(async move { ready(&shared).await }))
    }

    /// Who `connection`'s token belongs to, asked to the source (the "test" of a connection).
    pub fn account(&self, connection: String) -> Handle<Account> {
        self.spawn(move |shared| {
            Box::pin(async move {
                ready(&shared).await?;
                Ok(shared.connector(&connection)?.account().await?)
            })
        })
    }

    /// What looks wrong in `sources.toml` and `agents.toml` without stopping them from loading:
    /// keys this build or a source kind does not know.
    #[must_use]
    pub fn config_warnings(&self) -> &[String] {
        &self.shared.config_warnings
    }

    /// Starts reading every feed in the background, once connected; does nothing when it already
    /// does. Call it after subscribing to [`Engine::notifications`] and [`Engine::changes`].
    ///
    /// # Panics
    ///
    /// Never: the runtime lives as long as the engine.
    pub fn sync_in_background(&self) {
        let runtime = self.runtime.as_ref().expect("the runtime lives until drop");
        let shared = Arc::clone(&self.shared);
        runtime.spawn(async move {
            if ready(&shared).await.is_ok() {
                sync::in_background(&shared);
            }
        });
    }

    /// Reads every feed once, now; resolves when all are stored.
    pub fn sync_once(&self) -> Handle<()> {
        self.spawn(|shared| {
            Box::pin(async move {
                ready(&shared).await?;
                sync::once(&shared).await;
                Ok(())
            })
        })
    }

    /// Marks `key` done here at once (the change is published), then at its source when the
    /// source can, logged. Resolves after both; a failure at the source is its error, and the
    /// item stays done here.
    pub fn mark_done(&self, key: ItemKey, origin: Origin) -> Handle<()> {
        self.spawn(move |shared| Box::pin(async move { writes::mark_done(shared, key, origin).await }))
    }

    /// Takes `key` out of done.
    pub fn reopen(&self, key: ItemKey) -> Handle<()> {
        self.spawn(move |shared| {
            Box::pin(async move {
                let ((), commit) = shared.store(move |store| store.write(|w| w.reopen(&key))).await?;
                shared.publish(commit);
                Ok(())
            })
        })
    }

    /// Records the user's own verdict on `key` (`None`: back to the rules).
    pub fn set_care(&self, key: ItemKey, care: Option<Care>) -> Handle<()> {
        self.spawn(move |shared| {
            Box::pin(async move {
                let ((), commit) = shared
                    .store(move |store| store.write(|w| w.set_care(&key, care, Timestamp::now())))
                    .await?;
                shared.publish(commit);
                Ok(())
            })
        })
    }

    /// Performs `action` on `key` at its source, with the write token, logged.
    pub fn perform(&self, key: ItemKey, action: Action, origin: Origin) -> Handle<Receipt> {
        self.spawn(move |shared| writes::perform(shared, key, action, origin, None))
    }

    /// Reads every feed now instead of waiting.
    pub fn sync_now(&self) {
        self.shared
            .wake
            .send_modify(|generation| *generation = generation.wrapping_add(1));
    }

    /// What every write transaction changed: the desktop's bridge listens to this.
    #[must_use]
    pub fn changes(&self) -> broadcast::Receiver<Commit> {
        self.shared.changes.subscribe()
    }

    /// New "needs me" items, each told once per version.
    #[must_use]
    pub fn notifications(&self) -> broadcast::Receiver<Notification> {
        self.shared.notifications.subscribe()
    }

    /// Where syncing stands.
    #[must_use]
    pub fn status(&self) -> watch::Receiver<Status> {
        self.shared.status.subscribe()
    }

    /// Every configured agent: Gargouille's own and the user's, whether each is installed (its
    /// program found), which is the default.
    pub fn agents(&self) -> Handle<Vec<ConfiguredAgent>> {
        self.spawn(|shared| Box::pin(async move { Ok(agents::list(&shared)) }))
    }

    /// Starts agent `id` and tells what it says about itself (who it is, what it can do, how to
    /// sign in), then stops it.
    pub fn check_agent(&self, id: String) -> Handle<AgentReport> {
        self.spawn(move |shared| Box::pin(async move { agents::check(&shared, &id).await }))
    }

    /// Signs in to agent `id` with `method`, one the agent runs itself
    /// ([`SignInKind::Agent`](gargouille_model::agent::SignInKind::Agent)); its next sessions are
    /// signed in. A method run in a terminal is never sent to the agent: it fails with
    /// [`AgentFailure::Unsupported`], and the user runs it.
    pub fn sign_in(&self, id: String, method: String) -> Handle<()> {
        self.spawn(move |shared| Box::pin(async move { agents::sign_in(&shared, &id, &method).await }))
    }

    /// Signs out of agent `id`, when it advertised it can; [`AgentFailure::Unsupported`]
    /// otherwise.
    pub fn sign_out(&self, id: String) -> Handle<()> {
        self.spawn(move |shared| Box::pin(async move { agents::sign_out(&shared, &id).await }))
    }

    /// Starts agent `id` in `folder` and opens a session with it there. What the agent streams
    /// arrives on [`Engine::agent_events`]; so do its permission requests and questions, which wait
    /// for [`Engine::answer_permission`] and [`Engine::answer_question`].
    /// A failure is explained: [`Error::Agent`] with [`AgentFailure::NotInstalled`],
    /// [`AgentFailure::SignInRequired`]…
    pub fn start_session(&self, id: String, folder: PathBuf) -> Handle<SessionId> {
        self.spawn(move |shared| Box::pin(agents::start(shared, id, folder)))
    }

    /// Sends `text` to `session`; resolves when the turn ends, after its updates were published:
    /// `SessionState::Running` first, `SessionState::Idle` last.
    pub fn prompt(&self, session: SessionId, text: String) -> Handle<StopReason> {
        self.spawn(move |shared| Box::pin(async move { agents::prompt(&shared, session, text).await }))
    }

    /// Sets config option `id` of `session` (its model, effort…) to `value`, one it offers
    /// ([`Error::InvalidConfigValue`] otherwise, and nothing is sent); resolves with every option
    /// as the agent answered, also published
    /// ([`Update::ConfigOptions`](gargouille_model::agent::Update::ConfigOptions)). The choice is
    /// remembered for the agent: its next sessions start with it while it offers it.
    pub fn set_config_option(&self, session: SessionId, id: String, value: ConfigValue) -> Handle<Vec<ConfigOption>> {
        self.spawn(move |shared| Box::pin(async move { agents::set_config_option(&shared, session, id, value).await }))
    }

    /// Asks `session`'s agent to end the current turn: its prompt resolves with
    /// [`StopReason::Cancelled`]. Its tool calls not yet ended are published cancelled at once;
    /// what the session's agent asked and still waits is answered "cancelled" and closed.
    pub fn cancel_turn(&self, session: SessionId) -> Handle<()> {
        self.spawn(move |shared| Box::pin(async move { agents::cancel(&shared, &session) }))
    }

    /// Answers permission request `request` (from an
    /// [`Update::PermissionRequested`](gargouille_model::agent::Update::PermissionRequested)) with
    /// the user's `answer`. A selected option must be one offered: otherwise
    /// [`Error::InvalidAnswer`], and nothing is sent. [`Error::UnknownRequest`] when it no longer
    /// waits.
    pub fn answer_permission(&self, request: RequestId, answer: PermissionAnswer) -> Handle<()> {
        self.spawn(move |shared| Box::pin(async move { agents::answer_permission(&shared, request, answer) }))
    }

    /// Answers question `request` (from an
    /// [`Update::QuestionAsked`](gargouille_model::agent::Update::QuestionAsked)) with the user's
    /// `answer`. An accepted one is checked against the form
    /// ([`Question::check`](gargouille_model::agent::Question::check)): otherwise
    /// [`Error::InvalidAnswer`] with every problem by field, and nothing is sent.
    /// [`Error::UnknownRequest`] when it no longer waits.
    pub fn answer_question(&self, request: RequestId, answer: QuestionAnswer) -> Handle<()> {
        self.spawn(move |shared| Box::pin(async move { agents::answer_question(&shared, request, answer) }))
    }

    /// Ends `session`: what its agent still asks is answered "cancelled", then it is closed when
    /// its agent can, and the agent and every process it started are ended.
    pub fn stop_session(&self, session: SessionId) -> Handle<()> {
        self.spawn(move |shared| Box::pin(async move { agents::stop(&shared, session).await }))
    }

    /// What the agents stream, per session, with each session's state, and what they ask the user
    /// (a question asked outside any session has none).
    #[must_use]
    pub fn agent_events(&self) -> broadcast::Receiver<AgentEvent> {
        self.shared.agent_events.subscribe()
    }
}

impl Drop for Engine {
    /// Stops the runtime without waiting for its work: a UI thread dropping the engine never
    /// blocks on a database call or a keychain prompt, and a drop inside an async context does not
    /// panic. Work in flight is abandoned; every write is a transaction, so nothing half-written
    /// stays.
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// How far before the engine's start an item's update still counts as new.
const NOTIFY_GRACE_MS: i64 = 5 * 60 * 1000;

/// Waits until every connection was tried.
async fn ready(shared: &Shared) -> Result<()> {
    shared
        .status
        .subscribe()
        .wait_for(|status| status.ready)
        .await
        .map(|_| ())
        .map_err(|_| Error::Stopped)
}

#[cfg(test)]
mod tests;
