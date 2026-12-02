//! Gargouille's backend facade, used by the CLI and the desktop app.
//!
//! The engine owns a tokio runtime, the store and a connector per configured connection. It
//! syncs every feed in the background, answers queries, performs writes, decides what needs the
//! user and tells the frontends what changed. It never depends on gpui.
//!
//! Every call returns a [`Handle`]: the work runs on the engine's runtime, and the handle can be
//! awaited on any executor (gpui's, the CLI's), so a UI thread never waits on the network or the
//! database.

mod attention;
mod config;
mod handle;
mod inbox;
mod sync;
mod tokens;
mod writes;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use gargouille_model::{Action, Care, ItemKey, Revision, Timestamp};
use gargouille_source::{Account, Connector, Fetched, Quota, Receipt, SourceKind};
use gargouille_store::Store;
use tokio::sync::{broadcast, watch};

pub use attention::{Facts, care};
pub use config::{SOURCES_VERSION, SourcesConfig};
pub use gargouille_store::{Change, Commit, Entity as Changed, Origin};
pub use handle::Handle;
pub use inbox::{InboxQuery, InboxRow, ItemView};
pub use tokens::{TokenStore, account};
/// Why receiving a notification or a change failed: missed some (`Lagged`), or the engine stopped.
pub use tokio::sync::broadcast::error::{RecvError, TryRecvError};

/// What the engine needs to start.
pub struct EngineOptions {
    /// The database file.
    pub database: PathBuf,
    /// The connections and feeds (`sources.toml`).
    pub sources: SourcesConfig,
    /// The source kinds this build knows (GitHub, GitLab, Jira…).
    pub kinds: Vec<Arc<dyn SourceKind>>,
    /// Where tokens come from (the system keychain; a fake in tests).
    pub tokens: Arc<dyn TokenStore>,
    /// How often feeds are polled, at least (sources may ask for longer).
    pub poll_interval: Duration,
    /// Read the feeds in the background from the start. Off for one-shot commands, which read
    /// them with [`Engine::sync_once`], and for frontends that must listen first (a notification
    /// sent before anyone listens is lost): they call [`Engine::sync_in_background`] once they
    /// subscribed.
    pub background_sync: bool,
}

impl std::fmt::Debug for EngineOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineOptions")
            .field("database", &self.database)
            .field("sources", &self.sources)
            .field("kinds", &self.kinds.iter().map(|kind| kind.id()).collect::<Vec<_>>())
            .field("poll_interval", &self.poll_interval)
            .field("background_sync", &self.background_sync)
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
}

/// An engine result.
pub type Result<T> = std::result::Result<T, Error>;

/// What happened after a revision.
#[derive(Debug, Clone, PartialEq)]
pub enum History {
    /// The commits after it, in order.
    Replay(Vec<Commit>),
    /// Some were pruned: read everything again, then follow from `now`.
    Forgotten {
        /// The revision to follow from.
        now: Revision,
    },
}

/// Something that needs the user now: a new "needs me" item. Told once per item version.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Notification {
    /// The item.
    pub key: ItemKey,
    /// Its title (untrusted).
    pub title: String,
    /// Its page.
    pub url: String,
}

/// Where syncing stands: what the status bar and diagnostics show.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Status {
    /// Every connection was tried (connected or failed).
    pub ready: bool,
    /// Per connection.
    pub connections: BTreeMap<String, ConnectionStatus>,
    /// Per feed.
    pub feeds: BTreeMap<String, FeedStatus>,
}

/// A connection's state.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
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
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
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
    connectors: RwLock<HashMap<String, Arc<dyn Connector>>>,
    changes: broadcast::Sender<Commit>,
    notifications: broadcast::Sender<Notification>,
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
        for warning in &config_warnings {
            tracing::warn!("{warning}");
        }
        let shared = Arc::new(Shared {
            store,
            sources: options.sources,
            connectors: RwLock::new(HashMap::new()),
            changes: broadcast::channel(256).0,
            notifications: broadcast::channel(64).0,
            status: watch::channel(Status::default()).0,
            wake: watch::channel(0).0,
            poll_interval: options.poll_interval,
            background: std::sync::atomic::AtomicBool::new(false),
            started_at: Timestamp(Timestamp::now().0 - NOTIFY_GRACE_MS),
            config_warnings,
        });
        runtime.spawn(sync::start(
            Arc::clone(&shared),
            options.kinds,
            options.tokens,
            options.background_sync,
        ));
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

    /// The store's revision now: what a reader is up to date with.
    pub fn revision(&self) -> Handle<Revision> {
        self.spawn(|shared| Box::pin(async move { shared.store(|store| store.read(|r| r.revision())).await }))
    }

    /// The commits after `since`, in order, as they were published; [`History::Forgotten`] when
    /// some were already pruned: the reader must read everything again.
    pub fn history(&self, since: Revision) -> Handle<History> {
        self.spawn(move |shared| {
            Box::pin(async move {
                shared
                    .store(move |store| {
                        store.read(|r| {
                            let now = r.revision()?;
                            let kept = r.oldest_change()?.unwrap_or(Revision(now.0 + 1));
                            // Everything after `since` must still be there: from `since + 1` on.
                            if since.0 + 1 < kept.0 && since < now {
                                return Ok(History::Forgotten { now });
                            }
                            let mut commits: Vec<Commit> = Vec::new();
                            for (revision, change) in r.changes_since(since)? {
                                match commits.last_mut() {
                                    Some(commit) if commit.revision == revision => commit.changes.push(change),
                                    _ => commits.push(Commit {
                                        revision,
                                        changes: vec![change],
                                    }),
                                }
                            }
                            Ok(History::Replay(commits))
                        })
                    })
                    .await
            })
        })
    }

    /// Forgets the changes of all but the last `keep` revisions; a reader behind them is told
    /// to read everything again.
    pub fn prune_history(&self, keep: i64) -> Handle<()> {
        self.spawn(move |shared| {
            Box::pin(async move {
                shared
                    .store(move |store| {
                        let now = store.read(|r| r.revision())?;
                        store.prune_changes(Revision(now.0 - keep))
                    })
                    .await
            })
        })
    }

    /// What looks wrong in `sources.toml` without stopping it from loading: keys this build or a
    /// source kind does not know.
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
