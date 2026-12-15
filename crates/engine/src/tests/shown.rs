//! The item shown reads its details again when they are stale or old (#926): one read per item
//! whoever asks, none when they are fresh.

use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use gargouille_model::{Reason, Timestamp};
use gargouille_source::Error as SourceError;

use super::{Script, TempDir, entry, eventually, key, poll, start_idle};
use crate::{Engine, Freshness};

/// A minute: details read since are fresh.
const MINUTE: Freshness = Freshness::Within(Duration::from_mins(1));

/// An engine whose item 1, updated at 100, is stored; its details not read.
fn engine(dir: &TempDir) -> (Arc<Script>, Engine) {
    let script = Arc::new(Script::default());
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(100))], "e1")));
    let engine = start_idle(dir, &script);
    block_on(engine.sync_once()).unwrap();
    (script, engine)
}

fn reads(script: &Script) -> usize {
    script.details_read.lock().unwrap().drain(..).count()
}

/// How many ask for item 1's details while a read of them is in flight.
fn joining(engine: &Engine) -> usize {
    block_on(engine.spawn(|shared| Box::pin(async move { Ok(shared.details_reads.joining(&key(1))) }))).unwrap()
}

#[test]
fn two_reads_of_an_items_details_at_once_send_one() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    let (release, gate) = futures::channel::oneshot::channel();
    *script.details_gate.lock().unwrap() = Some(gate);

    let first = engine.refresh_details(key(1));
    eventually(|| script.details_read.lock().unwrap().len() == 1);
    let second = engine.refresh_details(key(1));
    eventually(|| joining(&engine) == 1);
    release.send(()).unwrap();
    block_on(first).unwrap();
    block_on(second).unwrap();
    assert_eq!(reads(&script), 1, "the second joined the first");

    block_on(engine.refresh_details(key(1))).unwrap();
    assert_eq!(reads(&script), 1, "once it ended, the next asks again");
}

/// Item 1's details' version, as stored.
fn version(engine: &Engine) -> Option<Timestamp> {
    block_on(engine.spawn(|shared| {
        Box::pin(async move { shared.store(|store| store.read(|r| r.details_freshness(&key(1)))).await })
    }))
    .unwrap()
    .map(|(version, _)| version)
}

/// Item 1 changed at its source: updated at 200.
fn changed(engine: &Engine, script: &Script) {
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(200))], "e2")));
    block_on(engine.sync_once()).unwrap();
}

#[test]
fn a_read_at_a_newer_version_waits_for_the_older_one_then_reads() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    let (release, gate) = futures::channel::oneshot::channel();
    *script.details_gate.lock().unwrap() = Some(gate);
    let first = engine.refresh_details(key(1));
    eventually(|| script.details_read.lock().unwrap().len() == 1);

    changed(&engine, &script);
    let second = engine.refresh_details(key(1));
    eventually(|| joining(&engine) == 1);
    assert_eq!(script.details_read.lock().unwrap().len(), 1, "it waits");
    release.send(()).unwrap();
    block_on(first).unwrap();
    block_on(second).unwrap();
    assert_eq!(
        reads(&script),
        2,
        "the older read could not stand for the newer version"
    );
    assert_eq!(version(&engine), Some(Timestamp(200)));
}

#[test]
fn a_read_given_up_lets_who_joined_it_read() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    let (_release, gate) = futures::channel::oneshot::channel::<()>();
    *script.details_gate.lock().unwrap() = Some(gate);
    let leader = block_on(engine.spawn(|shared| {
        Box::pin(async move {
            Ok(tokio::spawn(
                async move { crate::refresh_details(&shared, key(1)).await },
            ))
        })
    }))
    .unwrap();
    eventually(|| script.details_read.lock().unwrap().len() == 1);
    let joined = engine.refresh_details(key(1));
    eventually(|| joining(&engine) == 1);

    leader.abort();
    block_on(joined).unwrap();
    assert_eq!(reads(&script), 2, "the one who joined read itself");
    assert_eq!(version(&engine), Some(Timestamp(100)));
}

#[test]
fn what_the_source_answered_a_read_is_told_to_who_joined_it() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    script
        .details
        .lock()
        .unwrap()
        .push_back(Err(SourceError::Unreachable("offline".into())));
    let (release, gate) = futures::channel::oneshot::channel();
    *script.details_gate.lock().unwrap() = Some(gate);
    let first = engine.refresh_details(key(1));
    eventually(|| script.details_read.lock().unwrap().len() == 1);
    let second = engine.refresh_details(key(1));
    eventually(|| joining(&engine) == 1);
    release.send(()).unwrap();

    for refreshed in [block_on(first), block_on(second)] {
        assert!(
            matches!(refreshed, Err(crate::Error::Source(SourceError::Unreachable(_)))),
            "{refreshed:?}"
        );
    }
    assert_eq!(reads(&script), 1, "the source asked once");
}

#[test]
fn details_never_read_are_read() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    block_on(engine.refresh_details_if(key(1), MINUTE)).unwrap();
    assert_eq!(reads(&script), 1);
}

#[test]
fn fresh_details_are_not_read_again() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    block_on(engine.refresh_details(key(1))).unwrap();
    assert_eq!(reads(&script), 1);

    block_on(engine.refresh_details_if(key(1), MINUTE)).unwrap();
    assert_eq!(reads(&script), 0, "read under a minute ago, at the item's version");
}

#[test]
fn details_older_than_asked_are_read_again() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    block_on(engine.refresh_details(key(1))).unwrap();
    assert_eq!(reads(&script), 1);

    block_on(engine.refresh_details_if(key(1), Freshness::Within(Duration::ZERO))).unwrap();
    assert_eq!(reads(&script), 1);
}

#[test]
fn details_of_an_item_changed_since_are_read_again() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    block_on(engine.refresh_details(key(1))).unwrap();
    assert_eq!(reads(&script), 1);
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(200))], "e2")));
    block_on(engine.sync_once()).unwrap();

    block_on(engine.refresh_details_if(key(1), MINUTE)).unwrap();
    assert_eq!(reads(&script), 1, "stale: read at 100, the item is at 200");
    block_on(engine.refresh_details_if(key(1), MINUTE)).unwrap();
    assert_eq!(reads(&script), 0, "read at 200 now");
}

#[test]
fn an_item_not_stored_reads_nothing() {
    let dir = TempDir::new();
    let (script, engine) = engine(&dir);
    block_on(engine.refresh_details_if(key(9), MINUTE)).unwrap();
    assert_eq!(reads(&script), 0);
}
