//! Sessions working in git: their worktree, and the pull or merge requests linked to them or
//! offered for linking.

use std::path::{Path, PathBuf};

use gargouille_model::agent::{
    LinkFound, LinkState, MessageChunk, MessageRole, SessionId, SessionKey, SessionStatus, Update, Worktree,
};
use gargouille_model::{ItemKey, Timestamp};

use super::{TempDir, open};
use crate::{Change, Entity, NewSession, Store};

fn new_session(store: &Store, agent_session: &str) -> SessionKey {
    let id = SessionId(agent_session.into());
    store
        .write(|w| {
            w.create_session(&NewSession {
                agent: "fake",
                agent_session: &id,
                folder: Path::new("/data/worktrees/1"),
                additional_directories: &[],
                about: None,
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

fn worktree() -> Worktree {
    Worktree {
        path: PathBuf::from("/data/worktrees/1"),
        clone: PathBuf::from("/work/widget"),
        branch: Some("gargouille/1".into()),
        created: true,
        connection: "github".into(),
        repository: "acme/widget".into(),
    }
}

fn change(number: u64) -> ItemKey {
    ItemKey::change("github", "github.com", "acme/widget", number)
}

fn session_changed(key: SessionKey) -> Change {
    Change {
        entity: Entity::Session,
        key: key.0.to_string(),
        from_seq: None,
    }
}

#[test]
fn a_sessions_worktree_is_stored_with_it_and_goes_with_it() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = new_session(&store, "s-1");
    let other = new_session(&store, "s-2");

    let ((), commit) = store.write(|w| w.set_session_worktree(key, &worktree())).unwrap();
    assert_eq!(commit.changes, [session_changed(key)]);
    let clone_itself = Worktree {
        path: PathBuf::from("/work/widget"),
        branch: None,
        created: false,
        ..worktree()
    };
    store.write(|w| w.set_session_worktree(other, &clone_itself)).unwrap();

    assert_eq!(store.read(|r| r.session_worktree(key)).unwrap(), Some(worktree()));
    assert_eq!(store.read(|r| r.session_worktree(other)).unwrap(), Some(clone_itself));
    // Reopened: user data.
    drop(store);
    let store = open(&dir.db());
    assert_eq!(store.read(|r| r.session_worktree(key)).unwrap(), Some(worktree()));
    store.write(|w| w.delete_session(key)).unwrap();
    assert_eq!(store.read(|r| r.session_worktree(key)).unwrap(), None);
}

/// A worktree Gargouille created is never the clone itself: it would be removed with its session.
#[test]
fn a_created_worktree_that_is_the_clone_is_refused() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = new_session(&store, "s-1");
    let wrong = Worktree {
        path: PathBuf::from("/work/widget"),
        ..worktree()
    };
    assert!(store.write(|w| w.set_session_worktree(key, &wrong)).is_err());
    assert_eq!(store.read(|r| r.session_worktree(key)).unwrap(), None);
}

/// Suggestions are stored and published once: one already offered, linked or dismissed is not
/// offered again. The user links or dismisses; nothing is linked otherwise.
#[test]
fn links_are_suggested_once_then_linked_or_dismissed_by_the_user() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = new_session(&store, "s-1");

    let (new, commit) = store
        .write(|w| {
            w.suggest_links(
                key,
                &[(change(1), LinkFound::ToolCall), (change(2), LinkFound::Pushed)],
                Timestamp(10),
            )
        })
        .unwrap();
    assert_eq!(new, [change(1), change(2)]);
    assert_eq!(commit.changes, [session_changed(key)]);
    let links = store.read(|r| r.session_links(key)).unwrap();
    assert_eq!(
        links
            .iter()
            .map(|link| (link.item.clone(), link.state, link.found, link.at))
            .collect::<Vec<_>>(),
        [
            (change(1), LinkState::Suggested, LinkFound::ToolCall, Timestamp(10)),
            (change(2), LinkState::Suggested, LinkFound::Pushed, Timestamp(10)),
        ]
    );

    assert!(
        store
            .write(|w| w.set_link(key, &change(1), LinkState::Linked, LinkFound::User, Timestamp(20)))
            .unwrap()
            .0
    );
    store
        .write(|w| w.set_link(key, &change(2), LinkState::Dismissed, LinkFound::User, Timestamp(20)))
        .unwrap();
    // Found again by a later turn: neither offered again nor changed.
    let (new, commit) = store
        .write(|w| {
            w.suggest_links(
                key,
                &[(change(1), LinkFound::Pushed), (change(2), LinkFound::ToolCall)],
                Timestamp(30),
            )
        })
        .unwrap();
    assert_eq!(new, Vec::<ItemKey>::new());
    assert_eq!(commit.changes, Vec::new());
    // The user links what was never suggested: theirs.
    store
        .write(|w| w.set_link(key, &change(3), LinkState::Linked, LinkFound::User, Timestamp(40)))
        .unwrap();

    let links = store.read(|r| r.session_links(key)).unwrap();
    assert_eq!(
        links
            .iter()
            .map(|link| (link.item.clone(), link.state, link.found))
            .collect::<Vec<_>>(),
        [
            (change(1), LinkState::Linked, LinkFound::ToolCall),
            (change(2), LinkState::Dismissed, LinkFound::Pushed),
            (change(3), LinkState::Linked, LinkFound::User),
        ]
    );
    // No session: nothing stored.
    assert!(
        !store
            .write(|w| w.set_link(
                SessionKey(99),
                &change(1),
                LinkState::Linked,
                LinkFound::User,
                Timestamp(1)
            ))
            .unwrap()
            .0
    );
    store.write(|w| w.delete_session(key)).unwrap();
    assert_eq!(store.read(|r| r.session_links(key)).unwrap(), Vec::new());
}

/// A turn is what came after the user's last prompt: found without reading the transcript.
#[test]
fn the_last_prompt_of_a_session_is_found() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = new_session(&store, "s-1");
    assert_eq!(store.read(|r| r.last_user_message(key)).unwrap(), None);
    let said = |text: &str| {
        Update::Message(MessageChunk {
            role: MessageRole::Agent,
            id: None,
            text: text.into(),
            replaces: false,
        })
    };
    store
        .write(|w| {
            w.add_user_message(key, "first", Timestamp(1))?;
            w.apply_update(key, &said("one"), Timestamp(2))?;
            w.add_user_message(key, "second", Timestamp(3))?;
            w.apply_update(key, &said("two"), Timestamp(4))
        })
        .unwrap();
    assert_eq!(store.read(|r| r.last_user_message(key)).unwrap(), Some(3));
}

/// The queries a turn's end runs search an index and sort nothing.
#[test]
fn the_queries_of_a_turns_end_search_an_index() {
    let dir = TempDir::new();
    drop(open(&dir.db()));
    let connection = rusqlite::Connection::open(dir.db()).unwrap();
    for (query, index) in [
        (
            "SELECT seq FROM session_entries WHERE session = 1 AND kind = 'message' AND role = 'user' ORDER BY seq DESC LIMIT 1",
            "session_entries_kind",
        ),
        (
            "SELECT item, state, found, at FROM session_links WHERE session = 1 ORDER BY item",
            "PRIMARY KEY",
        ),
    ] {
        let plan: Vec<String> = connection
            .prepare(&format!("EXPLAIN QUERY PLAN {query}"))
            .unwrap()
            .query_map([], |row| row.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        let plan = plan.join("; ");
        assert!(plan.contains(index) && !plan.contains("TEMP B-TREE"), "{query}: {plan}");
    }
}

/// A database at the sixth migration (background work) gains worktrees and links, its sessions,
/// their background lists and their terminals kept.
#[test]
fn a_database_at_the_sixth_migration_gains_worktrees_and_links() {
    let dir = TempDir::new();
    {
        let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
        connection.pragma_update(None, "foreign_keys", "ON").unwrap();
        let transaction = connection.transaction().unwrap();
        for migration in &crate::MIGRATIONS[..6] {
            transaction.execute_batch(migration).unwrap();
        }
        transaction.pragma_update(None, "user_version", 6).unwrap();
        transaction
            .execute_batch(
                "INSERT INTO meta (name, value) VALUES ('revision', '2');
                 INSERT INTO sessions (id, agent, agent_session, folder, created_at, updated_at, status, rev, background)
                   VALUES (1, 'fake', 's-1', '/data/worktrees/1', 1, 1, 'open', 1, '[]');
                 INSERT INTO session_entries (session, seq, kind, ref, content, at, updated_at)
                   VALUES (1, 1, 'terminal', 't-1', '{}', 1, 1);
                 INSERT INTO session_terminal_output (session, seq, idx, data) VALUES (1, 1, 0, x'6869');",
            )
            .unwrap();
        transaction.commit().unwrap();
    }

    let store = open(&dir.db());
    let key = SessionKey(1);
    let summary = store.read(|r| r.session(key)).unwrap().unwrap();
    assert_eq!(summary.background, Some(Vec::new()));
    let connection = rusqlite::Connection::open(dir.db()).unwrap();
    let kept: (String, Vec<u8>) = connection
        .query_row(
            "SELECT e.kind, o.data FROM session_entries e JOIN session_terminal_output o USING (session, seq)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, ("terminal".to_owned(), b"hi".to_vec()));
    let version: i64 = connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .unwrap();
    assert_eq!(
        version,
        i64::try_from(crate::MIGRATIONS.len()).unwrap(),
        "up to the latest"
    );
    drop(connection);
    store.write(|w| w.set_session_worktree(key, &worktree())).unwrap();
    assert_eq!(store.read(|r| r.session_worktree(key)).unwrap(), Some(worktree()));
}
