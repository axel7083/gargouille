//! A session's items, linked or named by its agent, read again when its turn ends (#925):
//! conditionally, one request each, in the background; what changed is stored and published.

use std::sync::Arc;

use futures::executor::block_on;
use gargouille_model::agent::{SessionAbout, SessionKey, StartOptions};
use gargouille_model::{ItemKey, ItemState, Reason, Timestamp};
use gargouille_source::{Error as SourceError, Fetched, Validator};

use super::{
    Script, TempDir, entry, eventually, key, poll, read_feed, start_idle, start_session, start_with_fake_agent_for,
};
use crate::{Changed, Engine};

/// The items read again since the last call: each one's number and the validator it was given.
fn read(script: &Script) -> Vec<(u64, Option<String>)> {
    script
        .items_read
        .lock()
        .unwrap()
        .drain(..)
        .map(|(key, validator)| match key.item() {
            gargouille_model::ItemRef::Change(number) => (*number, validator),
            other => panic!("not a change: {other:?}"),
        })
        .collect()
}

/// Item `number` as a source answers it now: merged, updated at `updated_at`.
fn merged(number: u64, updated_at: i64, validator: &str) -> Fetched<gargouille_model::Item> {
    let mut item = entry(number, Reason::Author, Timestamp(updated_at)).item;
    item.state = ItemState::Merged;
    Fetched::Fresh {
        value: item,
        validator: Some(Validator(validator.to_owned())),
    }
}

fn state(engine: &Engine, number: u64) -> ItemState {
    block_on(engine.item(key(number))).unwrap().unwrap().row.item.state
}

/// Items 1 to `count` stored, by the notifications feed.
fn store_items(script: &Script, engine: &Engine, count: u64) {
    let entries = (1..=count)
        .map(|number| entry(number, Reason::Author, Timestamp(100 + i64::try_from(number).unwrap())))
        .collect();
    script.polls.lock().unwrap().push_back(Ok(poll(entries, "e1")));
    read_feed(engine, "inbox");
}

#[test]
fn a_turn_end_reads_each_stored_linked_item_again_with_its_validator_without_waiting() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_with_fake_agent_for(&dir, &[], &script, None);
    store_items(&script, &engine, 2);
    eventually(|| block_on(engine.item(key(2))).unwrap().is_some());
    let session = start_session(&engine, &dir).unwrap();
    // 3 is not stored: nothing to read it again for.
    block_on(engine.link_items(session, vec![key(1), key(2), key(3), key(1)])).unwrap();
    // Newest first: 2 (unchanged), then 1, merged meanwhile.
    script.items.lock().unwrap().push_back(Ok(Fetched::Unchanged));
    script.items.lock().unwrap().push_back(Ok(merged(1, 200, "W/\"v1\"")));
    let (release, gate) = futures::channel::oneshot::channel();
    *script.items_gate.lock().unwrap() = Some(gate);
    let mut changes = engine.changes();

    block_on(engine.prompt_text(session, "hello".into())).unwrap();

    // The turn ended while the first read is still held.
    eventually(|| !script.items_read.lock().unwrap().is_empty());
    assert_eq!(state(&engine, 1), ItemState::Open, "not read yet");
    release.send(()).unwrap();
    eventually(|| state(&engine, 1) == ItemState::Merged);
    assert_eq!(
        read(&script),
        [(2, None), (1, None)],
        "each stored one once, newest first"
    );
    // The store holds the new state before its change is told: wait for the telling.
    eventually(|| {
        std::iter::from_fn(|| changes.try_recv().ok())
            .flat_map(|commit| commit.changes)
            .any(|change| change.entity == Changed::Item && change.key == key(1).to_string())
    });

    // The next turn's reads are conditional on what the previous one gave.
    block_on(engine.prompt_text(session, "hello".into())).unwrap();
    eventually(|| script.items_read.lock().unwrap().len() == 2);
    assert_eq!(
        read(&script),
        [(1, Some("W/\"v1\"".to_owned())), (2, None)],
        "1 is the newest now"
    );
}

/// The item a session is about is kept in the session, not among its links: it is read again
/// too.
#[test]
fn a_turn_end_reads_the_item_its_session_is_about_again() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_with_fake_agent_for(&dir, &[], &script, None);
    store_items(&script, &engine, 2);
    eventually(|| block_on(engine.item(key(2))).unwrap().is_some());
    let options = StartOptions {
        about: Some(SessionAbout::Item(key(1))),
        ..StartOptions::default()
    };
    let session = block_on(engine.start_session("fake".into(), dir.0.clone(), options)).unwrap();
    block_on(engine.link_items(session, vec![key(2)])).unwrap();
    // 1 first, merged by the agent during the turn; then 2, unchanged.
    script.items.lock().unwrap().push_back(Ok(merged(1, 200, "W/\"v1\"")));
    script.items.lock().unwrap().push_back(Ok(Fetched::Unchanged));

    block_on(engine.prompt_text(session, "merge it".into())).unwrap();

    eventually(|| state(&engine, 1) == ItemState::Merged);
    eventually(|| script.items_read.lock().unwrap().len() == 2);
    assert_eq!(
        read(&script),
        [(1, None), (2, None)],
        "the one it is about first, then the linked one"
    );
}

/// The cap on each connection never leaves out the item a session is about, however old.
#[test]
fn the_item_a_session_is_about_is_read_first_within_the_cap() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_with_fake_agent_for(&dir, &[], &script, None);
    let count = u64::try_from(crate::items::MAX).unwrap() + 1;
    store_items(&script, &engine, count);
    eventually(|| block_on(engine.item(key(count))).unwrap().is_some());
    let options = StartOptions {
        about: Some(SessionAbout::Item(key(1))),
        ..StartOptions::default()
    };
    let session = block_on(engine.start_session("fake".into(), dir.0.clone(), options)).unwrap();
    // 1 is the oldest; the others, newer, fill the cap.
    block_on(engine.link_items(session, (2..=count).map(key).collect())).unwrap();

    block_on(engine.prompt_text(session, "hello".into())).unwrap();

    eventually(|| script.items_read.lock().unwrap().len() == crate::items::MAX);
    let read = read(&script);
    assert_eq!(read[0], (1, None), "the one it is about first");
    assert_eq!(read[1], (count, None), "then the newest");
    assert!(!read.contains(&(2, None)), "the oldest linked one waits");
}

/// Item `number` as a text links to it.
fn link(number: u64) -> String {
    format!("https://example.com/acme/widget/pull/{number}")
}

/// An item the agent says it worked on is read again without being linked; one only the user
/// named, or named in an earlier turn, is not.
#[test]
fn a_turn_end_reads_the_stored_items_its_agent_named_again() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_with_fake_agent_for(&dir, &[], &script, None);
    store_items(&script, &engine, 3);
    eventually(|| block_on(engine.item(key(3))).unwrap().is_some());
    let session = start_session(&engine, &dir).unwrap();
    block_on(engine.link_items(session, vec![key(3)])).unwrap();
    script.items.lock().unwrap().push_back(Ok(Fetched::Unchanged));
    script.items.lock().unwrap().push_back(Ok(merged(1, 200, "W/\"v1\"")));

    // 3 is linked and named: read once. 9 is not stored: not read.
    let said = format!("/echo I merged {}, not {} nor {}", link(1), link(3), link(9));
    block_on(engine.prompt_text(session, said)).unwrap();
    eventually(|| state(&engine, 1) == ItemState::Merged);
    assert_eq!(read(&script), [(3, None), (1, None)]);

    // The agent answers without naming any.
    block_on(engine.prompt_text(session, format!("look at {}", link(2)))).unwrap();
    eventually(|| !script.items_read.lock().unwrap().is_empty());
    // A turn more: the reads of the one before are all in once this one's are.
    block_on(engine.prompt_text(session, format!("/echo {}", link(2)))).unwrap();
    eventually(|| {
        script
            .items_read
            .lock()
            .unwrap()
            .iter()
            .any(|(item, _)| *item == key(2))
    });
    let read = read(&script);
    assert_eq!(read.iter().filter(|(number, _)| *number == 2).count(), 1, "{read:?}");
    assert!(
        !read.iter().any(|(number, _)| *number == 1),
        "an earlier turn's: {read:?}"
    );
}

/// A message listing many items has only its first few read; those not stored or linked already
/// use up none of them.
#[test]
fn the_items_an_agent_named_are_read_again_up_to_a_limit() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_with_fake_agent_for(&dir, &[], &script, None);
    let limit = u64::try_from(crate::items::MENTIONED).unwrap();
    store_items(&script, &engine, limit + 2);
    eventually(|| block_on(engine.item(key(limit + 2))).unwrap().is_some());
    let session = start_session(&engine, &dir).unwrap();
    block_on(engine.link_items(session, vec![key(1)])).unwrap();

    // 99 is not stored, 1 is linked; then one more than the limit.
    let named: Vec<String> = [99, 1].into_iter().chain(2..=limit + 2).map(link).collect();
    block_on(engine.prompt_text(session, format!("/echo {}", named.join(" ")))).unwrap();

    // The linked one is the oldest: read last.
    eventually(|| {
        script
            .items_read
            .lock()
            .unwrap()
            .iter()
            .any(|(item, _)| *item == key(1))
    });
    let read: Vec<u64> = read(&script).into_iter().map(|(number, _)| number).collect();
    assert_eq!(read, (1..=limit + 1).rev().collect::<Vec<_>>());
}

#[test]
fn items_read_again_are_the_stored_ones_newest_first_once_each() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_idle(&dir, &script);
    store_items(&script, &engine, 3);

    block_on(engine.refresh_items(vec![key(1), key(9), key(3), key(1), key(2)])).unwrap();

    assert_eq!(read(&script), [(3, None), (2, None), (1, None)]);
}

/// Items stored as read through `connection`, numbered from `first`, the newest last.
fn store_through(engine: &Engine, connection: &'static str, numbers: std::ops::RangeInclusive<u64>) {
    block_on(engine.spawn(move |shared| {
        Box::pin(async move {
            let ((), _) = shared
                .store(move |store| {
                    store.write(|w| {
                        for number in numbers {
                            let mut item =
                                entry(number, Reason::Author, Timestamp(i64::try_from(number).unwrap())).item;
                            item.connection = connection.into();
                            w.put_item(&item)?;
                        }
                        Ok(())
                    })
                })
                .await?;
            Ok(())
        })
    }))
    .unwrap();
}

/// A connection that cannot be read takes none of the others' turn: [`crate::items::MAX`] is
/// counted per connection, among those read.
#[test]
fn a_connection_not_read_leaves_the_others_their_items_and_each_reads_its_newest_few() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_idle(&dir, &script);
    block_on(engine.sync_once()).unwrap();
    store_through(&engine, "fake", 1..=25);
    store_through(&engine, "gone", 101..=130);

    block_on(engine.refresh_items((1..=25).chain(101..=130).map(key).collect())).unwrap();

    let read: Vec<u64> = read(&script).into_iter().map(|(number, _)| number).collect();
    assert_eq!(read, (6..=25).rev().collect::<Vec<_>>());
}

#[test]
fn a_quota_spent_stops_its_connections_reads_until_it_resets() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_idle(&dir, &script);
    store_items(&script, &engine, 2);
    script
        .items
        .lock()
        .unwrap()
        .push_back(Err(SourceError::RateLimited { reset_at: None }));

    block_on(engine.refresh_items(vec![key(1), key(2)])).unwrap();
    assert_eq!(read(&script), [(2, None)], "the batch stops at the first refusal");

    block_on(engine.refresh_items(vec![key(1), key(2)])).unwrap();
    assert_eq!(read(&script), [], "the connection waits for its quota");
}

#[test]
fn an_item_gone_from_its_source_is_skipped_and_the_others_read() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start_idle(&dir, &script);
    store_items(&script, &engine, 2);
    script.items.lock().unwrap().push_back(Err(SourceError::NotFound));
    script.items.lock().unwrap().push_back(Ok(merged(1, 300, "\"v2\"")));

    block_on(engine.refresh_items(vec![key(1), key(2)])).unwrap();

    assert_eq!(read(&script), [(2, None), (1, None)]);
    assert_eq!(state(&engine, 2), ItemState::Open, "kept as stored");
    assert_eq!(state(&engine, 1), ItemState::Merged);
    let validator = block_on(engine.spawn(move |shared| {
        Box::pin(async move {
            let key: ItemKey = key(1);
            shared.store(move |store| store.read(|r| r.item_validator(&key))).await
        })
    }))
    .unwrap();
    assert_eq!(validator.as_deref(), Some("\"v2\""));
}

/// A session about item 1 with an agent whose turn ended waiting in the background (a follow-up
/// of its own runs `command`, step by step: [`step`]), and what that turn's end read forgotten.
fn waiting_to_follow_up(dir: &TempDir, script: &Arc<Script>, command: &str) -> (Engine, SessionKey) {
    let engine = start_with_fake_agent_for(dir, &["--protocol", "2"], script, None);
    store_items(script, &engine, 1);
    eventually(|| block_on(engine.item(key(1))).unwrap().is_some());
    let options = StartOptions {
        about: Some(SessionAbout::Item(key(1))),
        ..StartOptions::default()
    };
    let session = block_on(engine.start_session("fake".into(), dir.0.clone(), options)).unwrap();
    let prompt = format!("background-follow {} {command}", dir.0.display());
    block_on(engine.prompt_text(session, prompt)).unwrap();
    eventually(|| !script.items_read.lock().unwrap().is_empty());
    assert_eq!(read(script), [(1, None)], "the turn's end");
    (engine, session)
}

/// Lets the follow-up go on to `step`.
fn step(dir: &TempDir, step: &str) {
    std::fs::write(dir.0.join(step), "").unwrap();
}

/// An agent waiting for the checks in the background, then merging on its own, no prompt sent:
/// its items are read again once it is done, once however often it tells idle.
#[test]
fn a_follow_ups_end_reads_the_sessions_items_again() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let (engine, session) = waiting_to_follow_up(&dir, &script, "echo merged");

    step(&dir, "start");
    eventually(|| engine.shared.sessions.follows_up(session));
    assert_eq!(read(&script), [], "it works still");
    script.items.lock().unwrap().push_back(Ok(merged(1, 200, "W/\"v1\"")));
    step(&dir, "run");
    step(&dir, "end");
    eventually(|| state(&engine, 1) == ItemState::Merged);

    // The second idle came before this turn: it read nothing.
    block_on(engine.prompt_text(session, "hello".into())).unwrap();
    eventually(|| script.items_read.lock().unwrap().len() >= 2);
    assert_eq!(read(&script), [(1, None), (1, Some("W/\"v1\"".to_owned()))]);
}

/// An agent crashing in a follow-up never tells idle: what it did before counts all the same.
#[test]
fn an_agent_crashing_in_a_follow_up_has_its_items_read_again() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let (engine, session) = waiting_to_follow_up(&dir, &script, "crash");

    step(&dir, "start");
    eventually(|| engine.shared.sessions.follows_up(session));
    script.items.lock().unwrap().push_back(Ok(merged(1, 200, "W/\"v1\"")));
    step(&dir, "run");
    eventually(|| state(&engine, 1) == ItemState::Merged);
    assert_eq!(read(&script), [(1, None)]);
}
