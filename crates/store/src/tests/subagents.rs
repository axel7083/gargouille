//! Sub-agents' sessions: created by their parent's announcement and patched by the next ones,
//! never another tree's; listed apart from the sessions; deleted with their parent; their status
//! their root's, their activity forgotten; messages between sessions; the queries' plans; a
//! database at the fourth migration.

use std::path::{Path, PathBuf};

use gargouille_model::Timestamp;
use gargouille_model::agent::{
    Cost, Entry, MessageChunk, MessageRole, Patch, PermissionRequest, Plan, PlanEntry, PlanPriority, PlanStatus,
    SessionContent, SessionId, SessionKey, SessionMessage, SessionStatus, SessionSummary, Subagent,
    SubagentCapabilities, SubagentState, SubagentStop, SubagentUpdate, ToolCall, Update, Window,
};

use super::{TempDir, open};
use crate::{Entity, NewSession, Store};

fn root(store: &Store, agent_session: &str) -> SessionKey {
    let id = SessionId(agent_session.into());
    let directories = [PathBuf::from("/work/docs")];
    store
        .write(|w| {
            w.create_session(&NewSession {
                agent: "fake",
                agent_session: &id,
                folder: Path::new("/work/widget"),
                additional_directories: &directories,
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

fn told(child: &str) -> SubagentUpdate {
    SubagentUpdate {
        child: SessionId(child.into()),
        title: Patch::Unchanged,
        description: Patch::Unchanged,
        cwd: Patch::Unchanged,
        additional_directories: Patch::Unchanged,
        capabilities: Patch::Unchanged,
        state: Patch::Unchanged,
        background: None,
    }
}

fn announce(store: &Store, parent: SessionKey, update: &SubagentUpdate, at: i64) -> Option<SessionKey> {
    store
        .write(|w| w.announce_subagent(parent, update, Timestamp(at)))
        .unwrap()
        .0
}

fn summary(store: &Store, key: SessionKey) -> SessionSummary {
    store.read(|r| r.session(key)).unwrap().unwrap()
}

fn subagent(store: &Store, key: SessionKey) -> Subagent {
    summary(store, key).subagent.unwrap()
}

fn apply(store: &Store, session: SessionKey, updates: &[Update], at: i64) {
    store
        .write(|w| {
            for update in updates {
                w.apply_update(session, update, Timestamp(at))?;
            }
            Ok(())
        })
        .unwrap();
}

fn keys(sessions: &[SessionSummary]) -> Vec<SessionKey> {
    sessions.iter().map(|session| session.key).collect()
}

#[test]
fn a_child_is_created_by_its_first_announcement_and_patched_by_the_next() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");

    let child = announce(
        &store,
        parent,
        &SubagentUpdate {
            title: Patch::Set("Test investigator".into()),
            description: Patch::Set("Investigates.".into()),
            capabilities: Patch::Set(SubagentCapabilities { cancel: true }),
            state: Patch::Set(SubagentState::Running),
            ..told("c-1")
        },
        2,
    )
    .unwrap();

    let stored = summary(&store, child);
    assert_eq!(stored.parent, Some(parent));
    assert_eq!(stored.agent, "fake");
    assert_eq!(stored.agent_session, SessionId("c-1".into()));
    assert_eq!(stored.status, SessionStatus::Open);
    // Its folder and directories: its parent's, never told.
    assert_eq!(stored.folder, PathBuf::from("/work/widget"));
    assert_eq!(stored.additional_directories, [PathBuf::from("/work/docs")]);
    assert_eq!(stored.shown_title(), Some("Test investigator"));
    assert_eq!(
        stored.subagent,
        Some(Subagent {
            title: Some("Test investigator".into()),
            description: Some("Investigates.".into()),
            capabilities: SubagentCapabilities { cancel: true },
            state: Some(SubagentState::Running),
        })
    );

    // Patches, through the parent's updates: absent unchanged, cleared forgotten, capabilities
    // and state replaced whole.
    apply(
        &store,
        parent,
        &[Update::Subagent(SubagentUpdate {
            title: Patch::Cleared,
            capabilities: Patch::Set(SubagentCapabilities { cancel: false }),
            state: Patch::Set(SubagentState::Idle {
                stop_reason: Some(SubagentStop::Error {
                    code: Some(-32000),
                    message: Some("Authentication required".into()),
                }),
            }),
            ..told("c-1")
        })],
        3,
    );
    assert_eq!(
        subagent(&store, child),
        Subagent {
            title: None,
            description: Some("Investigates.".into()),
            capabilities: SubagentCapabilities { cancel: false },
            state: Some(SubagentState::Idle {
                stop_reason: Some(SubagentStop::Error {
                    code: Some(-32000),
                    message: Some("Authentication required".into()),
                }),
            }),
        }
    );
    assert_eq!(summary(&store, child).updated_at, Timestamp(3));
    apply(
        &store,
        parent,
        &[Update::Subagent(SubagentUpdate {
            capabilities: Patch::Cleared,
            state: Patch::Cleared,
            ..told("c-1")
        })],
        4,
    );
    assert_eq!(subagent(&store, child).state, None);
    // The same child again: the same session.
    assert_eq!(announce(&store, parent, &told("c-1"), 5), Some(child));
}

/// A patch telling what is already stored changes nothing: no revision, no change published,
/// whatever it repeats (cleared fields, inherited folder and directories included).
#[test]
fn a_patch_repeating_what_is_stored_changes_nothing() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let rev = |key: SessionKey| -> i64 {
        rusqlite::Connection::open(dir.db())
            .unwrap()
            .query_row("SELECT rev FROM sessions WHERE id = ?1", [key.0], |row| row.get(0))
            .unwrap()
    };
    let patches = [
        SubagentUpdate {
            title: Patch::Set("Test investigator".into()),
            description: Patch::Cleared,
            cwd: Patch::Set(PathBuf::from("/work/child")),
            additional_directories: Patch::Set(vec![PathBuf::from("/work/more")]),
            capabilities: Patch::Set(SubagentCapabilities { cancel: true }),
            state: Patch::Set(SubagentState::Running),
            ..told("c-1")
        },
        SubagentUpdate {
            title: Patch::Cleared,
            cwd: Patch::Cleared,
            additional_directories: Patch::Cleared,
            capabilities: Patch::Cleared,
            state: Patch::Cleared,
            ..told("c-1")
        },
    ];
    let child = announce(&store, parent, &told("c-1"), 2).unwrap();

    for (at, patch) in (3..).zip(&patches) {
        let ((), first) = store
            .write(|w| w.apply_update(parent, &Update::Subagent(patch.clone()), Timestamp(at)))
            .unwrap();
        assert!(first.changes.iter().any(|change| change.entity == Entity::Session));
        let (before, stored) = (rev(child), summary(&store, child));

        let ((), again) = store
            .write(|w| w.apply_update(parent, &Update::Subagent(patch.clone()), Timestamp(at + 10)))
            .unwrap();

        assert!(again.changes.is_empty(), "{patch:?}: {:?}", again.changes);
        assert_eq!(rev(child), before);
        assert_eq!(summary(&store, child), stored);
    }
}

#[test]
fn a_child_never_changes_parents_nor_takes_another_session() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let (first, second) = (root(&store, "s-1"), root(&store, "s-2"));
    let child = announce(&store, first, &told("c-1"), 2).unwrap();

    // Another parent, then a session of its own, then the parent itself: refused, unchanged.
    let stolen = SubagentUpdate {
        title: Patch::Set("Stolen".into()),
        ..told("c-1")
    };
    assert_eq!(announce(&store, second, &stolen, 3), None);
    apply(&store, second, &[Update::Subagent(stolen)], 3);
    assert_eq!(subagent(&store, child).title, None);
    assert_eq!(summary(&store, child).parent, Some(first));
    for claimed in ["s-2", "s-1"] {
        let claim = SubagentUpdate {
            title: Patch::Set("Claimed".into()),
            ..told(claimed)
        };
        assert_eq!(announce(&store, first, &claim, 4), None);
        apply(&store, first, &[Update::Subagent(claim)], 4);
    }
    assert_eq!(summary(&store, second).parent, None);
    assert_eq!(summary(&store, second).subagent, None);
    // Nor a parent that is not stored.
    assert_eq!(announce(&store, SessionKey(i64::MAX), &told("c-2"), 5), None);
}

#[test]
fn lists_show_sessions_without_a_parent_and_a_session_lists_its_children() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let child = announce(&store, parent, &told("c-1"), 5).unwrap();
    let other = announce(&store, parent, &told("c-2"), 6).unwrap();
    let grandchild = announce(&store, child, &told("g-1"), 7).unwrap();
    let alone = root(&store, "s-2");

    let sessions = store.read(|r| r.sessions()).unwrap();
    assert_eq!(keys(&sessions), [alone, parent]);
    assert_eq!(keys(&store.read(|r| r.subagents(parent)).unwrap()), [child, other]);
    assert_eq!(keys(&store.read(|r| r.subagents(child)).unwrap()), [grandchild]);
    assert_eq!(store.read(|r| r.subagents(grandchild)).unwrap(), []);
    for key in [parent, child, other, grandchild] {
        assert_eq!(store.read(|r| r.session_root(key)).unwrap(), Some(parent));
    }
    assert_eq!(store.read(|r| r.session_root(SessionKey(i64::MAX))).unwrap(), None);
}

#[test]
fn a_child_has_its_own_transcript_usage_and_commands_never_added_to_its_parents() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let child = announce(&store, parent, &told("c-1"), 2).unwrap();
    let usage = |amount| Update::Usage {
        used: 1_000,
        size: 200_000,
        cost: Patch::Set(Cost {
            amount,
            currency: "USD".into(),
        }),
    };
    apply(&store, parent, &[usage(1.20)], 3);
    apply(
        &store,
        child,
        &[
            Update::Message(MessageChunk {
                role: MessageRole::Agent,
                id: Some("m-1".into()),
                text: "Looking".into(),
                replaces: false,
            }),
            Update::ToolCall(ToolCall {
                id: "call-1".into(),
                title: Some("Run the tests".into()),
                ..ToolCall::default()
            }),
            usage(0.30),
        ],
        3,
    );

    let cost = |key| {
        store
            .read(|r| r.transcript(key))
            .unwrap()
            .unwrap()
            .usage
            .unwrap()
            .cost
            .unwrap()
            .amount
    };
    assert!((cost(parent) - 1.20).abs() < f64::EPSILON);
    assert!((cost(child) - 0.30).abs() < f64::EPSILON);
    let window = store
        .read(|r| r.transcript_window(child, Window::Last(1)))
        .unwrap()
        .unwrap();
    assert!(
        matches!(&window.entries[..], [entry] if matches!(&entry.entry, Entry::ToolCall(call) if call.id == "call-1"))
    );
    assert_eq!(store.read(|r| r.transcript(parent)).unwrap().unwrap().entries, []);
}

#[test]
fn a_question_of_a_child_is_its_trees_the_root_unread_too() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let child = announce(&store, parent, &told("c-1"), 2).unwrap();
    let grandchild = announce(&store, child, &told("g-1"), 2).unwrap();
    apply(
        &store,
        grandchild,
        &[Update::PermissionRequested(PermissionRequest {
            id: gargouille_model::agent::RequestId(1),
            session: SessionId("g-1".into()),
            tool_call: Some(ToolCall {
                id: "edit-1".into(),
                ..ToolCall::default()
            }),
            options: Vec::new(),
            title: None,
            description: None,
            command: None,
        })],
        3,
    );
    for key in [parent, child, grandchild] {
        assert!(summary(&store, key).unread, "{key}");
    }
}

#[test]
fn a_session_goes_with_its_sub_agents_and_their_transcripts() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let child = announce(&store, parent, &told("c-1"), 2).unwrap();
    let grandchild = announce(&store, child, &told("g-1"), 2).unwrap();
    apply(
        &store,
        grandchild,
        &[Update::Message(MessageChunk {
            role: MessageRole::Agent,
            id: None,
            text: "Deep".into(),
            replaces: false,
        })],
        3,
    );

    let (deleted, commit) = store.write(|w| w.delete_session(parent)).unwrap();
    assert!(deleted);
    for key in [parent, child, grandchild] {
        assert_eq!(store.read(|r| r.session(key)).unwrap(), None);
        assert!(
            commit
                .changes
                .iter()
                .any(|change| change.entity == Entity::Transcript && change.key == key.0.to_string()),
            "{key}"
        );
    }
    let left: i64 = rusqlite::Connection::open(dir.db())
        .unwrap()
        .query_row("SELECT count(*) FROM session_entries", [], |row| row.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_sub_agents_status_is_its_roots_and_its_activity_is_forgotten_with_its_agent() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let running = SubagentUpdate {
        capabilities: Patch::Set(SubagentCapabilities { cancel: true }),
        state: Patch::Set(SubagentState::Running),
        ..told("c-1")
    };
    let child = announce(&store, parent, &running, 2).unwrap();
    let grandchild = announce(
        &store,
        child,
        &SubagentUpdate {
            child: SessionId("g-1".into()),
            ..running.clone()
        },
        2,
    )
    .unwrap();

    store
        .write(|w| w.set_session_status(parent, SessionStatus::Closed, Timestamp(3)))
        .unwrap();
    store.write(|w| w.forget_subagent_activity(parent)).unwrap();
    for key in [child, grandchild] {
        assert_eq!(summary(&store, key).status, SessionStatus::Closed);
        let subagent = subagent(&store, key);
        assert_eq!(subagent.state, Some(SubagentState::Unknown));
        assert!(!subagent.capabilities.cancel);
    }

    // On start: open sessions detached, their sub-agents with them.
    store
        .write(|w| w.set_session_status(parent, SessionStatus::Open, Timestamp(4)))
        .unwrap();
    apply(&store, parent, &[Update::Subagent(running)], 4);
    let (detached, _) = store.write(|w| w.detach_open_sessions(Timestamp(5))).unwrap();
    assert_eq!(detached, [parent]);
    assert_eq!(summary(&store, child).status, SessionStatus::Detached);
    assert_eq!(subagent(&store, child).state, Some(SubagentState::Unknown));
    assert!(!subagent(&store, child).capabilities.cancel);
}

#[test]
fn the_folder_of_a_child_is_its_parents_until_told_and_its_children_follow() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let child = announce(&store, parent, &told("c-1"), 2).unwrap();
    let grandchild = announce(&store, child, &told("g-1"), 2).unwrap();
    let own = announce(
        &store,
        child,
        &SubagentUpdate {
            cwd: Patch::Set(PathBuf::from("/elsewhere")),
            additional_directories: Patch::Set(Vec::new()),
            ..told("g-2")
        },
        2,
    )
    .unwrap();
    assert_eq!(summary(&store, own).folder, PathBuf::from("/elsewhere"));
    assert_eq!(summary(&store, own).additional_directories, Vec::<PathBuf>::new());

    let moved = SubagentUpdate {
        cwd: Patch::Set(PathBuf::from("/work/widget/.worktrees/c-1")),
        additional_directories: Patch::Set(Vec::new()),
        ..told("c-1")
    };
    apply(&store, parent, &[Update::Subagent(moved)], 3);
    for key in [child, grandchild] {
        assert_eq!(
            summary(&store, key).folder,
            PathBuf::from("/work/widget/.worktrees/c-1")
        );
        assert_eq!(summary(&store, key).additional_directories, Vec::<PathBuf>::new());
    }
    // One told its own keeps it.
    assert_eq!(summary(&store, own).folder, PathBuf::from("/elsewhere"));

    // Cleared: its parent's again, and its children's.
    let cleared = SubagentUpdate {
        cwd: Patch::Cleared,
        additional_directories: Patch::Cleared,
        ..told("c-1")
    };
    apply(&store, parent, &[Update::Subagent(cleared)], 4);
    for key in [child, grandchild] {
        assert_eq!(summary(&store, key).folder, PathBuf::from("/work/widget"));
        assert_eq!(
            summary(&store, key).additional_directories,
            [PathBuf::from("/work/docs")]
        );
    }
}

#[test]
fn a_message_between_sessions_is_one_entry_patched_and_grown() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let child = announce(&store, parent, &told("c-1"), 2).unwrap();
    let text = |text: &str| SessionContent::Text(text.into());
    let chunk = |piece: &str| Update::SessionMessageChunk {
        id: "from-parent".into(),
        content: text(piece),
    };
    apply(
        &store,
        child,
        &[
            Update::SessionMessage(SessionMessage {
                id: "from-parent".into(),
                sender: Patch::Set(SessionId("s-1".into())),
                recipient: Patch::Set(SessionId("c-1".into())),
                ..SessionMessage::default()
            }),
            chunk("Find out "),
            Update::Message(MessageChunk {
                role: MessageRole::Agent,
                id: Some("m-1".into()),
                text: "Looking".into(),
                replaces: false,
            }),
        ],
        3,
    );
    store
        .write(|w| {
            let (more, other) = (chunk("why."), SessionContent::Other);
            let link = Update::SessionMessage(SessionMessage {
                id: "from-parent".into(),
                sender_message: Patch::Set("to-child".into()),
                ..SessionMessage::default()
            });
            let image = Update::SessionMessageChunk {
                id: "from-parent".into(),
                content: other,
            };
            w.patch_session_message(child, "from-parent", &[&more, &link, &image], Timestamp(4))
        })
        .unwrap();

    let entries: Vec<Entry> = store
        .read(|r| r.transcript(child))
        .unwrap()
        .unwrap()
        .entries
        .into_iter()
        .map(|entry| entry.entry)
        .collect();
    assert_eq!(
        entries[0],
        Entry::SessionMessage {
            id: "from-parent".into(),
            sender: Some(SessionId("s-1".into())),
            recipient: Some(SessionId("c-1".into())),
            sender_message: Some("to-child".into()),
            recipient_message: None,
            content: vec![text("Find out why."), SessionContent::Other],
        }
    );
    assert!(matches!(&entries[1], Entry::Message { text, .. } if text == "Looking"));

    // Its content replaced whole, then cleared.
    apply(
        &store,
        child,
        &[Update::SessionMessage(SessionMessage {
            id: "from-parent".into(),
            content: Patch::Cleared,
            sender: Patch::Cleared,
            ..SessionMessage::default()
        })],
        5,
    );
    let entries = store.read(|r| r.transcript(child)).unwrap().unwrap().entries;
    assert!(matches!(&entries[0].entry,
        Entry::SessionMessage { content, sender: None, sender_message: Some(_), .. } if content.is_empty()));
}

#[test]
fn sub_agent_queries_search_their_indexes_and_sort_nothing() {
    let dir = TempDir::new();
    drop(open(&dir.db()));
    let db = dir.db();
    super::sessions::assert_uses(&db, crate::sessions::sql::SESSIONS, "sessions_updated");
    super::sessions::assert_uses(&db, crate::sessions::sql::SUBAGENTS, "sessions_parent");
    // A tree walked: each step searches the index; only the walk's own queue is scanned.
    for (sql, index) in [
        (crate::sessions::sql::DESCENDANTS, "sessions_parent"),
        (crate::sessions::sql::ROOT, "INTEGER PRIMARY KEY"),
    ] {
        let steps = super::sessions::plan(&db, sql);
        assert!(steps.iter().any(|step| step.contains(index)), "{steps:?}");
        assert!(
            !steps
                .iter()
                .any(|step| step.starts_with("SCAN s") || step.contains("TEMP B-TREE")),
            "{steps:?}"
        );
    }
    super::sessions::assert_uses(&db, crate::sessions::sql::CHILD, "sqlite_autoindex_sessions_1");
    // The foreign key's cascade finds the children by their index.
    let steps = super::sessions::plan(&db, "SELECT id FROM sessions WHERE parent = ?1");
    assert!(steps.iter().any(|step| step.contains("sessions_parent")), "{steps:?}");
}

#[test]
fn a_database_at_the_fourth_migration_gains_sub_agents_and_keeps_its_transcripts() {
    let dir = TempDir::new();
    {
        let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
        connection.pragma_update(None, "foreign_keys", "ON").unwrap();
        let transaction = connection.transaction().unwrap();
        for migration in &crate::MIGRATIONS[..4] {
            transaction.execute_batch(migration).unwrap();
        }
        transaction.pragma_update(None, "user_version", 4).unwrap();
        transaction
            .execute_batch(
                "INSERT INTO meta (name, value) VALUES ('revision', '2');
                 INSERT INTO sessions (id, agent, agent_session, folder, created_at, updated_at, status, rev)
                   VALUES (1, 'fake', 's-1', '/work/widget', 1, 1, 'open', 1);
                 INSERT INTO session_entries (session, seq, kind, role, text, at, updated_at)
                   VALUES (1, 1, 'message', 'user', 'look', 1, 1);
                 INSERT INTO session_entries (session, seq, kind, ref, content, at, updated_at)
                   VALUES (1, 2, 'tool_call', 'call-1', '{\"tool_call\":{\"id\":\"call-1\",\"title\":null,\"kind\":null,\"status\":null,\"content\":null,\"locations\":null,\"raw_input\":null}}', 1, 1);
                 INSERT INTO session_tool_bodies (session, seq, raw_input) VALUES (1, 2, '{}');
                 INSERT INTO prompt_payloads (id, hash, data) VALUES (1, zeroblob(32), x'89');
                 INSERT INTO session_prompt_blocks (session, seq, idx, kind, mime_type, payload, bytes)
                   VALUES (1, 1, 0, 'image', 'image/png', 1, 1);",
            )
            .unwrap();
        transaction.commit().unwrap();
    }

    let store = open(&dir.db());
    let session = SessionKey(1);
    let transcript = store.read(|r| r.transcript(session)).unwrap().unwrap();
    assert_eq!(transcript.entries.len(), 2);
    assert_eq!(transcript.summary.parent, None);
    assert_eq!(transcript.summary.subagent, None);
    // A tool call's body and a prompt's block still name their entry.
    assert_eq!(
        store
            .read(|r| r.tool_call_content(session, 2))
            .unwrap()
            .unwrap()
            .raw_input
            .as_deref(),
        Some("{}")
    );
    assert!(store.read(|r| r.prompt_content(session, 1, 0)).unwrap().is_some());
    // Sub-agents and messages between sessions are stored.
    let child = announce(&store, session, &told("c-1"), 2).unwrap();
    apply(
        &store,
        child,
        &[Update::SessionMessageChunk {
            id: "m".into(),
            content: SessionContent::Text("hi".into()),
        }],
        2,
    );
    assert_eq!(store.read(|r| r.transcript(child)).unwrap().unwrap().entries.len(), 1);
    // The foreign keys hold, and are on again.
    let deleted = store.write(|w| w.delete_session(session)).unwrap().0;
    assert!(deleted);
    assert_eq!(store.read(|r| r.session(child)).unwrap(), None);
    assert_eq!(store.read(|r| r.tool_call_content(session, 2)).unwrap(), None);
}

#[test]
fn a_sub_agents_progress_has_its_plan_and_whether_it_changed_since_the_user_wrote() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let early = announce(&store, parent, &told("c-1"), 2).unwrap();
    let prompt = Update::Message(MessageChunk {
        role: MessageRole::User,
        id: Some("u-1".into()),
        text: "Go on".into(),
        replaces: false,
    });
    apply(&store, parent, &[prompt], 5);
    let late = announce(&store, parent, &told("c-2"), 6).unwrap();
    let step = PlanEntry {
        content: "Look".into(),
        priority: PlanPriority::Medium,
        status: PlanStatus::InProgress,
    };
    let plan = Update::Plan {
        id: "plan-1".into(),
        plan: Plan::Items(vec![step.clone()]),
    };
    apply(&store, late, &[plan], 7);

    let progress = store.read(|r| r.subagents_progress(parent)).unwrap();
    let said: Vec<_> = progress
        .iter()
        .map(|child| (child.summary.key, child.plan.clone(), child.since_prompt))
        .collect();
    assert_eq!(said, [(early, vec![], false), (late, vec![step], true)]);
}

#[test]
fn a_sub_agent_that_failed_is_unread_until_read_even_told_again() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let parent = root(&store, "s-1");
    let ended = |stop_reason| SubagentUpdate {
        state: Patch::Set(SubagentState::Idle {
            stop_reason: Some(stop_reason),
        }),
        ..told("c-1")
    };
    let failed = ended(SubagentStop::Error {
        code: Some(-32000),
        message: Some("no credit".into()),
    });
    let child = announce(&store, parent, &failed, 2).unwrap();
    assert!(summary(&store, child).unread);
    assert!(!summary(&store, parent).unread, "its parent goes on");
    store.write(|w| w.set_session_unread(child, false)).unwrap();
    announce(&store, parent, &failed, 3).unwrap();
    assert!(!summary(&store, child).unread, "seen already");
}
