//! The comments the user folded or opened (user data, `sql/user/0014.sql`), per item, each known
//! by its source's id. Each change is told as the item's discussion ([`Entity::Discussion`]):
//! only what shows it reads it again. A fold goes with its comment, when the item's details no
//! longer have it ([`Writer::put_details`]).

use std::collections::HashSet;

use gargouille_model::{ItemKey, Section};
use rusqlite::params;

use crate::{Entity, Reader, Result, Writer};

/// The user folded or opened one of an item's comments. Without one, a bot's comment starts
/// folded, anyone else's open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentFold {
    /// The comment's id at its source ([`gargouille_model::Comment::id`]).
    pub comment: String,
    /// Folded, or open.
    pub folded: bool,
}

impl Writer<'_> {
    /// Keeps that the user folded or opened `fold`'s comment of `item`; told only when that
    /// changes something.
    ///
    /// # Errors
    ///
    /// When the statement fails.
    pub fn set_comment_folded(&mut self, item: &ItemKey, fold: &CommentFold) -> Result<()> {
        let key = item.to_string();
        // Folded or open as said already: no row changes.
        let changed = self.transaction.execute(
            "INSERT INTO comment_folds (item, comment, folded) VALUES (?1, ?2, ?3)
             ON CONFLICT (item, comment) DO UPDATE SET folded = ?3 WHERE folded != ?3",
            params![key, fold.comment, fold.folded],
        )?;
        if changed > 0 {
            self.touch(Entity::Discussion, key);
        }
        Ok(())
    }

    /// Forgets the folds of `key`'s comments that `sections` (its details, as read now) no
    /// longer have: deleted, or older than what a discussion keeps.
    pub(crate) fn prune_comment_folds(&self, key: &str, sections: &[Section]) -> Result<()> {
        let kept: HashSet<&str> = sections
            .iter()
            .filter_map(|section| match section {
                Section::Discussion(discussion) => Some(&discussion.comments),
                _ => None,
            })
            .flatten()
            .map(|comment| comment.id.as_str())
            .collect();
        let folded: Vec<String> = self
            .transaction
            .prepare_cached("SELECT comment FROM comment_folds WHERE item = ?1")?
            .query_map([key], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let mut forget = self
            .transaction
            .prepare_cached("DELETE FROM comment_folds WHERE item = ?1 AND comment = ?2")?;
        for comment in folded.iter().filter(|comment| !kept.contains(comment.as_str())) {
            forget.execute(params![key, comment])?;
        }
        Ok(())
    }
}

impl Reader<'_> {
    /// The comments of `item` the user folded or opened, by id.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub fn comment_folds(&self, item: &ItemKey) -> Result<Vec<CommentFold>> {
        let mut query = self
            .connection
            .prepare_cached("SELECT comment, folded FROM comment_folds WHERE item = ?1 ORDER BY comment")?;
        let folds = query
            .query_map([item.to_string()], |row| {
                Ok(CommentFold {
                    comment: row.get(0)?,
                    folded: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(folds)
    }
}
