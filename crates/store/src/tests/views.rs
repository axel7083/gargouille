//! The views the user made: added, edited, deleted, listed in the order they were made.

use gargouille_model::{Revision, Timestamp};

use super::{TempDir, open};
use crate::{Change, Entity, NewView, StoredView};

fn view_change(id: i64) -> Change {
    Change {
        entity: Entity::View,
        key: id.to_string(),
        from_seq: None,
    }
}

fn new(name: &str, place: &str) -> NewView {
    NewView {
        name: name.into(),
        place: place.into(),
        definition: r#"{"version":1}"#.into(),
    }
}

#[test]
fn a_view_is_added_edited_and_deleted_each_change_published() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    let (first, commit) = store
        .write(|w| w.add_view(&new("glab reviews", "Work"), Timestamp(10)))
        .unwrap();
    assert_eq!(commit.changes, [view_change(first)]);
    let (second, _) = store
        .write(|w| w.add_view(&new("gargouille", "Personal"), Timestamp(11)))
        .unwrap();
    assert!(second > first);

    assert_eq!(
        store.read(|r| r.views()).unwrap(),
        [
            StoredView {
                id: first,
                name: "glab reviews".into(),
                place: "Work".into(),
                definition: r#"{"version":1}"#.into(),
            },
            StoredView {
                id: second,
                name: "gargouille".into(),
                place: "Personal".into(),
                definition: r#"{"version":1}"#.into(),
            },
        ],
        "in the order they were made"
    );

    let edited = NewView {
        definition: r#"{"version":1,"feeds":["inbox"]}"#.into(),
        ..new("glab", "Personal")
    };
    let (found, commit) = store.write(|w| w.edit_view(first, &edited, Timestamp(12))).unwrap();
    assert!(found);
    assert_eq!(commit.changes, [view_change(first)]);
    let views = store.read(|r| r.views()).unwrap();
    assert_eq!(
        (
            views[0].name.as_str(),
            views[0].place.as_str(),
            views[0].definition.as_str()
        ),
        ("glab", "Personal", r#"{"version":1,"feeds":["inbox"]}"#),
        "it keeps its place in the list"
    );

    let (deleted, commit) = store.write(|w| w.delete_view(first)).unwrap();
    assert!(deleted);
    assert_eq!(commit.changes, [view_change(first)]);
    assert_eq!(store.read(|r| r.views()).unwrap().len(), 1);

    // Gone: nothing to edit or delete, nothing published.
    let (found, commit) = store.write(|w| w.edit_view(first, &edited, Timestamp(13))).unwrap();
    assert!(!found);
    assert!(commit.changes.is_empty(), "nothing edited");
    let (deleted, commit) = store.write(|w| w.delete_view(first)).unwrap();
    assert!(!deleted);
    assert!(commit.changes.is_empty(), "nothing deleted");

    // A deleted view's id is never another's.
    let (third, _) = store
        .write(|w| w.add_view(&new("again", "Work"), Timestamp(14)))
        .unwrap();
    assert!(third > second);
}

#[test]
fn a_view_needs_a_name_a_place_and_a_definition_that_reads() {
    let dir = TempDir::new();
    let store = open(&dir.db());
    assert!(store.write(|w| w.add_view(&new("", "Work"), Timestamp(10))).is_err());
    assert!(store.write(|w| w.add_view(&new("A", ""), Timestamp(10))).is_err());
    let broken = NewView {
        definition: "{".into(),
        ..new("A", "Work")
    };
    assert!(store.write(|w| w.add_view(&broken, Timestamp(10))).is_err());
    assert!(store.read(|r| r.views()).unwrap().is_empty(), "none stored");
}

#[test]
fn a_database_at_the_eleventh_migration_keeps_its_changes_and_gains_views() {
    let dir = TempDir::new();
    {
        let mut connection = rusqlite::Connection::open(dir.db()).unwrap();
        let transaction = connection.transaction().unwrap();
        for migration in &crate::MIGRATIONS[..11] {
            transaction.execute_batch(migration).unwrap();
        }
        transaction.pragma_update(None, "user_version", 11).unwrap();
        transaction
            .execute_batch(
                "INSERT INTO meta (name, value) VALUES ('revision', '7');
                 INSERT INTO changes (rev, entity, key, from_seq) VALUES (7, 'review', 'x', NULL);",
            )
            .unwrap();
        transaction.commit().unwrap();
    }

    let store = open(&dir.db());
    assert_eq!(store.read(|r| r.changes_since(Revision(6))).unwrap().len(), 1, "kept");
    let (id, _) = store
        .write(|w| w.add_view(&new("Mine", "Work"), Timestamp(10)))
        .unwrap();
    assert_eq!(
        store.read(|r| r.changes_since(Revision(7))).unwrap(),
        [(Revision(8), view_change(id))]
    );
}
