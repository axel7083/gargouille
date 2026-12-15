//! A round: everything a frontend shows of the store, read from one state of it (#675).

use std::path::Path;

use futures::executor::block_on;
use gargouille_model::agent::{SessionId, SessionStatus, Window};
use gargouille_model::{Reason, Timestamp};
use gargouille_store::NewSession;

use super::views::{put, start};
use super::{TempDir, entry, key};
use crate::{InboxQuery, RoundQuery};

/// A part that does not read fails alone: a transcript with an entry that does not read fails
/// its window, and the round still reads the inbox and the open item, at the store's revision.
#[test]
fn a_part_that_does_not_read_fails_alone() {
    let dir = TempDir::new();
    let engine = start(&dir);
    put(&engine, "inbox", &[entry(1, Reason::ReviewRequested, Timestamp(10))]);
    let id = SessionId("broken".into());
    let (session, _) = engine
        .shared
        .store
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
        .unwrap();
    // A plan whose content is JSON, but no plan.
    rusqlite::Connection::open(dir.0.join("gargouille.db"))
        .unwrap()
        .execute(
            "INSERT INTO session_entries (session, seq, kind, content, at, updated_at) VALUES (?1, 1, 'plan', '42', 1, 1)",
            [session.0],
        )
        .unwrap();

    let round = block_on(engine.round(RoundQuery {
        inbox: Some(InboxQuery::default()),
        items: vec![key(1)],
        windows: vec![(session, Window::Last(10))],
        ..RoundQuery::default()
    }))
    .expect("the round reads what does read");

    assert_eq!(round.revision, engine.shared.store.read(|r| r.revision()).unwrap());
    assert_eq!(round.inbox.expect("the inbox was read").rows.len(), 1);
    assert!(
        matches!(&round.items[..], [(read, Ok(Some(_)))] if *read == key(1)),
        "item 1 was read"
    );
    let window = &round.windows[0];
    assert!(window.transcript.is_err(), "its window says why it does not read");
    assert!(
        window.background.is_none(),
        "its background work is not read without it"
    );
}
