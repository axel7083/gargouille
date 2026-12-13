//! One item read by its key, for what names an item no feed brought: a linked item, a reference
//! in a text, a pasted link. The item is stored as any item (no feed lists it, so it is in no
//! inbox group) and the change published, so what shows it follows.
//!
//! Bounded so that a text being typed cannot send a storm of requests: a key read or being read
//! is not asked again, one not found (or failing) not again for [`MISS_FOR`], at most
//! [`AT_ONCE`] reads at a time, and none through a connection not connected, whose quota is spent
//! or that cannot be reached (another of the same host is asked instead; with none, the key is
//! asked again later, not cached as missing).

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use gargouille_model::{Item, ItemKey, Timestamp};
use gargouille_source::Lookup;

use crate::{Result, Shared, connection_host};

/// How many items are read at a time, across connections.
pub(crate) const AT_ONCE: usize = 2;
/// How long a key not found, or whose read failed, is not asked again.
pub(crate) const MISS_FOR: Duration = Duration::from_mins(10);

/// What is being read, and what was not found lately.
pub(crate) struct Fetches {
    slots: tokio::sync::Semaphore,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    reading: HashSet<ItemKey>,
    missed: HashMap<ItemKey, Instant>,
    /// Connections a lookup found rate limited or unreachable, passed by until then, and why.
    limited: HashMap<String, (Instant, PassedBy)>,
}

/// Why a lookup passes a connection by.
#[derive(Debug, Clone)]
enum PassedBy {
    /// Its source said it is rate limited, until when if it said.
    RateLimited(Option<Timestamp>),
    /// It could not be reached.
    Unreachable(String),
}

impl PassedBy {
    /// What a request through it would fail with.
    fn error(self) -> gargouille_source::Error {
        match self {
            Self::RateLimited(reset_at) => gargouille_source::Error::RateLimited { reset_at },
            Self::Unreachable(why) => gargouille_source::Error::Unreachable(why),
        }
    }
}

/// How long a connection a lookup found unreachable (or rate limited, its source not saying
/// until when) is passed by.
pub(crate) const PASS_BY: Duration = Duration::from_mins(1);
/// The longest a rate limit passes a connection by.
const PASS_BY_AT_MOST: Duration = Duration::from_hours(1);

impl Default for Fetches {
    fn default() -> Self {
        Self {
            slots: tokio::sync::Semaphore::new(AT_ONCE),
            state: Mutex::default(),
        }
    }
}

impl Fetches {
    /// Whether `key` may be read now: not being read, not missed lately. When it may, it is
    /// being read until [`Fetches::end`].
    fn begin(&self, key: &ItemKey) -> bool {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        if state.reading.contains(key) {
            return false;
        }
        if state.missed.get(key).is_some_and(|at| at.elapsed() < MISS_FOR) {
            return false;
        }
        state.missed.remove(key);
        state.reading.insert(key.clone())
    }

    /// Passes `connection` by until `until`, for `why`.
    fn limit(&self, connection: &str, until: Instant, why: PassedBy) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.limited.insert(connection.to_owned(), (until, why));
    }

    /// Why `connection` is passed by now, if it is.
    fn passed_by(&self, connection: &str) -> Option<PassedBy> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        state.limited.retain(|_, (until, _)| *until > now);
        state.limited.get(connection).map(|(_, why)| why.clone())
    }

    /// Whether `key` is cached as missing.
    #[cfg(test)]
    pub(crate) fn missed(&self, key: &ItemKey) -> bool {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.missed.get(key).is_some_and(|at| at.elapsed() < MISS_FOR)
    }

    /// One of the slots reads take, held while it reads.
    pub(crate) async fn slot(&self) -> Result<tokio::sync::SemaphorePermit<'_>> {
        self.slots.acquire().await.map_err(|_| crate::Error::Stopped)
    }

    /// `key` was read; `missed` when it is still not stored.
    fn end(&self, key: &ItemKey, missed: bool) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.reading.remove(key);
        if missed {
            let now = Instant::now();
            state.missed.retain(|_, at| now.duration_since(*at) < MISS_FOR);
            state.missed.insert(key.clone(), now);
        }
    }
}

/// How a read ended.
enum Read {
    /// Read and stored, under its own key (an issue number may be a pull request's).
    Stored(Box<Item>),
    /// Not there, not readable by any connection, or failed: not asked again for a while.
    Missed,
    /// Not asked, or asked and rate limited or cut off: no connection of its host may be asked
    /// now (not connected, its quota spent, unreachable). Asked again later.
    Skipped,
}

/// Item `key`: stored, or read from its source and stored. `None` when no connection reads it,
/// its source does not have it, or it is not read now (being read, missed lately, the connection
/// limited); what is read later is published.
pub(crate) async fn item(shared: &Shared, key: ItemKey) -> Result<Option<Item>> {
    let lookup = key.clone();
    if let Some(item) = shared.store(move |store| store.read(|r| r.item(&lookup))).await? {
        return Ok(Some(item));
    }
    if !shared.fetches.begin(&key) {
        return Ok(None);
    }
    let read = read(shared, &key).await;
    let missed = match &read {
        Ok(Read::Stored(item)) => item.key != key,
        Ok(Read::Skipped) => false,
        Ok(Read::Missed) | Err(_) => true,
    };
    shared.fetches.end(&key, missed);
    match read? {
        Read::Stored(item) => Ok(Some(*item)),
        Read::Missed | Read::Skipped => Ok(None),
    }
}

async fn read(shared: &Shared, key: &ItemKey) -> Result<Read> {
    crate::ready(shared).await?;
    let connection = match connection_of(shared, key) {
        Reader::Connection(connection) => connection,
        Reader::NoneNow => return Ok(Read::Skipped),
        Reader::None => return Ok(Read::Missed),
    };
    let connector = shared.connector(&connection)?;
    let _slot = shared.fetches.slot().await?;
    let items = match connector.lookup(&Lookup::Reference(key.clone())).await {
        Ok(items) => items,
        Err(gargouille_source::Error::Unsupported | gargouille_source::Error::NotFound) => return Ok(Read::Missed),
        Err(error) if pass_by(shared, &connection, &error) => {
            tracing::debug!(connection, "reading an item by its key: {error}");
            return Ok(Read::Skipped);
        }
        Err(error) => {
            tracing::warn!(connection, "cannot read an item by its key: {error}");
            return Err(error.into());
        }
    };
    let Some(item) = items.into_iter().next() else {
        return Ok(Read::Missed);
    };
    let stored = item.clone();
    let ((), commit) = shared.store(move |store| store.write(|w| w.put_item(&stored))).await?;
    shared.publish(commit);
    Ok(Read::Stored(Box::new(item)))
}

/// Which connection reads an item.
enum Reader {
    /// This one: connected, its quota not spent, reachable.
    Connection(String),
    /// Some are configured for its kind and host, none may be asked now.
    NoneNow,
    /// None is configured for its kind and host.
    None,
}

/// The first connection of `key`'s kind and host that may be asked now.
fn connection_of(shared: &Shared, key: &ItemKey) -> Reader {
    let status = shared.status.borrow();
    let mut configured = shared
        .sources
        .connections
        .iter()
        .filter(|connection| connection.kind == key.kind())
        .filter(|connection| connection_host(&connection.url).as_deref() == Some(key.host()))
        .peekable();
    if configured.peek().is_none() {
        return Reader::None;
    }
    configured
        .find(|connection| {
            status
                .connections
                .get(&connection.id)
                .is_some_and(|state| state.connected)
                && refusal(&status, shared, &connection.id).is_none()
        })
        .map_or(Reader::NoneNow, |connection| Reader::Connection(connection.id.clone()))
}

/// Whether `connection` may be asked something now, by a lookup made on demand (a search at its
/// source): it is connected, its quota is not spent and it can be reached; else what asking would
/// fail with.
pub(crate) fn may_ask(shared: &Shared, connection: &str) -> Result<()> {
    let status = shared.status.borrow();
    if !status.connections.get(connection).is_some_and(|state| state.connected) {
        return Err(crate::Error::NotConnected(connection.to_owned()));
    }
    refusal(&status, shared, connection).map_or(Ok(()), |error| Err(error.into()))
}

/// What a request through `connection` would fail with now, by what the status says (its quota
/// spent until it resets, it cannot be reached) and what lookups met (a rate limit, no answer);
/// `None` when it may be asked.
fn refusal(status: &crate::Status, shared: &Shared, connection: &str) -> Option<gargouille_source::Error> {
    if let Some(state) = status.connections.get(connection) {
        if let Some(quota) = state.quota
            && quota.remaining == 0
            && quota.reset_at.is_none_or(|reset_at| reset_at > Timestamp::now())
        {
            return Some(gargouille_source::Error::RateLimited {
                reset_at: quota.reset_at,
            });
        }
        if state.offline_since.is_some() {
            return Some(gargouille_source::Error::Unreachable(
                state.error.clone().unwrap_or_else(|| "offline".to_owned()),
            ));
        }
    }
    shared.fetches.passed_by(connection).map(PassedBy::error)
}

/// Passes `connection` by when a lookup through it met `error`, a rate limit (until it resets,
/// [`PASS_BY_AT_MOST`] at most) or no answer ([`PASS_BY`]); whether it did.
pub(crate) fn pass_by(shared: &Shared, connection: &str, error: &gargouille_source::Error) -> bool {
    let (wait, why) = match error {
        gargouille_source::Error::RateLimited { reset_at } => (
            reset_at.map_or(PASS_BY, |reset_at| {
                let left = u64::try_from(reset_at.0.saturating_sub(Timestamp::now().0)).unwrap_or(0);
                Duration::from_millis(left).clamp(Duration::from_secs(1), PASS_BY_AT_MOST)
            }),
            PassedBy::RateLimited(*reset_at),
        ),
        gargouille_source::Error::Unreachable(why) => (PASS_BY, PassedBy::Unreachable(why.clone())),
        _ => return false,
    };
    shared.fetches.limit(connection, Instant::now() + wait, why);
    true
}
