//! What the user did on an item, kept in the sessions about it (`sql/user/0017.sql`): an entry of
//! their transcripts, the sessions it goes to, and those told the agent since its last prompt.

use std::path::Path;

use gargouille_model::agent::{
    Entry, LinkFound, LinkState, MessageChunk, MessageRole, SessionAbout, SessionId, SessionKey, SessionStatus, Update,
};
use gargouille_model::{ItemEvent, ItemKey, Timestamp, UserAction};

use super::{TempDir, open};
use crate::{Change, Entity, NewSession, Store};

fn change(number: u64) -> ItemKey {
    ItemKey::change("github", "github.com", "acme/widget", number)
}

fn new_session(store: &Store, agent_session: &str, about: Option<ItemKey>) -> SessionKey {
    let id = SessionId(agent_session.into());
    let about = about.map(SessionAbout::Item);
    store
        .write(|w| {
            w.create_session(&NewSession {
                agent: "fake",
                agent_session: &id,
                folder: Path::new("/work/widget"),
                additional_directories: &[],
                about: about.as_ref(),
                agent_title: None,
                system_prompt: None,
                system_prompt_sent: None,
                status: SessionStatus::Open,
                created_at: Timestamp(1),
                updated_at: Timestamp(1),
                starting: false,
            })
        })
        .unwrap()
        .0
}

fn event(number: u64, action: UserAction) -> ItemEvent {
    ItemEvent {
        item: change(number),
        action,
    }
}

fn said(text: &str) -> Update {
    Update::Message(MessageChunk {
        role: MessageRole::Agent,
        id: None,
        text: text.into(),
        replaces: false,
    })
}

#[test]
fn an_item_event_is_an_entry_of_the_transcript_kept_across_a_reopen() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = new_session(&store, "s-1", Some(change(1)));
    store
        .write(|w| {
            w.add_user_message(key, "look at it", Timestamp(2))?;
            w.apply_update(key, &said("done"), Timestamp(3))
        })
        .unwrap();

    let merged = event(
        1,
        UserAction::Merged {
            into: Some("main".into()),
        },
    );
    let ((), commit) = store.write(|w| w.add_item_event(key, &merged, Timestamp(4))).unwrap();

    assert_eq!(
        commit.changes,
        [
            Change {
                entity: Entity::Session,
                key: key.0.to_string(),
                from_seq: None,
            },
            Change {
                entity: Entity::Transcript,
                key: key.0.to_string(),
                from_seq: Some(3),
            },
        ]
    );
    drop(store);
    let store = open(&dir.db());
    let transcript = store.read(|r| r.transcript(key)).unwrap().unwrap();
    let last = transcript.entries.last().unwrap();
    assert_eq!((last.seq, last.at), (3, Timestamp(4)));
    assert_eq!(last.entry, Entry::ItemEvent(merged));
    // Something happened in the session: it is listed as changed then, not as said.
    assert_eq!(transcript.summary.updated_at, Timestamp(4));
    assert_eq!(transcript.summary.last_message_at, Some(Timestamp(3)));
}

#[test]
fn an_item_event_for_a_session_no_longer_stored_is_dropped() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = new_session(&store, "s-1", Some(change(1)));
    store.write(|w| w.delete_session(key).map(drop)).unwrap();

    let ((), commit) = store
        .write(|w| w.add_item_event(key, &event(1, UserAction::Approved), Timestamp(4)))
        .unwrap();

    assert_eq!(commit.changes, []);
}

/// The item's own sessions and those linking it hear of it; one only offered a link, or that
/// dismissed it, does not, nor a session about something else, nor a sub-agent's.
#[test]
fn the_sessions_told_of_an_item_are_those_about_it_and_those_linking_it() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let about = new_session(&store, "s-1", Some(change(1)));
    let linking = new_session(&store, "s-2", None);
    let suggested = new_session(&store, "s-3", None);
    let dismissed = new_session(&store, "s-4", None);
    let elsewhere = new_session(&store, "s-5", Some(change(2)));
    store
        .write(|w| {
            w.link_from_start(linking, &[change(2), change(1)], Timestamp(2))?;
            w.suggest_links(suggested, &[(change(1), LinkFound::Pushed)], Timestamp(2))?;
            w.suggest_links(dismissed, &[(change(1), LinkFound::Pushed)], Timestamp(2))?;
            w.set_link(
                dismissed,
                &change(1),
                LinkState::Dismissed,
                LinkFound::Pushed,
                Timestamp(3),
            )?;
            // About the item and linking it too: told once.
            w.link_from_start(about, &[change(1)], Timestamp(2))
        })
        .unwrap();

    assert_eq!(
        store.read(|r| r.sessions_told_of(&change(1))).unwrap(),
        [about, linking]
    );
    assert_eq!(
        store.read(|r| r.sessions_told_of(&change(2))).unwrap(),
        [linking, elsewhere]
    );
    assert_eq!(store.read(|r| r.sessions_told_of(&change(3))).unwrap(), []);
}

/// The events and when, of what is to tell.
fn to_tell(store: &Store, key: SessionKey) -> Vec<(Timestamp, ItemEvent)> {
    store
        .read(|r| r.item_events_to_tell(key))
        .unwrap()
        .into_iter()
        .map(|untold| (untold.at, untold.event))
        .collect()
}

/// The agent hears of what the user did until a prompt it took told it, once: a prompt's
/// message alone tells nothing (it may never reach the agent), the events marked told do; those
/// after the latest marked stay to tell.
#[test]
fn the_item_events_to_tell_are_those_no_prompt_the_agent_took_told() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = new_session(&store, "s-1", Some(change(1)));
    let approved = event(1, UserAction::Approved);
    let merged = event(1, UserAction::Merged { into: None });
    store
        .write(|w| {
            w.add_item_event(key, &approved, Timestamp(2))?;
            w.add_user_message(key, "fix it", Timestamp(3))
        })
        .unwrap();
    // Not taken yet (or failed): still to tell.
    assert_eq!(to_tell(&store, key), [(Timestamp(2), approved.clone())]);

    let through = store.read(|r| r.item_events_to_tell(key)).unwrap()[0].seq;
    store
        .write(|w| {
            w.apply_update(key, &said("fixed"), Timestamp(4))?;
            w.add_item_event(key, &event(1, UserAction::Commented), Timestamp(5))?;
            w.mark_item_events_told(key, through)?;
            w.add_item_event(key, &merged, Timestamp(6))
        })
        .unwrap();
    assert_eq!(
        to_tell(&store, key),
        [(Timestamp(5), event(1, UserAction::Commented)), (Timestamp(6), merged)]
    );
    let through = store.read(|r| r.item_events_to_tell(key)).unwrap()[1].seq;
    store.write(|w| w.mark_item_events_told(key, through)).unwrap();
    assert_eq!(to_tell(&store, key), []);

    // Another session's events are its own.
    let fresh = new_session(&store, "s-2", Some(change(1)));
    store
        .write(|w| w.add_item_event(fresh, &approved, Timestamp(8)))
        .unwrap();
    assert_eq!(to_tell(&store, fresh), [(Timestamp(8), approved)]);
}

/// The queries an item event runs search an index and sort nothing.
#[test]
fn the_queries_of_an_item_event_search_an_index() {
    let dir = TempDir::new();
    drop(open(&dir.db()));
    let uses = |sql, index| super::sessions::assert_uses(&dir.db(), sql, index);
    uses(crate::sessions::sql::ABOUT, "sessions_about");
    uses(crate::sessions::sql::LINKING, "session_links_item");
    uses(crate::sessions::sql::EVENTS_TO_TELL, "session_entries_untold");
}

/// A database at the migration before keeps its transcripts, and takes item events.
#[test]
fn a_database_at_the_migration_before_keeps_its_entries_and_takes_item_events() {
    let dir = TempDir::new();
    let before = 16;
    {
        let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
        connection.pragma_update(None, "foreign_keys", "ON").unwrap();
        let transaction = connection.transaction().unwrap();
        for migration in &crate::MIGRATIONS[..before] {
            transaction.execute_batch(migration).unwrap();
        }
        transaction
            .pragma_update(None, "user_version", i64::try_from(before).unwrap())
            .unwrap();
        transaction
            .execute_batch(
                "INSERT INTO meta (name, value) VALUES ('revision', '2');
                 INSERT INTO sessions (id, agent, agent_session, folder, created_at, updated_at, status, rev)
                   VALUES (1, 'fake', 's-1', '/work/widget', 1, 1, 'open', 1);
                 INSERT INTO session_entries (session, seq, kind, ref, content, at, updated_at)
                   VALUES (1, 1, 'terminal', 't-1', '{}', 1, 1);
                 INSERT INTO session_terminal_output (session, seq, idx, data) VALUES (1, 1, 0, x'6869');",
            )
            .unwrap();
        transaction.commit().unwrap();
    }

    let store = open(&dir.db());
    let key = SessionKey(1);
    store
        .write(|w| w.add_item_event(key, &event(1, UserAction::Approved), Timestamp(2)))
        .unwrap();

    assert_eq!(store.read(|r| r.terminal_output(key, 1)).unwrap(), Some(b"hi".to_vec()));
    assert_eq!(to_tell(&store, key), [(Timestamp(2), event(1, UserAction::Approved))]);
}

/// A database of the migration before (`sql/user/0018.sql`) counted told the events before a
/// session's latest prompt: they stay told, those after it stay to tell.
#[test]
fn a_database_at_the_migration_before_keeps_what_was_told() {
    let dir = TempDir::new();
    let before = 17;
    {
        let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
        connection.pragma_update(None, "foreign_keys", "ON").unwrap();
        let transaction = connection.transaction().unwrap();
        for migration in &crate::MIGRATIONS[..before] {
            transaction.execute_batch(migration).unwrap();
        }
        transaction
            .pragma_update(None, "user_version", i64::try_from(before).unwrap())
            .unwrap();
        let told = serde_json::to_string(&Entry::ItemEvent(event(1, UserAction::Approved))).unwrap();
        let untold = serde_json::to_string(&Entry::ItemEvent(event(1, UserAction::Closed))).unwrap();
        transaction
            .execute_batch(
                "INSERT INTO meta (name, value) VALUES ('revision', '2');
                 INSERT INTO sessions (id, agent, agent_session, folder, created_at, updated_at, status, rev)
                   VALUES (1, 'fake', 's-1', '/work/widget', 1, 1, 'open', 1),
                          (2, 'fake', 's-2', '/work/widget', 1, 1, 'open', 1);",
            )
            .unwrap();
        // The first: two prompts, an event before each and one after the last. The second: an
        // event before and after a message of the agent's.
        transaction
            .execute(
                "INSERT INTO session_entries (session, seq, kind, role, text, content, at, updated_at)
                 VALUES (1, 1, 'item_event', NULL, NULL, ?1, 1, 1),
                        (1, 2, 'message', 'user', 'fix it', NULL, 2, 2),
                        (1, 3, 'item_event', NULL, NULL, ?1, 3, 3),
                        (1, 4, 'message', 'user', 'thanks', NULL, 4, 4),
                        (1, 5, 'item_event', NULL, NULL, ?2, 5, 5),
                        (2, 1, 'item_event', NULL, NULL, ?1, 1, 1),
                        (2, 2, 'message', 'agent', 'hi', NULL, 2, 2),
                        (2, 3, 'item_event', NULL, NULL, ?2, 3, 3)",
                rusqlite::params![told, untold],
            )
            .unwrap();
        transaction.commit().unwrap();
    }

    let store = open(&dir.db());

    assert_eq!(
        to_tell(&store, SessionKey(1)),
        [(Timestamp(5), event(1, UserAction::Closed))]
    );
    assert_eq!(
        to_tell(&store, SessionKey(2)),
        [
            (Timestamp(1), event(1, UserAction::Approved)),
            (Timestamp(3), event(1, UserAction::Closed))
        ]
    );
    // Only an item event is told or not: any other entry says nothing of it, and cannot.
    let connection = rusqlite::Connection::open(dir.db()).unwrap();
    let message: Option<i64> = connection
        .query_row(
            "SELECT told FROM session_entries WHERE session = 1 AND seq = 2",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(message, None);
    assert!(
        connection
            .execute("UPDATE session_entries SET told = 1 WHERE kind = 'message'", [])
            .is_err()
    );
}
