//! Background work (ACP v2): the latest list per session (not reported apart from empty), a tool
//! call's capabilities, terminals as entries with their output kept apart and bounded (its last
//! bytes), read on demand and never with a window; forgotten with the session's activity; the
//! queries' plans; a database at the fifth migration.

use std::path::{Path, PathBuf};

use gargouille_model::Timestamp;
use gargouille_model::agent::{
    BackgroundWork, Entry, ExitStatus, Patch, SessionId, SessionKey, SessionStatus, Terminal, TerminalCapabilities,
    TerminalSize, TerminalUpdate, ToolCall, ToolCapabilities, ToolContent, ToolStatus, Update, Window,
};

use super::{TempDir, open};
use crate::{Entity, NewSession, Store, TERMINAL_OUTPUT_KEPT};

fn session(store: &Store, agent_session: &str) -> SessionKey {
    let id = SessionId(agent_session.into());
    store
        .write(|w| {
            w.create_session(&NewSession {
                agent: "fake",
                agent_session: &id,
                folder: Path::new("/work/widget"),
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

fn apply(store: &Store, session: SessionKey, updates: &[Update], at: i64) -> Vec<crate::Change> {
    store
        .write(|w| {
            for update in updates {
                w.apply_update(session, update, Timestamp(at))?;
            }
            Ok(())
        })
        .unwrap()
        .1
        .changes
}

fn background(store: &Store, key: SessionKey) -> Option<Vec<BackgroundWork>> {
    store.read(|r| r.session(key)).unwrap().unwrap().background
}

fn entries(store: &Store, key: SessionKey) -> Vec<Entry> {
    store
        .read(|r| r.transcript(key))
        .unwrap()
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.entry)
        .collect()
}

fn output(id: &str, bytes: &[u8]) -> Update {
    Update::TerminalOutput {
        id: id.into(),
        data: bytes.to_vec().into(),
    }
}

/// The terminal entry `id`, and its place.
fn terminal(store: &Store, key: SessionKey, id: &str) -> (i64, Terminal) {
    store
        .read(|r| r.transcript(key))
        .unwrap()
        .unwrap()
        .entries
        .into_iter()
        .find_map(|entry| match entry.entry {
            Entry::Terminal(terminal) if terminal.id == id => Some((entry.seq, terminal)),
            _ => None,
        })
        .unwrap()
}

fn kept(store: &Store, key: SessionKey, seq: i64) -> Vec<u8> {
    store.read(|r| r.terminal_output(key, seq)).unwrap().unwrap()
}

#[test]
fn the_latest_list_is_kept_and_not_reported_is_not_empty() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    assert_eq!(background(&store, key), None);

    let list = vec![
        BackgroundWork::ToolCall("watch".into()),
        BackgroundWork::Terminal("term".into()),
        BackgroundWork::Subagent(SessionId("c-1".into())),
        BackgroundWork::Other {
            kind: "_task".into(),
            raw: r#"{"type":"_task"}"#.into(),
        },
    ];
    let changes = apply(&store, key, &[Update::Background(Some(list.clone()))], 2);
    assert_eq!(background(&store, key), Some(list.clone()));
    // Lists show it: the session's row changed.
    assert!(changes.iter().any(|change| change.entity == Entity::Session));

    // The same again changes nothing.
    assert_eq!(apply(&store, key, &[Update::Background(Some(list))], 3), []);

    apply(&store, key, &[Update::Background(Some(Vec::new()))], 4);
    assert_eq!(background(&store, key), Some(Vec::new()));
    apply(&store, key, &[Update::Background(None)], 5);
    assert_eq!(background(&store, key), None);
    // In the transcript's summary too.
    apply(&store, key, &[Update::Background(Some(Vec::new()))], 6);
    let transcript = store.read(|r| r.transcript(key)).unwrap().unwrap();
    assert_eq!(transcript.summary.background, Some(Vec::new()));
}

#[test]
fn the_entries_the_list_names_are_read_wherever_they_are() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    assert_eq!(store.read(|r| r.background_entries(key)).unwrap(), []);
    let call = |id: &str| {
        Update::ToolCall(ToolCall {
            id: id.into(),
            status: Some(ToolStatus::InProgress),
            ..ToolCall::default()
        })
    };
    let terminal = Update::Terminal(TerminalUpdate {
        id: "term".into(),
        command: Patch::Set("npm run dev".into()),
        ..TerminalUpdate::default()
    });
    // The terminal first, then many entries: no window of the last few holds it.
    let mut updates = vec![terminal, call("watch")];
    updates.extend((0..60).map(|n| call(&format!("other-{n}"))));
    apply(&store, key, &updates, 2);
    let list = vec![
        BackgroundWork::Terminal("term".into()),
        BackgroundWork::ToolCall("watch".into()),
        BackgroundWork::ToolCall("gone".into()),
        BackgroundWork::Subagent(SessionId("c-1".into())),
    ];
    apply(&store, key, &[Update::Background(Some(list))], 3);
    let read = store.read(|r| r.background_entries(key)).unwrap();
    let ids: Vec<(i64, String)> = read
        .iter()
        .map(|entry| match &entry.entry {
            Entry::Terminal(terminal) => (entry.seq, terminal.id.clone()),
            Entry::ToolCall(call) => (entry.seq, call.id.clone()),
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(ids, [(1, "term".to_owned()), (2, "watch".to_owned())]);
    // Not reported: none.
    apply(&store, key, &[Update::Background(None)], 4);
    assert_eq!(store.read(|r| r.background_entries(key)).unwrap(), []);
    assert_eq!(store.read(|r| r.background_entries(SessionKey(99))).unwrap(), []);
}

#[test]
fn a_tool_calls_capabilities_are_patched() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    let capabilities = |store: &Store| match &entries(store, key)[0] {
        Entry::ToolCall(call) => call.capabilities,
        other => panic!("{other:?}"),
    };
    apply(
        &store,
        key,
        &[Update::ToolCall(ToolCall {
            id: "watch".into(),
            status: Some(ToolStatus::InProgress),
            capabilities: Some(ToolCapabilities { cancel: true }),
            ..ToolCall::default()
        })],
        2,
    );
    assert_eq!(capabilities(&store), Some(ToolCapabilities { cancel: true }));
    // Left out: unchanged.
    apply(
        &store,
        key,
        &[Update::ToolCall(ToolCall {
            id: "watch".into(),
            status: Some(ToolStatus::Paused),
            ..ToolCall::default()
        })],
        3,
    );
    assert_eq!(capabilities(&store), Some(ToolCapabilities { cancel: true }));
    // Folded patches, the last one's.
    store
        .write(|w| {
            let cleared = ToolCall {
                id: "watch".into(),
                status: Some(ToolStatus::Cancelled),
                capabilities: Some(ToolCapabilities::default()),
                ..ToolCall::default()
            };
            let content = ToolCall {
                id: "watch".into(),
                content: Some(vec![ToolContent::Terminal("term".into())]),
                ..ToolCall::default()
            };
            w.patch_tool_call(key, &[&cleared, &content], Timestamp(4))
        })
        .unwrap();
    assert_eq!(capabilities(&store), Some(ToolCapabilities::default()));
    let whole = store.read(|r| r.tool_call_content(key, 1)).unwrap().unwrap();
    assert_eq!(whole.content, Some(vec![ToolContent::Terminal("term".into())]));
}

#[test]
fn a_terminal_is_an_entry_patched_its_output_kept_apart() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    apply(
        &store,
        key,
        &[Update::Terminal(TerminalUpdate {
            id: "term".into(),
            command: Patch::Set("npm run dev".into()),
            cwd: Patch::Set("/work/widget".into()),
            size: Patch::Set(TerminalSize { cols: 80, rows: 24 }),
            capabilities: Patch::Set(TerminalCapabilities { cancel: true }),
            ..TerminalUpdate::default()
        })],
        2,
    );
    // Chunks appended in order: a character split between two is whole again.
    let changes = apply(
        &store,
        key,
        &[output("term", b"ready \xe2\x98"), output("term", b"\x95\r\n")],
        3,
    );
    assert!(changes.iter().any(|change| change.entity == Entity::Transcript));
    let (seq, stored) = terminal(&store, key, "term");
    assert_eq!(
        stored,
        Terminal {
            id: "term".into(),
            command: Some("npm run dev".into()),
            cwd: Some(PathBuf::from("/work/widget")),
            size: Some(TerminalSize { cols: 80, rows: 24 }),
            exit: None,
            capabilities: TerminalCapabilities { cancel: true },
            output_bytes: 11,
            output_dropped: 0,
        }
    );
    assert_eq!(kept(&store, key, seq), "ready ☕\r\n".as_bytes());

    // Exited, no longer stoppable; its output stays.
    apply(
        &store,
        key,
        &[Update::Terminal(TerminalUpdate {
            id: "term".into(),
            exit: Patch::Set(ExitStatus {
                code: None,
                signal: Some("SIGTERM".into()),
            }),
            capabilities: Patch::Cleared,
            command: Patch::Cleared,
            ..TerminalUpdate::default()
        })],
        4,
    );
    let (_, stored) = terminal(&store, key, "term");
    assert_eq!(stored.exit.unwrap().signal.as_deref(), Some("SIGTERM"));
    assert_eq!(stored.capabilities, TerminalCapabilities::default());
    assert_eq!(stored.command, None);
    assert_eq!(kept(&store, key, seq), "ready ☕\r\n".as_bytes());

    // A snapshot replaces the output; cleared, it is empty.
    apply(
        &store,
        key,
        &[Update::Terminal(TerminalUpdate {
            id: "term".into(),
            output: Patch::Set(b"again\n".to_vec().into()),
            ..TerminalUpdate::default()
        })],
        5,
    );
    assert_eq!(kept(&store, key, seq), b"again\n");
    assert_eq!(terminal(&store, key, "term").1.output_bytes, 6);
    apply(
        &store,
        key,
        &[Update::Terminal(TerminalUpdate {
            id: "term".into(),
            output: Patch::Cleared,
            ..TerminalUpdate::default()
        })],
        6,
    );
    assert_eq!(kept(&store, key, seq), b"");

    // A terminal first seen by its output is created.
    apply(&store, key, &[output("other", b"hi")], 7);
    let (other, stored) = terminal(&store, key, "other");
    assert_eq!(stored.command, None);
    assert_eq!(kept(&store, key, other), b"hi");
    // No such terminal.
    assert_eq!(store.read(|r| r.terminal_output(key, 99)).unwrap(), None);
}

#[test]
fn a_large_output_keeps_only_its_last_bytes() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    let all: Vec<u8> = (0..(TERMINAL_OUTPUT_KEPT * 4))
        .map(|at| u8::try_from(at % 251).unwrap())
        .collect();
    // Batches of 64 KiB, each written as the writer folds them.
    for (at, batch) in all.chunks(64 * 1024).enumerate() {
        let pieces: Vec<&[u8]> = batch.chunks(4096).collect();
        store
            .write(|w| w.append_terminal_output(key, "build", 0, &pieces, Timestamp(2 + i64::try_from(at).unwrap())))
            .unwrap();
    }
    let (seq, stored) = terminal(&store, key, "build");
    assert_eq!(stored.output_bytes, TERMINAL_OUTPUT_KEPT as u64);
    assert_eq!(stored.output_dropped, (all.len() - TERMINAL_OUTPUT_KEPT) as u64);
    assert_eq!(kept(&store, key, seq), &all[all.len() - TERMINAL_OUTPUT_KEPT..]);

    // One chunk larger than what is kept, then a small one: still the last bytes, exactly.
    let large: Vec<u8> = (0..(TERMINAL_OUTPUT_KEPT + 1000))
        .map(|at| u8::try_from(at % 13).unwrap())
        .collect();
    apply(&store, key, &[output("build", &large), output("build", b"end")], 20);
    let mut expected = large.clone();
    expected.extend_from_slice(b"end");
    let (_, stored) = terminal(&store, key, "build");
    assert_eq!(
        kept(&store, key, seq),
        &expected[expected.len() - TERMINAL_OUTPUT_KEPT..]
    );
    assert_eq!(
        stored.output_dropped,
        (all.len() + expected.len() - 2 * TERMINAL_OUTPUT_KEPT) as u64 + TERMINAL_OUTPUT_KEPT as u64
    );
    // Its rows stay few: what is dropped is deleted.
    let rows: i64 = rusqlite::Connection::open(dir.db())
        .unwrap()
        .query_row("SELECT count(*) FROM session_terminal_output", [], |row| row.get(0))
        .unwrap();
    assert!(rows <= 3, "{rows} rows");

    // A window reads the terminal without its output.
    let window = store
        .read(|r| r.transcript_window(key, Window::Last(10)))
        .unwrap()
        .unwrap();
    assert!(
        matches!(&window.entries[0].entry, Entry::Terminal(terminal) if terminal.output_bytes == TERMINAL_OUTPUT_KEPT as u64)
    );
}

fn rows(dir: &TempDir) -> i64 {
    rusqlite::Connection::open(dir.db())
        .unwrap()
        .query_row("SELECT count(*) FROM session_terminal_output", [], |row| row.get(0))
        .unwrap()
}

/// Bytes after a gap (some already dropped by the caller) are never stitched after older ones:
/// what was kept goes, counted dropped, even when all of it would fit.
#[test]
fn output_after_a_gap_replaces_what_was_kept() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    apply(&store, key, &[output("t", b"old "), output("t", b"bytes")], 2);
    store
        .write(|w| w.append_terminal_output(key, "t", 10, &[b"new", b"!"], Timestamp(3)))
        .unwrap();
    let (seq, stored) = terminal(&store, key, "t");
    assert_eq!(kept(&store, key, seq), b"new!");
    assert_eq!(stored.output_bytes, 4);
    assert_eq!(stored.output_dropped, 9 + 10);
    assert_eq!(rows(&dir), 1);
}

/// New bytes as many as are kept, or more, replace all that was: its tail kept, one row.
#[test]
fn output_as_large_as_what_is_kept_replaces_it_all() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    apply(&store, key, &[output("t", b"one"), output("t", b"two")], 2);
    let large: Vec<u8> = (0..(TERMINAL_OUTPUT_KEPT + 7))
        .map(|at| u8::try_from(at % 13).unwrap())
        .collect();
    let (head, tail) = large.split_at(5);
    store
        .write(|w| w.append_terminal_output(key, "t", 0, &[head, tail], Timestamp(3)))
        .unwrap();
    let (seq, stored) = terminal(&store, key, "t");
    assert_eq!(kept(&store, key, seq), &large[7..]);
    assert_eq!(stored.output_bytes, TERMINAL_OUTPUT_KEPT as u64);
    assert_eq!(stored.output_dropped, 6 + 7);
    assert_eq!(rows(&dir), 1);
}

#[test]
fn background_work_is_forgotten_with_the_sessions_activity() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let key = session(&store, "s-1");
    let child = store
        .write(|w| {
            w.announce_subagent(
                key,
                &gargouille_model::agent::SubagentUpdate {
                    child: SessionId("c-1".into()),
                    title: Patch::Unchanged,
                    description: Patch::Unchanged,
                    cwd: Patch::Unchanged,
                    additional_directories: Patch::Unchanged,
                    capabilities: Patch::Unchanged,
                    state: Patch::Unchanged,
                    background: None,
                },
                Timestamp(2),
            )
        })
        .unwrap()
        .0
        .unwrap();
    let listed = Update::Background(Some(vec![BackgroundWork::Terminal("t".into())]));
    apply(&store, key, std::slice::from_ref(&listed), 3);
    apply(&store, child, &[listed], 3);

    // Resumed, detached or closed: not known any more, the tree's.
    store.write(|w| w.forget_subagent_activity(key)).unwrap();
    assert_eq!(background(&store, key), None);
    assert_eq!(background(&store, child), None);

    apply(&store, key, &[Update::Background(Some(Vec::new()))], 4);
    store.write(|w| w.detach_open_sessions(Timestamp(5))).unwrap();
    assert_eq!(background(&store, key), None);
}

#[test]
fn terminal_queries_search_their_indexes_and_windows_never_read_output() {
    let dir = TempDir::new();
    drop(open(&dir.db()));
    let db = dir.db();
    for sql in [
        crate::sessions::sql::TERMINAL_OUTPUT,
        crate::sessions::sql::TERMINAL_OUTPUT_ROWS,
        crate::sessions::sql::TERMINAL_OUTPUT_NEXT,
    ] {
        super::sessions::assert_uses(&db, sql, "sqlite_autoindex_session_terminal_output_1");
    }
    for window in [
        crate::sessions::sql::ENTRIES,
        crate::sessions::sql::ENTRIES_LAST,
        crate::sessions::sql::ENTRIES_BEFORE,
        crate::sessions::sql::ENTRIES_FROM,
    ] {
        let steps = super::sessions::plan(&db, window);
        assert!(
            !steps.iter().any(|step| step.contains("session_terminal_output")),
            "{steps:?}"
        );
    }
    // Deleting an entry finds its output by its key (the foreign key's cascade).
    let steps = super::sessions::plan(
        &db,
        "SELECT 1 FROM session_terminal_output WHERE session = ?1 AND seq = ?2",
    );
    assert!(
        steps
            .iter()
            .any(|step| step.contains("sqlite_autoindex_session_terminal_output_1")),
        "{steps:?}"
    );
}

#[test]
fn a_database_at_the_fifth_migration_gains_terminals_and_keeps_its_transcripts() {
    let dir = TempDir::new();
    {
        let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
        connection.pragma_update(None, "foreign_keys", "ON").unwrap();
        let transaction = connection.transaction().unwrap();
        for migration in &crate::MIGRATIONS[..5] {
            transaction.execute_batch(migration).unwrap();
        }
        transaction.pragma_update(None, "user_version", 5).unwrap();
        transaction
            .execute_batch(
                "INSERT INTO meta (name, value) VALUES ('revision', '2');
                 INSERT INTO sessions (id, agent, agent_session, folder, created_at, updated_at, status, rev)
                   VALUES (1, 'fake', 's-1', '/work/widget', 1, 1, 'open', 1);
                 INSERT INTO sessions (id, agent, agent_session, folder, created_at, updated_at, status, rev, parent, subagent_cancel)
                   VALUES (2, 'fake', 'c-1', '/work/widget', 1, 1, 'open', 1, 1, 0);
                 INSERT INTO session_entries (session, seq, kind, role, text, at, updated_at)
                   VALUES (1, 1, 'message', 'user', 'look', 1, 1);
                 INSERT INTO session_entries (session, seq, kind, ref, content, at, updated_at)
                   VALUES (1, 2, 'tool_call', 'call-1', '{\"tool_call\":{\"id\":\"call-1\",\"title\":null,\"kind\":null,\"status\":null,\"content\":null,\"locations\":null,\"raw_input\":null}}', 1, 1);
                 INSERT INTO session_entries (session, seq, kind, ref, content, at, updated_at)
                   VALUES (1, 3, 'session_message', 'm', '{\"session_message\":{\"id\":\"m\",\"sender\":null,\"recipient\":null,\"sender_message\":null,\"recipient_message\":null,\"content\":[]}}', 1, 1);
                 INSERT INTO session_tool_bodies (session, seq, raw_input) VALUES (1, 2, '{}');
                 INSERT INTO prompt_payloads (id, hash, data) VALUES (1, zeroblob(32), x'89');
                 INSERT INTO session_prompt_blocks (session, seq, idx, kind, mime_type, payload, bytes)
                   VALUES (1, 1, 0, 'image', 'image/png', 1, 1);",
            )
            .unwrap();
        transaction.commit().unwrap();
    }

    let store = open(&dir.db());
    let key = SessionKey(1);
    let transcript = store.read(|r| r.transcript(key)).unwrap().unwrap();
    assert_eq!(transcript.entries.len(), 3);
    assert_eq!(transcript.summary.background, None);
    assert_eq!(
        store
            .read(|r| r.subagents(key))
            .unwrap()
            .iter()
            .map(|child| child.key)
            .collect::<Vec<_>>(),
        [SessionKey(2)]
    );
    // A tool call's body and a prompt's block still name their entry.
    assert_eq!(
        store
            .read(|r| r.tool_call_content(key, 2))
            .unwrap()
            .unwrap()
            .raw_input
            .as_deref(),
        Some("{}")
    );
    assert!(store.read(|r| r.prompt_content(key, 1, 0)).unwrap().is_some());
    // Terminals and lists are stored.
    apply(
        &store,
        key,
        &[
            output("term", b"hi"),
            Update::Background(Some(vec![BackgroundWork::Terminal("term".into())])),
        ],
        2,
    );
    let (seq, _) = terminal(&store, key, "term");
    assert_eq!(seq, 4);
    assert_eq!(kept(&store, key, seq), b"hi");
    // The foreign keys hold, and are on again: the output goes with its session.
    assert!(store.write(|w| w.delete_session(key)).unwrap().0);
    let rows: i64 = rusqlite::Connection::open(dir.db())
        .unwrap()
        .query_row("SELECT count(*) FROM session_terminal_output", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 0);
    assert_eq!(store.read(|r| r.tool_call_content(key, 2)).unwrap(), None);
}
