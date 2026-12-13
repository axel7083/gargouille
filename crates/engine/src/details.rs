//! Details read in the background (#298): the open items of the inbox that need the user (an
//! event feed's, #418) have their details
//! (state, changes, mergeability, reviews, checks) read on each sync round they changed, when
//! their kind asks for it ([`Connector::reads_in_background`]), so that the attention rules and
//! briefs see them as they are. Never on a timer (#797): an unchanged item is not read again; its
//! running checks are read live while its page shows them ([`crate::live`]).
//!
//! Each read gives the source the stored validator: an unchanged answer costs no quota where the
//! source has conditional requests, and writes nothing. A round reads at most
//! [`MAX_PER_ROUND`] items of a connection, the newest first, one after another (the
//! connections at the same time); it leaves a connection whose quota runs low alone, stops at
//! one whose quota is spent (until it resets) or which cannot be reached, and keeps what is
//! stored.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gargouille_model::{Care, Item, ItemKey, Timestamp};
use gargouille_source::{Connector, Error as SourceError, Fetched, Quota, Validator};

use crate::{Error, Result, Shared, inbox};

/// Items of one connection read in a round, at most.
pub(crate) const MAX_PER_ROUND: usize = 20;

/// How long a connection whose quota is spent waits when the source does not say when it resets.
const SPENT_WAIT: Duration = Duration::from_mins(15);

/// What the engine remembers of its background reads, in memory: after a start, each item is
/// read once again (with its stored validator, so at no cost where nothing changed).
#[derive(Debug, Default)]
pub(crate) struct Schedule {
    /// Each item's last read: the version it was read at, and when.
    reads: Mutex<HashMap<ItemKey, Read>>,
    /// Connections whose quota is spent, until it resets.
    paused: Mutex<HashMap<String, Instant>>,
    /// Connections whose last round stopped, refused or unreachable, until one of their reads
    /// succeeds.
    stopped: Mutex<HashSet<String>>,
    /// Held by a round: rounds started together (a feed read waking the background one while
    /// `sync_once` runs its own) run one after the other, so no item is read twice.
    round: tokio::sync::Mutex<()>,
}

#[derive(Debug, Clone, Copy)]
struct Read {
    version: Timestamp,
    at: Instant,
    /// The read failed: nothing was stored.
    failed: bool,
}

impl Schedule {
    /// `item` was read at `at` (opened, or in a round).
    pub(crate) fn read(&self, item: &Item, at: Instant) {
        self.record(item, at, false);
        self.stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&item.connection);
    }

    /// Reading `item` at `at` failed: read again when it changes or its time comes.
    fn failed(&self, item: &Item, at: Instant) {
        self.record(item, at, true);
    }

    fn record(&self, item: &Item, at: Instant, failed: bool) {
        self.reads.lock().unwrap_or_else(PoisonError::into_inner).insert(
            item.key.clone(),
            Read {
                version: item.updated_at,
                at,
                failed,
            },
        );
    }

    /// `connection`'s background reads stopped (refused, unreachable) until one succeeds.
    fn stop(&self, connection: &str) {
        self.stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(connection.to_owned());
    }

    /// Whether reading `item` as it is now failed, or its connection's reads stopped.
    fn refused(&self, item: &Item) -> bool {
        self.stopped
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&item.connection)
            || self
                .reads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&item.key)
                .is_some_and(|read| read.failed && read.version == item.updated_at)
    }

    /// Whether `item` is to be read at `now`: never read, changed since its last read, or its
    /// last read failed at least `retry` ago.
    fn due(&self, item: &Item, retry: Duration, now: Instant) -> bool {
        self.reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&item.key)
            .is_none_or(|read| {
                read.version != item.updated_at || (read.failed && now.saturating_duration_since(read.at) >= retry)
            })
    }

    /// Forgets the items not in `kept`: they left "needs me", closed or were marked done.
    fn keep(&self, kept: &HashSet<ItemKey>) {
        self.reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|key, _| kept.contains(key));
    }

    /// Whether `connection`'s quota is spent at `now`.
    fn paused(&self, connection: &str, now: Instant) -> bool {
        let mut paused = self.paused.lock().unwrap_or_else(PoisonError::into_inner);
        match paused.get(connection) {
            Some(until) if *until > now => true,
            Some(_) => {
                paused.remove(connection);
                false
            }
            None => false,
        }
    }

    fn pause(&self, connection: &str, until: Instant) {
        self.paused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(connection.to_owned(), until);
    }
}

/// Who the user is on each connection, asked once (in memory only: an account name is never
/// written down), and the connections that cannot say (no account).
#[derive(Debug, Default)]
pub(crate) struct Logins {
    known: Mutex<HashMap<String, String>>,
    none: Mutex<HashSet<String>>,
}

impl Logins {
    /// Remembers `connection`'s login; whether it is new.
    pub(crate) fn learn(&self, connection: &str, login: &str) -> bool {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if known.get(connection).is_some_and(|known| known == login) {
            return false;
        }
        known.insert(connection.to_owned(), login.to_owned());
        true
    }

    /// Every login known, by connection.
    pub(crate) fn all(&self) -> HashMap<String, String> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The connections whose login is still to ask.
    fn unknown(&self, connections: impl IntoIterator<Item = String>) -> Vec<String> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let none = self.none.lock().unwrap_or_else(PoisonError::into_inner);
        connections
            .into_iter()
            .filter(|connection| !known.contains_key(connection) && !none.contains(connection))
            .collect()
    }

    fn has_none(&self, connection: &str) {
        self.none
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(connection.to_owned());
    }
}

/// Asks the connections whose login is not known yet who the user is on them (once each, the
/// connections at the same time); a connection without an account is not asked again.
async fn learn_logins(shared: &Shared) {
    let connected: Vec<String> = shared
        .connectors
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .cloned()
        .collect();
    let unknown = shared.logins.unknown(connected);
    futures::future::join_all(unknown.into_iter().map(|connection| async move {
        let Ok(connector) = shared.connector(&connection) else {
            return;
        };
        match connector.login().await {
            Ok(login) => shared.learned_login(&connection, &login).await,
            Err(SourceError::Unauthorized(_) | SourceError::Unsupported | SourceError::NotFound) => {
                shared.logins.has_none(&connection);
            }
            // Asked again on the next round.
            Err(error) => tracing::info!(connection, "cannot ask who the user is: {error}"),
        }
    }))
    .await;
}

/// Pauses `connection`'s reads of details (the background's, the live ones) until its quota
/// resets at `reset_at`, said or not.
pub(crate) fn pause_until_reset(shared: &Shared, connection: &str, reset_at: Option<Timestamp>, now: Instant) {
    // A reset said to be past (clocks differ) still waits a poll interval, as feeds do.
    let wait = reset_at
        .map_or(SPENT_WAIT, |reset_at| {
            Duration::from_millis(u64::try_from(reset_at.0.saturating_sub(Timestamp::now().0)).unwrap_or(0))
        })
        .max(shared.poll_interval);
    shared.details.pause(connection, now + wait);
}

/// Whether `connection`'s details may be read at `now` beyond what the user opens: its quota
/// is not spent, nor under a tenth.
pub(crate) fn may_read(shared: &Shared, connection: &str, now: Instant) -> bool {
    let quota = shared
        .status
        .borrow()
        .connections
        .get(connection)
        .and_then(|status| status.quota);
    !shared.details.paused(connection, now) && !low(quota)
}

/// Whether `item`'s details are to come from the background reads at `now`: its connection's
/// reads run (its quota is neither spent nor low, they were not refused, it was reachable) and
/// reading it as it is now did not fail. A brief waits for them only then (#583).
pub(crate) fn coming(shared: &Shared, item: &Item, now: Instant) -> bool {
    may_read(shared, &item.connection, now) && !shared.details.refused(item)
}

/// Whether the quota left is the user's: under a tenth of it, background reads stop.
fn low(quota: Option<Quota>) -> bool {
    quota.is_some_and(|quota| quota.limit > 0 && quota.remaining.saturating_mul(10) < quota.limit)
}

/// One round of background reads, at `now`.
pub(crate) async fn round(shared: &Shared, now: Instant) {
    let _round = shared.details.round.lock().await;
    learn_logins(shared).await;
    let due = match due(shared, now).await {
        Ok(due) => due,
        Err(error) => {
            tracing::error!("cannot list the details to read: {error}");
            return;
        }
    };
    futures::future::join_all(
        due.into_iter()
            .map(|(connector, items)| read_connection(shared, connector, items, now)),
    )
    .await;
}

/// Whether `row` is one whose details the background reads: it needs the user, is not done, may
/// still be open ([`gargouille_model::ItemState::may_be_open`]), and `connector` reads its kind in
/// the background ([`Connector::reads_in_background`]). The one rule rounds schedule by and a
/// brief waits on ([`coming`]), so a brief never waits for a read no round makes (#630, #798).
pub(crate) fn in_background(connector: &dyn Connector, row: &inbox::InboxRow) -> bool {
    row.care == Care::NeedsMe
        && !row.done
        && row.item.state.may_be_open()
        && connector.reads_in_background(&row.item, Some(Care::NeedsMe))
}

/// The items to read, by connection, the newest first, [`MAX_PER_ROUND`] at most each.
async fn due(shared: &Shared, now: Instant) -> Result<Vec<(Arc<dyn Connector>, Vec<Item>)>> {
    let (entries, known) = inbox::event_entries(shared).await?;
    let mut open: Vec<inbox::InboxRow> = inbox::merge(entries, &known)
        .into_iter()
        .filter(|row| row.care == Care::NeedsMe && !row.done && row.item.state.may_be_open())
        .collect();
    shared
        .details
        .keep(&open.iter().map(|row| row.item.key.clone()).collect());
    open.sort_by_key(|row| std::cmp::Reverse(row.item.updated_at));
    let quotas: HashMap<String, Option<Quota>> = shared
        .status
        .borrow()
        .connections
        .iter()
        .map(|(id, status)| (id.clone(), status.quota))
        .collect();
    let mut by_connection: Vec<(String, Arc<dyn Connector>, Vec<Item>)> = Vec::new();
    for row in open {
        let item = &row.item;
        let at = if let Some(at) = by_connection.iter().position(|(id, ..)| *id == item.connection) {
            at
        } else {
            if shared.details.paused(&item.connection, now) || low(quotas.get(&item.connection).copied().flatten()) {
                continue;
            }
            let Ok(connector) = shared.connector(&item.connection) else {
                continue;
            };
            by_connection.push((item.connection.clone(), connector, Vec::new()));
            by_connection.len() - 1
        };
        let (_, connector, items) = &mut by_connection[at];
        // A read that failed is tried again a poll interval later, or once the item changes.
        if items.len() < MAX_PER_ROUND
            && in_background(connector.as_ref(), &row)
            && shared.details.due(item, shared.poll_interval, now)
        {
            items.push(row.item);
        }
    }
    Ok(by_connection
        .into_iter()
        .filter(|(_, _, items)| !items.is_empty())
        .map(|(_, connector, items)| (connector, items))
        .collect())
}

/// Reads `items` of one connection one after another; stops when the source cannot answer.
async fn read_connection(shared: &Shared, connector: Arc<dyn Connector>, items: Vec<Item>, now: Instant) {
    for item in items {
        match read(shared, connector.as_ref(), &item).await {
            Ok(()) => shared.details.read(&item, now),
            Err(Error::Source(SourceError::RateLimited { reset_at })) => {
                tracing::info!(connection = item.connection, "quota spent: background details wait");
                pause_until_reset(shared, &item.connection, reset_at, now);
                return;
            }
            Err(Error::Source(SourceError::Unreachable(_))) => {
                tracing::info!(connection = item.connection, "unreachable: background details stop");
                shared.details.stop(&item.connection);
                return;
            }
            Err(Error::Source(SourceError::Unauthorized(_))) => {
                // Every other read would be refused too; the next round tries again.
                tracing::warn!(connection = item.connection, "token refused: background details stop");
                shared.details.stop(&item.connection);
                return;
            }
            Err(error) => {
                // Read again when it changes, or a poll interval later; not on every round.
                tracing::warn!(connection = item.connection, "cannot read an item's details: {error}");
                shared.details.failed(&item, now);
            }
        }
    }
}

/// Reads `item`'s details with the stored validator and stores them when they changed, with the
/// item's version they were read at (the rules read its reviews for that version only); the
/// change is published.
pub(crate) async fn read(shared: &Shared, connector: &dyn Connector, item: &Item) -> Result<()> {
    let lookup = item.key.clone();
    let cached = shared.store(move |store| store.read(|r| r.details(&lookup))).await?;
    let validator = cached.and_then(|cached| cached.validator).map(Validator);
    let fetched = connector.details(&item.key, validator.as_ref()).await?;
    let (key, version, now) = (item.key.clone(), item.updated_at, Timestamp::now());
    let ((), commit) = shared
        .store(move |store| {
            store.write(|w| match fetched {
                Fetched::Fresh { value, validator } => {
                    w.put_details(&key, &value, validator.as_ref().map(|v| v.0.as_str()), version, now)
                }
                Fetched::Unchanged => w.details_confirmed(&key, version, now),
            })
        })
        .await?;
    shared.publish(commit);
    Ok(())
}
