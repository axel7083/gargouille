//! Code review: a change's changes read from its source, the drafts and viewed files kept here.

use std::sync::Arc;

use futures::executor::block_on;
use gargouille_model::{ChangeRange, Changes, NewReviewDraft, Reason, Side, Timestamp};

use super::{Script, TempDir, entry, eventually, inbox, key, poll, start};
use crate::{Error, InboxQuery};

fn draft(line: u32, body: &str) -> NewReviewDraft {
    NewReviewDraft {
        item: key(1),
        path: "src/lib.rs".into(),
        side: Side::New,
        start_line: None,
        line,
        body: body.into(),
    }
}

#[test]
fn a_changes_changes_are_read_through_the_connection_that_read_it() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(100))], "e1")));
    *script.changes.lock().unwrap() = Some(Changes {
        head: "2222222".into(),
        ..Changes::default()
    });
    let engine = start(&dir, &script);
    eventually(|| !inbox(&engine, InboxQuery::default()).is_empty());

    let range = ChangeRange::Commits {
        first: "1111111".into(),
        last: "2222222".into(),
    };
    let changes = block_on(engine.review_changes(key(1), range.clone())).unwrap();

    assert_eq!(changes.head, "2222222");
    assert_eq!(*script.changes_read.lock().unwrap(), [(key(1), range)]);
    // An item never stored is no change to read.
    assert!(matches!(
        block_on(engine.review_changes(key(99), ChangeRange::All)),
        Err(Error::UnknownItem(_))
    ));
}

#[test]
fn drafts_and_viewed_files_are_kept_and_told_as_the_items_review() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start(&dir, &script);
    let mut changes = engine.changes();

    let first = block_on(engine.add_review_draft(draft(3, "Why?"))).unwrap();
    block_on(engine.add_review_draft(draft(5, "And?"))).unwrap();
    let commit = block_on(changes.recv()).unwrap();
    assert!(
        commit
            .changes
            .iter()
            .any(|change| { change.entity == gargouille_store::Entity::Review && change.key == key(1).to_string() })
    );

    assert!(block_on(engine.edit_review_draft(first, "Why `u8`?".into())).unwrap());
    let drafts = block_on(engine.review_drafts(key(1))).unwrap();
    let bodies: Vec<_> = drafts.iter().map(|draft| draft.body.as_str()).collect();
    assert_eq!(bodies, ["Why `u8`?", "And?"]);

    assert!(block_on(engine.delete_review_draft(first)).unwrap());
    assert_eq!(block_on(engine.review_drafts(key(1))).unwrap().len(), 1);
    assert_eq!(block_on(engine.discard_review_drafts(key(1))).unwrap(), 1);
    assert_eq!(block_on(engine.review_drafts(key(1))).unwrap(), []);

    block_on(engine.set_file_viewed(key(1), "src/lib.rs".into(), Some("v1".into()))).unwrap();
    assert_eq!(
        block_on(engine.viewed_files(key(1))).unwrap(),
        [("src/lib.rs".to_owned(), "v1".to_owned())]
    );
    block_on(engine.set_file_viewed(key(1), "src/lib.rs".into(), None)).unwrap();
    assert_eq!(block_on(engine.viewed_files(key(1))).unwrap(), []);
}

#[test]
fn an_empty_draft_is_refused() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start(&dir, &script);
    assert!(matches!(
        block_on(engine.add_review_draft(draft(3, "  \n"))),
        Err(Error::EmptyDraft)
    ));
    let id = block_on(engine.add_review_draft(draft(3, "Why?"))).unwrap();
    assert!(matches!(
        block_on(engine.edit_review_draft(id, String::new())),
        Err(Error::EmptyDraft)
    ));
}
