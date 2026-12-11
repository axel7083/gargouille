//! The comments the user folded or opened (user data, `sql/user/0014.sql`), per item. Each
//! change is told as the item's state ([`Entity::ItemState`]): its view reads them with it.

use gargouille_model::{CommentFold, ItemKey, Timestamp};
use rusqlite::params;

use crate::{Entity, Reader, Result, Writer};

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
            "INSERT INTO comment_folds (item, author, at, folded) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (item, author, at) DO UPDATE SET folded = ?4 WHERE folded != ?4",
            params![key, fold.author, fold.at.0, fold.folded],
        )?;
        if changed > 0 {
            self.touch(Entity::ItemState, key);
        }
        Ok(())
    }
}

impl Reader<'_> {
    /// The comments of `item` the user folded or opened, oldest first.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub fn comment_folds(&self, item: &ItemKey) -> Result<Vec<CommentFold>> {
        let mut query = self
            .connection
            .prepare_cached("SELECT author, at, folded FROM comment_folds WHERE item = ?1 ORDER BY at, author")?;
        let folds = query
            .query_map([item.to_string()], |row| {
                Ok(CommentFold {
                    author: row.get(0)?,
                    at: Timestamp(row.get(1)?),
                    folded: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(folds)
    }
}
