//! The comments the user folded or opened.

use gargouille_model::{CommentFold, ItemKey, Timestamp};

use super::{TempDir, open};
use crate::{Change, Entity};

fn change(number: u64) -> ItemKey {
    ItemKey::change("github", "github.com", "acme/widget", number)
}

fn fold(author: &str, at: i64, folded: bool) -> CommentFold {
    CommentFold {
        author: author.into(),
        at: Timestamp(at),
        folded,
    }
}

#[test]
fn a_comment_folded_or_opened_is_kept_per_item_and_told_as_its_state() {
    let dir = TempDir::new();
    let store = open(&dir.db());

    let ((), commit) = store
        .write(|w| w.set_comment_folded(&change(12), &fold("codecov[bot]", 10, false)))
        .unwrap();
    assert_eq!(
        commit.changes,
        [Change {
            entity: Entity::ItemState,
            key: change(12).to_string(),
            from_seq: None,
        }]
    );
    store
        .write(|w| w.set_comment_folded(&change(12), &fold("ada", 20, true)))
        .unwrap();
    store
        .write(|w| w.set_comment_folded(&change(13), &fold("ada", 20, false)))
        .unwrap();
    assert_eq!(
        store.read(|r| r.comment_folds(&change(12))).unwrap(),
        [fold("codecov[bot]", 10, false), fold("ada", 20, true)],
        "oldest first"
    );

    // Folded again: the last word holds; the same again changes nothing.
    store
        .write(|w| w.set_comment_folded(&change(12), &fold("codecov[bot]", 10, true)))
        .unwrap();
    let ((), commit) = store
        .write(|w| w.set_comment_folded(&change(12), &fold("codecov[bot]", 10, true)))
        .unwrap();
    assert!(commit.changes.is_empty(), "nothing changed");
    assert_eq!(
        store.read(|r| r.comment_folds(&change(12))).unwrap(),
        [fold("codecov[bot]", 10, true), fold("ada", 20, true)]
    );
    assert_eq!(
        store.read(|r| r.comment_folds(&change(13))).unwrap(),
        [fold("ada", 20, false)]
    );
    assert_eq!(store.read(|r| r.comment_folds(&change(14))).unwrap(), []);
}
