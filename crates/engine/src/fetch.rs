//! One item read by its key, for what names an item no feed brought: a linked item, a reference
//! in a text, a pasted link. The item is stored as any item (no feed lists it, so it is in no
//! inbox group) and the change published, so what shows it follows.
//!
//! Bounded so that a text being typed cannot send a storm of requests: a key read or being read
//! is not asked again, one not found (or failing) not again for [`MISS_FOR`], at most
//! [`AT_ONCE`] reads at a time, and none while the connection's quota is spent or it cannot be
//! reached.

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
}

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
    /// Not asked: the connection's quota is spent or it cannot be reached. Asked again later.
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
    let Some(connection) = connection_of(shared, key) else {
        return Ok(Read::Missed);
    };
    if limited(shared, &connection) {
        return Ok(Read::Skipped);
    }
    let connector = shared.connector(&connection)?;
    let _slot = shared
        .fetches
        .slots
        .acquire()
        .await
        .map_err(|_| crate::Error::Stopped)?;
    let items = match connector.lookup(&Lookup::Reference(key.clone())).await {
        Ok(items) => items,
        Err(gargouille_source::Error::Unsupported | gargouille_source::Error::NotFound) => return Ok(Read::Missed),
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

/// The connected connection reading `key`'s kind and host.
fn connection_of(shared: &Shared, key: &ItemKey) -> Option<String> {
    let status = shared.status.borrow();
    shared
        .sources
        .connections
        .iter()
        .filter(|connection| connection.kind == key.kind())
        .filter(|connection| connection_host(&connection.url).as_deref() == Some(key.host()))
        .find(|connection| {
            status
                .connections
                .get(&connection.id)
                .is_some_and(|state| state.connected)
        })
        .map(|connection| connection.id.clone())
}

/// Whether `connection` is not to be asked now: its quota spent until it resets, or it cannot be
/// reached.
fn limited(shared: &Shared, connection: &str) -> bool {
    let status = shared.status.borrow();
    let Some(state) = status.connections.get(connection) else {
        return false;
    };
    let spent = state
        .quota
        .is_some_and(|quota| quota.remaining == 0 && quota.reset_at.is_none_or(|reset_at| reset_at > Timestamp::now()));
    spent || state.offline_since.is_some()
}

/// The stored items among `keys`, in their order: feeds' or fetched.
pub(crate) async fn stored(shared: &Shared, keys: Vec<ItemKey>) -> Result<Vec<Item>> {
    shared
        .store(move |store| {
            store.read(|r| {
                let mut items = Vec::with_capacity(keys.len());
                for key in &keys {
                    if let Some(item) = r.item(key)? {
                        items.push(item);
                    }
                }
                Ok(items)
            })
        })
        .await
}
