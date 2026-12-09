//! Code review: a change's changes read from its source, the drafts and viewed files kept here.

use std::sync::Arc;

use futures::executor::block_on;
use gargouille_model::{Action, ChangeRange, Changes, NewReviewDraft, Reason, Side, Timestamp, Verdict};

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

#[test]
fn a_review_takes_the_drafts_and_forgets_them_once_submitted() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(100))], "e1")));
    let engine = start(&dir, &script);
    eventually(|| !inbox(&engine, InboxQuery::default()).is_empty());
    block_on(engine.add_review_draft(draft(3, "Why?"))).unwrap();
    let multi = NewReviewDraft {
        start_line: Some(4),
        ..draft(6, "And these?")
    };
    block_on(engine.add_review_draft(multi)).unwrap();
    let reads_before = script.details_read.lock().unwrap().len();

    block_on(engine.submit_review(key(1), Verdict::Approve, "Thanks!".into(), Some("2222222".into()))).unwrap();

    let performed = script.performed.lock().unwrap().clone();
    let (
        performed_on,
        Action::Review {
            verdict,
            body,
            comments,
            head,
        },
    ) = &performed[0]
    else {
        panic!("a review: {performed:?}")
    };
    assert_eq!(*performed_on, key(1));
    assert_eq!(
        (*verdict, body.as_str(), head.as_deref()),
        (Verdict::Approve, "Thanks!", Some("2222222"))
    );
    let lines: Vec<_> = comments
        .iter()
        .map(|comment| (comment.start_line, comment.line, comment.body.as_str()))
        .collect();
    assert_eq!(lines, [(None, 3, "Why?"), (Some(4), 6, "And these?")]);
    assert_eq!(block_on(engine.review_drafts(key(1))).unwrap(), []);
    // What the review changed (its reviews, its threads) is read again.
    eventually(|| script.details_read.lock().unwrap().len() > reads_before);
    let writes = engine.shared.store.read(|r| r.writes(10)).unwrap();
    assert_eq!(writes[0].action, "review");
}

#[test]
fn a_review_that_fails_keeps_the_drafts() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    let engine = start(&dir, &script);
    block_on(engine.add_review_draft(draft(3, "Why?"))).unwrap();

    // Item 1 was never read: nothing to submit it to.
    assert!(block_on(engine.submit_review(key(1), Verdict::Comment, String::new(), None)).is_err());

    assert_eq!(block_on(engine.review_drafts(key(1))).unwrap().len(), 1);
}

#[test]
fn a_draft_changed_while_its_review_was_sent_stays() {
    let dir = TempDir::new();
    let script = Arc::new(Script::default());
    script
        .polls
        .lock()
        .unwrap()
        .push_back(Ok(poll(vec![entry(1, Reason::ReviewRequested, Timestamp(100))], "e1")));
    let engine = start(&dir, &script);
    eventually(|| !inbox(&engine, InboxQuery::default()).is_empty());
    let edited = block_on(engine.add_review_draft(draft(3, "Why?"))).unwrap();
    block_on(engine.add_review_draft(draft(6, "And these?"))).unwrap();
    let (open, gate) = futures::channel::oneshot::channel();
    *script.perform_gate.lock().unwrap() = Some(gate);

    let submitted = engine.submit_review(key(1), Verdict::Comment, String::new(), None);
    eventually(|| !script.performed.lock().unwrap().is_empty());
    assert!(block_on(engine.edit_review_draft(edited, "Why `u8`?".into())).unwrap());
    open.send(()).unwrap();
    block_on(submitted).unwrap();

    let left = block_on(engine.review_drafts(key(1))).unwrap();
    let left: Vec<_> = left.iter().map(|draft| (draft.id, draft.body.as_str())).collect();
    assert_eq!(left, [(edited, "Why `u8`?")], "the edit was not in the review sent");
}
