//! Code review: the line comments the user is writing, the files they marked viewed.

use gargouille_model::{ItemKey, NewReviewDraft, Revision, Side, Timestamp};

use super::{TempDir, open};
use crate::{Change, Entity, Store};

fn change(number: u64) -> ItemKey {
    ItemKey::change("github", "github.com", "acme/widget", number)
}

fn draft(number: u64, line: u32, body: &str) -> NewReviewDraft {
    NewReviewDraft {
        item: change(number),
        path: "src/lib.rs".into(),
        side: Side::New,
        start_line: None,
        line,
        body: body.into(),
    }
}

fn review_change(number: u64) -> Change {
    Change {
        entity: Entity::Review,
        key: change(number).to_string(),
        from_seq: None,
    }
}

fn bodies(store: &Store, number: u64) -> Vec<String> {
    store
        .read(|r| r.review_drafts(&change(number)))
        .unwrap()
        .into_iter()
        .map(|draft| draft.body)
        .collect()
}

#[test]
fn drafts_are_kept_per_change_in_the_order_written_and_told_as_its_review() {
    let dir = TempDir::new();
    let store = open(&dir.db());

    let (first, commit) = store
        .write(|w| w.add_review_draft(&draft(12, 3, "Why?"), Timestamp(10)))
        .unwrap();
    assert_eq!(commit.changes, [review_change(12)]);
    let multi = NewReviewDraft {
        start_line: Some(4),
        side: Side::Old,
        ..draft(12, 6, "And these?")
    };
    store.write(|w| w.add_review_draft(&multi, Timestamp(11))).unwrap();
    store
        .write(|w| w.add_review_draft(&draft(13, 1, "Elsewhere"), Timestamp(12)))
        .unwrap();

    let drafts = store.read(|r| r.review_drafts(&change(12))).unwrap();
    assert_eq!(drafts.len(), 2);
    assert_eq!(drafts[0].id, first);
    assert_eq!(
        (drafts[0].created_at, drafts[0].updated_at),
        (Timestamp(10), Timestamp(10))
    );
    assert_eq!(
        (
            drafts[1].side,
            drafts[1].start_line,
            drafts[1].line,
            drafts[1].body.as_str()
        ),
        (Side::Old, Some(4), 6, "And these?")
    );
    assert_eq!(drafts[1].line_comment().start_line, Some(4));
    assert_eq!(bodies(&store, 13), ["Elsewhere"]);
}

#[test]
fn a_draft_is_edited_or_deleted_by_its_id_and_all_of_a_change_discarded() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let (id, _) = store
        .write(|w| w.add_review_draft(&draft(12, 3, "Why?"), Timestamp(10)))
        .unwrap();
    store
        .write(|w| w.add_review_draft(&draft(12, 5, "And?"), Timestamp(11)))
        .unwrap();
    store
        .write(|w| w.add_review_draft(&draft(13, 1, "Kept"), Timestamp(12)))
        .unwrap();

    let (edited, commit) = store
        .write(|w| w.edit_review_draft(id, "Why `u8`?", Timestamp(20)))
        .unwrap();
    assert!(edited);
    assert_eq!(commit.changes, [review_change(12)]);
    let drafts = store.read(|r| r.review_drafts(&change(12))).unwrap();
    assert_eq!(
        (drafts[0].body.as_str(), drafts[0].updated_at),
        ("Why `u8`?", Timestamp(20))
    );
    assert_eq!(drafts[0].created_at, Timestamp(10));

    let (deleted, commit) = store.write(|w| w.delete_review_draft(id)).unwrap();
    assert!(deleted);
    assert_eq!(commit.changes, [review_change(12)]);
    assert_eq!(bodies(&store, 12), ["And?"]);
    // Gone already: nothing to do, nothing told.
    let (deleted, commit) = store.write(|w| w.delete_review_draft(id)).unwrap();
    assert!(!deleted);
    assert_eq!(commit.changes, []);
    let (edited, _) = store.write(|w| w.edit_review_draft(id, "x", Timestamp(30))).unwrap();
    assert!(!edited);

    let (discarded, commit) = store.write(|w| w.discard_review_drafts(&change(12))).unwrap();
    assert_eq!(discarded, 1);
    assert_eq!(commit.changes, [review_change(12)]);
    assert_eq!(bodies(&store, 12), Vec::<String>::new());
    assert_eq!(bodies(&store, 13), ["Kept"], "another change's stay");
}

#[test]
fn a_file_is_viewed_in_the_version_seen_until_unmarked() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let item = change(12);

    let ((), commit) = store
        .write(|w| w.set_file_viewed(&item, "src/lib.rs", Some("v1"), Timestamp(10)))
        .unwrap();
    assert_eq!(commit.changes, [review_change(12)]);
    store
        .write(|w| w.set_file_viewed(&item, "README.md", Some("v1"), Timestamp(10)))
        .unwrap();
    // Seen again in a newer version.
    store
        .write(|w| w.set_file_viewed(&item, "src/lib.rs", Some("v2"), Timestamp(11)))
        .unwrap();
    let viewed = store.read(|r| r.viewed_files(&item)).unwrap();
    assert_eq!(
        viewed,
        [
            ("README.md".to_owned(), "v1".to_owned()),
            ("src/lib.rs".to_owned(), "v2".to_owned())
        ]
    );

    store
        .write(|w| w.set_file_viewed(&item, "README.md", None, Timestamp(12)))
        .unwrap();
    assert_eq!(
        store.read(|r| r.viewed_files(&item)).unwrap(),
        [("src/lib.rs".to_owned(), "v2".to_owned())]
    );
    assert_eq!(store.read(|r| r.viewed_files(&change(13))).unwrap(), []);
}

#[test]
fn a_database_at_the_tenth_migration_keeps_its_changes_and_records_reviews() {
    let dir = TempDir::new();
    {
        let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
        let transaction = connection.transaction().unwrap();
        for migration in &crate::MIGRATIONS[..10] {
            transaction.execute_batch(migration).unwrap();
        }
        transaction.pragma_update(None, "user_version", 10).unwrap();
        transaction
            .execute_batch(
                "INSERT INTO meta (name, value) VALUES ('revision', '7');
                 INSERT INTO changes (rev, entity, key, from_seq) VALUES (7, 'transcript', '1', 3);",
            )
            .unwrap();
        transaction.commit().unwrap();
    }

    let store = open(&dir.db());
    let changes = store.read(|r| r.changes_since(Revision(6))).unwrap();
    assert!(
        changes
            .iter()
            .any(|(_, change)| change.entity == Entity::Transcript && change.from_seq == Some(3)),
        "kept: {changes:?}"
    );
    let (_, commit) = store
        .write(|w| w.add_review_draft(&draft(12, 3, "Why?"), Timestamp(10)))
        .unwrap();
    assert_eq!(commit.changes, [review_change(12)]);
    let changes = store.read(|r| r.changes_since(Revision(7))).unwrap();
    assert_eq!(changes, [(Revision(8), review_change(12))]);
}

#[test]
fn marking_a_file_as_it_already_is_tells_nothing() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let item = change(12);
    let ((), commit) = store
        .write(|w| w.set_file_viewed(&item, "src/lib.rs", None, Timestamp(10)))
        .unwrap();
    assert_eq!(commit.changes, [], "not viewed already");
    store
        .write(|w| w.set_file_viewed(&item, "src/lib.rs", Some("v1"), Timestamp(11)))
        .unwrap();
    let ((), commit) = store
        .write(|w| w.set_file_viewed(&item, "src/lib.rs", Some("v1"), Timestamp(12)))
        .unwrap();
    assert_eq!(commit.changes, [], "viewed in that version already");
}

#[test]
fn a_draft_is_on_lines_that_exist_in_order() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    assert!(
        store
            .write(|w| w.add_review_draft(&draft(12, 0, "Line zero?"), Timestamp(10)))
            .is_err()
    );
    let inverted = NewReviewDraft {
        start_line: Some(7),
        ..draft(12, 6, "Backwards")
    };
    assert!(store.write(|w| w.add_review_draft(&inverted, Timestamp(10))).is_err());
    assert_eq!(bodies(&store, 12), Vec::<String>::new());
}

#[test]
fn a_deleted_drafts_id_is_never_given_again() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let (first, _) = store
        .write(|w| w.add_review_draft(&draft(12, 3, "Why?"), Timestamp(10)))
        .unwrap();
    store.write(|w| w.delete_review_draft(first)).unwrap();
    let (second, _) = store
        .write(|w| w.add_review_draft(&draft(12, 3, "Why?"), Timestamp(11)))
        .unwrap();
    assert_ne!(second, first);
}
