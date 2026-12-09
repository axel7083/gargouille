//! An item shown has its running checks read again (#299): every few seconds while it is shown,
//! until a while after it no longer is; one watcher per item, none past a spent quota or with
//! the source out of reach.

use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use gargouille_model::{Check, CheckConclusion, CheckStatus, CheckStep, Reason, Section, Timestamp};
use gargouille_source::{Error as SourceError, Fetched, Validator};

use super::{Script, TempDir, entry, key, poll, start_idle};
use crate::Engine;
use crate::live::{IDLE, LINGER, Next};

const EVERY: Duration = Duration::from_secs(10);

fn check(name: &str, status: CheckStatus, steps: Vec<CheckStep>) -> Check {
    Check {
        name: name.into(),
        status,
        conclusion: (status == CheckStatus::Completed).then_some(CheckConclusion::Success),
        url: None,
        run_id: Some("900".into()),
        job_id: Some(format!("{name}-job")),
        started_at: Some(Timestamp(1_000)),
        completed_at: None,
        steps,
    }
}

fn step(name: &str, status: CheckStatus) -> CheckStep {
    CheckStep {
        name: name.into(),
        status,
        conclusion: (status == CheckStatus::Completed).then_some(CheckConclusion::Success),
    }
}

/// An engine whose item 1 has a running check, stored; its source re-reads running checks every
/// ten seconds.
fn engine(dir: &TempDir, status: CheckStatus) -> (Arc<Script>, Engine) {
    let script = Arc::new(Script::default());
    *script.live_every.lock().unwrap() = Some(EVERY);
    *script.details_always.lock().unwrap() = Some(vec![Section::Checks(vec![check("test", status, Vec::new())])]);
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(100))], "e1")));
    let engine = start_idle(dir, &script);
    block_on(engine.sync_once()).unwrap();
    block_on(engine.refresh_details(key(1))).unwrap();
    script.details_read.lock().unwrap().clear();
    (script, engine)
}

/// One tick of item 1's watcher, at `at` on a clock that does not move by itself.
fn tick(engine: &Engine, at: Instant) -> Next {
    block_on(engine.spawn(move |shared| Box::pin(async move { Ok(crate::live::tick(&shared, &key(1), at).await) })))
        .unwrap()
}

/// Item 1 shown by one more panel, without the watcher's own loop: the test ticks it. Whether a
/// loop was to start.
fn hold(engine: &Engine) -> bool {
    block_on(engine.spawn(|shared| Box::pin(async move { Ok(shared.live.hold(&key(1))) }))).unwrap()
}

/// One panel showing item 1 stops, at `at`.
fn release(engine: &Engine, at: Instant) {
    block_on(engine.spawn(move |shared| {
        Box::pin(async move {
            shared.live.release(&key(1), at);
            Ok(())
        })
    }))
    .unwrap();
}

fn live_reads(script: &Script) -> Vec<Option<String>> {
    script
        .live_read
        .lock()
        .unwrap()
        .drain(..)
        .map(|(_, validator)| validator)
        .collect()
}

fn stored_checks(engine: &Engine) -> Vec<Check> {
    block_on(engine.item(key(1)))
        .unwrap()
        .unwrap()
        .sections
        .unwrap_or_default()
        .into_iter()
        .find_map(|section| match section {
            Section::Checks(checks) => Some(checks),
            _ => None,
        })
        .unwrap_or_default()
}

#[test]
fn a_shown_items_running_checks_are_read_every_ten_seconds_until_a_while_after_it_is_hidden() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir, CheckStatus::InProgress);
    let steps = vec![
        step("Set up", CheckStatus::Completed),
        step("Run tests", CheckStatus::InProgress),
    ];
    script.live_checks.lock().unwrap().push_back(Ok(Fetched::Fresh {
        value: vec![check("test", CheckStatus::InProgress, steps.clone())],
        validator: Some(Validator("j1".into())),
    }));
    let mut changes = engine.changes();
    let start = Instant::now();

    assert!(hold(&engine), "the first panel starts its watcher");
    assert_eq!(tick(&engine, start), Next::After(EVERY));
    assert_eq!(live_reads(&script), [None]);
    assert_eq!(stored_checks(&engine)[0].steps, steps, "its steps, stored");
    let published = std::iter::from_fn(|| changes.try_recv().ok())
        .flat_map(|commit| commit.changes)
        .any(|change| change.entity == crate::Changed::Details);
    assert!(published, "and published, so the panel updates");

    assert_eq!(tick(&engine, start + EVERY), Next::After(EVERY));
    assert_eq!(
        live_reads(&script),
        [Some("j1".to_owned())],
        "conditional on the last read"
    );
    assert!(changes.try_recv().is_err(), "unchanged: nothing written");

    let hidden = start + EVERY * 2;
    release(&engine, hidden);
    assert!(!block_on(async { engine.watching(&key(1)) }), "nobody shows it");
    assert_eq!(tick(&engine, hidden + Duration::from_secs(5)), Next::After(EVERY));
    assert_eq!(live_reads(&script).len(), 1, "still read for a while: it may come back");
    assert_eq!(tick(&engine, hidden + LINGER), Next::Stop);
    assert_eq!(live_reads(&script), Vec::<Option<String>>::new(), "then never again");
}

#[test]
fn an_item_has_one_watcher_whatever_shows_it() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir, CheckStatus::InProgress);
    let start = Instant::now();
    assert!(hold(&engine));
    assert!(!hold(&engine), "a second panel shares the watcher");
    release(&engine, start);
    assert!(engine.watching(&key(1)), "the other panel still shows it");
    assert_eq!(tick(&engine, start + LINGER * 2), Next::After(EVERY));
    assert_eq!(live_reads(&script).len(), 1);
}

#[test]
fn nothing_running_reads_nothing() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir, CheckStatus::Completed);
    assert!(hold(&engine));
    assert_eq!(tick(&engine, Instant::now()), Next::After(IDLE));
    assert_eq!(live_reads(&script), Vec::<Option<String>>::new());
    assert!(script.details_read.lock().unwrap().is_empty());
}

#[test]
fn a_check_that_ends_has_the_whole_details_read_again() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir, CheckStatus::InProgress);
    script.live_checks.lock().unwrap().push_back(Ok(Fetched::Fresh {
        value: vec![check("test", CheckStatus::Completed, Vec::new())],
        validator: None,
    }));
    assert!(hold(&engine));
    assert_eq!(tick(&engine, Instant::now()), Next::After(EVERY));
    assert_eq!(
        script.details_read.lock().unwrap().len(),
        1,
        "the merge box and the reviews may have changed with it"
    );
}

#[test]
fn a_spent_quota_stops_the_watcher_and_the_next_one_waits_for_the_reset() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir, CheckStatus::InProgress);
    script
        .live_checks
        .lock()
        .unwrap()
        .push_back(Err(SourceError::RateLimited { reset_at: None }));
    let start = Instant::now();
    assert!(hold(&engine));
    assert_eq!(tick(&engine, start), Next::Stop);
    assert_eq!(live_reads(&script).len(), 1);

    // Shown again before the reset: watched, but nothing read.
    assert!(hold(&engine), "a stopped watcher starts again");
    assert_eq!(tick(&engine, start + EVERY), Next::After(EVERY));
    assert_eq!(
        live_reads(&script),
        Vec::<Option<String>>::new(),
        "the quota is the user's"
    );
}

#[test]
fn the_source_out_of_reach_stops_the_watcher() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir, CheckStatus::InProgress);
    script
        .live_checks
        .lock()
        .unwrap()
        .push_back(Err(SourceError::Unreachable("offline".into())));
    assert!(hold(&engine));
    assert_eq!(tick(&engine, Instant::now()), Next::Stop);
    assert_eq!(live_reads(&script).len(), 1);
}

#[test]
fn a_watch_reads_on_its_own_and_stops_being_held_when_dropped() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir, CheckStatus::InProgress);
    *script.live_every.lock().unwrap() = Some(Duration::from_millis(20));
    let watch = engine.watch_details(key(1));
    let deadline = Instant::now() + Duration::from_secs(10);
    while script.live_read.lock().unwrap().len() < 2 {
        assert!(Instant::now() < deadline, "read again on its own");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(engine.watching(&key(1)));
    drop(watch);
    assert!(!engine.watching(&key(1)), "the panel gone, nobody shows it");
}

#[test]
fn an_item_shown_before_its_details_are_read_is_looked_at_again_soon() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    *script.live_every.lock().unwrap() = Some(EVERY);
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(100))], "e1")));
    let engine = start_idle(&dir, &script);
    // Its details are read only when it is opened: not yet.
    block_on(engine.sync_once()).unwrap();
    assert!(hold(&engine));
    assert_eq!(
        tick(&engine, Instant::now()),
        Next::After(crate::live::UNREAD),
        "the panel's own read is under way"
    );
}
