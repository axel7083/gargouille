//! Running checks read again while an item is shown (#299). A panel showing an item holds a
//! [`DetailsWatch`]; while one is held, and for [`LINGER`] after the last one goes (the user may
//! come back to it), the item's watcher reads its running checks again as often as its kind says
//! ([`Connector::live`](gargouille_source::Connector::live): every ten seconds for GitHub and GitLab), conditionally on what it read
//! last ([`Connector::live_checks`](gargouille_source::Connector::live_checks)), and stores them: the panel shows each step as it goes. A
//! check that ends has the whole details read again (the merge box may have changed with it).
//!
//! The item changed since its details were read (their version is no longer its `updated_at`:
//! a session's turn end read it again, #925): its watcher reads them whole at once (#926).
//!
//! **Bounds.** One watcher per item, whatever shows it. Nothing is read while nothing runs and
//! the item did not change (the stored details are looked at every [`IDLE`]). Nothing is read while the connection's quota is
//! under a tenth or spent (the background reads' pause); a spent quota, a source out of reach or
//! a refused token stops the watcher, and the next panel shown starts it again.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use gargouille_model::{Check, CheckStatus, ItemKey, Section, Timestamp};
use gargouille_source::{Error as SourceError, Fetched, Validator};

use crate::{Error, Shared, details};

/// How long an item is still watched after the last panel showing it went.
pub(crate) const LINGER: Duration = Duration::from_secs(15);

/// How often a watcher with nothing running looks at the stored details again (no request).
pub(crate) const IDLE: Duration = Duration::from_secs(10);

/// How soon a watcher whose item was not read yet looks again (no request).
pub(crate) const UNREAD: Duration = Duration::from_secs(1);

/// What a watcher does after a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Next {
    /// Ticks again after this long.
    After(Duration),
    /// Ends.
    Stop,
}

/// The items shown, and their watchers.
#[derive(Debug, Default)]
pub(crate) struct Watches {
    items: Mutex<HashMap<ItemKey, Watch>>,
    /// The next watcher's generation: a watcher acts on its item only while it is the one
    /// started last, so one ending as another starts cannot touch the new one's state.
    next: std::sync::atomic::AtomicU64,
}

#[derive(Debug, Default)]
struct Watch {
    /// The panels showing it.
    holders: usize,
    /// When the last one went.
    released: Option<Instant>,
    /// Whether its watcher runs.
    running: bool,
    /// Which watcher runs.
    generation: u64,
    /// What the last live read returned, for the next one.
    validator: Option<Validator>,
}

impl Watches {
    /// One more panel shows `key`; the generation of the watcher to start, when none runs.
    pub(crate) fn hold(&self, key: &ItemKey) -> Option<u64> {
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        let watch = items.entry(key.clone()).or_default();
        watch.holders += 1;
        watch.released = None;
        if watch.running {
            return None;
        }
        watch.running = true;
        watch.validator = None;
        watch.generation = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Some(watch.generation)
    }

    /// One panel showing `key` went, at `at`.
    pub(crate) fn release(&self, key: &ItemKey, at: Instant) {
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(watch) = items.get_mut(key) {
            watch.holders = watch.holders.saturating_sub(1);
            if watch.holders == 0 {
                watch.released = Some(at);
                if !watch.running {
                    items.remove(key);
                }
            }
        }
    }

    /// Whether a panel shows `key`.
    pub(crate) fn watching(&self, key: &ItemKey) -> bool {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .is_some_and(|watch| watch.holders > 0)
    }

    /// Whether `key`'s watcher `generation` goes on at `now`; when its time is up, the item is
    /// forgotten (the next panel showing it starts another).
    fn goes_on(&self, key: &ItemKey, generation: u64, now: Instant) -> bool {
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(watch) = items.get(key).filter(|watch| watch.generation == generation) else {
            return false;
        };
        let on = watch.holders > 0
            || watch
                .released
                .is_none_or(|at| now.saturating_duration_since(at) < LINGER);
        if !on {
            items.remove(key);
        }
        on
    }

    /// `key`'s watcher `generation` ended; forgotten when nobody shows it. A newer watcher's
    /// state is left alone.
    fn stopped(&self, key: &ItemKey, generation: u64) {
        let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(watch) = items.get_mut(key).filter(|watch| watch.generation == generation) {
            watch.running = false;
            watch.validator = None;
            if watch.holders == 0 {
                items.remove(key);
            }
        }
    }

    fn validator(&self, key: &ItemKey) -> Option<Validator> {
        self.items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(key)
            .and_then(|watch| watch.validator.clone())
    }

    fn set_validator(&self, key: &ItemKey, generation: u64, validator: Option<Validator>) {
        if let Some(watch) = self
            .items
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(key)
            .filter(|watch| watch.generation == generation)
        {
            watch.validator = validator;
        }
    }
}

/// Held while a panel shows an item: its running checks are read again
/// ([`Engine::watch_details`](crate::Engine::watch_details)). Dropping it lets them be, a little
/// later.
#[must_use = "the item is watched only while this is held"]
pub struct DetailsWatch {
    watches: Arc<Watches>,
    key: ItemKey,
}

impl std::fmt::Debug for DetailsWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DetailsWatch")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

impl Drop for DetailsWatch {
    fn drop(&mut self) {
        self.watches.release(&self.key, Instant::now());
    }
}

/// Holds `key` for a panel, its watcher started on `runtime` when it does not run.
pub(crate) fn watch(shared: &Arc<Shared>, runtime: &tokio::runtime::Handle, key: ItemKey) -> DetailsWatch {
    if let Some(generation) = shared.live.hold(&key) {
        runtime.spawn(run(Arc::downgrade(shared), key.clone(), generation));
    }
    DetailsWatch {
        watches: Arc::clone(&shared.live),
        key,
    }
}

/// `key`'s watcher: ticks until it stops, or the engine goes.
async fn run(shared: std::sync::Weak<Shared>, key: ItemKey, generation: u64) {
    loop {
        let Some(engine) = shared.upgrade() else { return };
        let next = tick(&engine, &key, generation, Instant::now()).await;
        drop(engine);
        match next {
            Next::After(wait) => tokio::time::sleep(wait).await,
            Next::Stop => break,
        }
    }
}

/// One tick of `key`'s watcher at `now`: its running checks read again, stored when they changed.
pub(crate) async fn tick(shared: &Shared, key: &ItemKey, generation: u64, now: Instant) -> Next {
    let next = read(shared, key, generation, now).await;
    if next == Next::Stop {
        shared.live.stopped(key, generation);
    }
    next
}

async fn read(shared: &Shared, key: &ItemKey, generation: u64, now: Instant) -> Next {
    if !shared.live.goes_on(key, generation, now) {
        return Next::Stop;
    }
    let lookup = key.clone();
    let stored = shared
        .store(move |store| store.read(|r| Ok((r.item(&lookup)?, r.details(&lookup)?, r.details_freshness(&lookup)?))))
        .await;
    let (item, details, read) = match stored {
        Ok((Some(item), Some(details), read)) => (item, details, read),
        // Not read yet: its first read is the panel's, under way.
        Ok(_) => return Next::After(UNREAD),
        Err(error) => {
            tracing::warn!("cannot read a watched item: {error}");
            return Next::Stop;
        }
    };
    let Ok(connector) = shared.connector(&item.connection) else {
        return Next::Stop;
    };
    let spec = connector.live(key, &details.sections);
    // The item changed since its details were read (a turn's end read it again, #925): read
    // whole at once; after a failed read, later and later, as the background reads do.
    let stale = read.is_none_or(|(version, _)| version != item.updated_at);
    if stale && details::may_read(shared, &item.connection, now) && shared.details.due(&item, now) {
        let every = spec.map_or(IDLE, |spec| spec.every);
        return whole(shared, connector.as_ref(), &item, now, every).await;
    }
    let Some(spec) = spec else {
        return Next::After(IDLE);
    };
    if !details::may_read(shared, &item.connection, now) {
        return Next::After(spec.every);
    }
    let before: Vec<Check> = checks(&details.sections).to_vec();
    let validator = shared.live.validator(key);
    let answer = match connector.live_checks(key, &before, validator.as_ref()).await {
        Ok(answer) => answer,
        Err(SourceError::Unsupported) => {
            // The kind reads its checks with the rest: read them all, conditionally.
            return whole(shared, connector.as_ref(), &item, now, spec.every).await;
        }
        Err(error) => return stop_on(shared, &item.connection, error, now, spec.every),
    };
    let Fetched::Fresh { value, validator } = answer else {
        return Next::After(spec.every);
    };
    let ended = value.iter().any(|check| {
        check.status == CheckStatus::Completed
            && before
                .iter()
                .any(|was| same(was, check) && was.status != CheckStatus::Completed)
    });
    let sections: Vec<Section> = details
        .sections
        .into_iter()
        .map(|section| match section {
            Section::Checks(_) => Section::Checks(value.clone()),
            other => other,
        })
        .collect();
    let (stored_key, stored_validator, version) = (key.clone(), details.validator, item.updated_at);
    let written = shared
        .store(move |store| {
            store.write(|w| {
                w.put_details(
                    &stored_key,
                    &sections,
                    stored_validator.as_deref(),
                    version,
                    Timestamp::now(),
                )
            })
        })
        .await;
    let stored = match written {
        Ok(((), commit)) => {
            shared.publish(commit);
            true
        }
        Err(error) => {
            tracing::warn!("cannot store the checks read: {error}");
            false
        }
    };
    // Conditional on what was read only once it is stored.
    shared
        .live
        .set_validator(key, generation, stored.then_some(validator).flatten());
    if ended {
        // Stored ended first: a whole read the source answers unchanged keeps it so. The whole
        // read gives the running checks as the live read does (`Connector::details`), so the
        // next live read stays conditional, the connector asking so only for a check stored as
        // its answer was (#907).
        return whole(shared, connector.as_ref(), &item, now, spec.every).await;
    }
    Next::After(spec.every)
}

/// Whether `a` and `b` are the same check: the same job, else the same run and name (a rerun
/// of a job is another check of the same name).
fn same(a: &Check, b: &Check) -> bool {
    match (&a.job_id, &b.job_id) {
        (Some(a_job), Some(b_job)) => a_job == b_job,
        _ => a.run_id == b.run_id && a.name == b.name,
    }
}

/// The whole details read again (conditionally), for the watcher of `item`.
async fn whole(
    shared: &Shared,
    connector: &dyn gargouille_source::Connector,
    item: &gargouille_model::Item,
    now: Instant,
    every: Duration,
) -> Next {
    match details::read(shared, connector, item).await {
        Ok(running) => {
            shared.details.read(item, now, running);
            Next::After(every)
        }
        Err(error) => {
            let next = match error {
                Error::Source(error) => stop_on(shared, &item.connection, error, now, every),
                error => {
                    tracing::warn!("cannot read a watched item's details: {error}");
                    Next::After(every)
                }
            };
            if next != Next::Stop {
                // Read again when it changes, or later and later (`details::Schedule::due`).
                shared.details.failed(item, now, shared.poll_interval);
            }
            next
        }
    }
}

/// What a watcher does after the source refused it `error`: a spent quota pauses the
/// connection's background reads and stops it, as no network or a refused token does.
fn stop_on(shared: &Shared, connection: &str, error: SourceError, now: Instant, every: Duration) -> Next {
    match error {
        SourceError::RateLimited { reset_at } => {
            details::pause_until_reset(shared, connection, reset_at, now);
            tracing::info!(connection, "quota spent: live checks stop");
            Next::Stop
        }
        SourceError::Unreachable(_) | SourceError::Unauthorized(_) => {
            tracing::info!(connection, "live checks stop: {error}");
            Next::Stop
        }
        error => {
            tracing::warn!(connection, "cannot read the running checks: {error}");
            Next::After(every)
        }
    }
}

fn checks(sections: &[Section]) -> &[Check] {
    sections
        .iter()
        .find_map(|section| match section {
            Section::Checks(checks) => Some(checks.as_slice()),
            _ => None,
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> ItemKey {
        ItemKey::change("fake", "example.com", "acme/widget", 1)
    }

    #[test]
    fn a_watcher_ending_as_the_item_is_shown_again_leaves_one_watcher() {
        let watches = Watches::default();
        let start = Instant::now();
        let first = watches.hold(&key()).expect("W1 starts");
        watches.release(&key(), start);
        // W1 finds its time is up…
        assert!(!watches.goes_on(&key(), first, start + LINGER));
        // …the item is shown again before W1 says it stopped: W2 starts…
        let second = watches.hold(&key()).expect("W2 starts");
        // …then W1 says it stopped: W2 still runs.
        watches.stopped(&key(), first);
        assert_eq!(watches.hold(&key()), None, "no third watcher");
        assert!(watches.goes_on(&key(), second, start + LINGER), "W2 goes on");
        assert!(!watches.goes_on(&key(), first, start + LINGER), "W1 is done");
    }
}
