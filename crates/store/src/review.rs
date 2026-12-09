//! Code review (user data, `sql/user/0011.sql`): the line comments the user is writing on a pull
//! or merge request, kept until the review is submitted or discarded, and the files they marked
//! viewed. Each change is told as the item's review ([`Entity::Review`]).

use gargouille_model::{ItemKey, NewReviewDraft, ReviewDraft, Side, Timestamp};
use rusqlite::{OptionalExtension as _, params};

use crate::{Entity, Error, Reader, Result, Writer};

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Old => "old",
        Side::New => "new",
    }
}

impl Writer<'_> {
    /// Keeps `draft`, written at `at`; its id.
    ///
    /// # Errors
    ///
    /// When the statement fails.
    pub fn add_review_draft(&mut self, draft: &NewReviewDraft, at: Timestamp) -> Result<i64> {
        self.transaction.execute(
            "INSERT INTO review_drafts (item, path, side, start_line, line, body, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                draft.item.to_string(),
                draft.path,
                side_name(draft.side),
                draft.start_line,
                draft.line,
                draft.body,
                at.0
            ],
        )?;
        self.touch(Entity::Review, draft.item.to_string());
        Ok(self.transaction.last_insert_rowid())
    }

    /// Changes draft `id`'s text; false when there is no such draft.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn edit_review_draft(&mut self, id: i64, body: &str, at: Timestamp) -> Result<bool> {
        let item: Option<String> = self
            .transaction
            .query_row(
                "UPDATE review_drafts SET body = ?2, updated_at = ?3 WHERE id = ?1 RETURNING item",
                params![id, body, at.0],
                |row| row.get(0),
            )
            .optional()?;
        Ok(item.map(|item| self.touch(Entity::Review, item)).is_some())
    }

    /// Deletes draft `id`; false when there was none.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn delete_review_draft(&mut self, id: i64) -> Result<bool> {
        let item: Option<String> = self
            .transaction
            .query_row("DELETE FROM review_drafts WHERE id = ?1 RETURNING item", [id], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(item.map(|item| self.touch(Entity::Review, item)).is_some())
    }

    /// Deletes `draft` when it is still as it was read (its text and last change): a draft
    /// submitted with a review. One changed since stays; false then, or when it is gone.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn delete_review_draft_as_read(&mut self, draft: &ReviewDraft) -> Result<bool> {
        let item: Option<String> = self
            .transaction
            .query_row(
                "DELETE FROM review_drafts WHERE id = ?1 AND body = ?2 AND updated_at = ?3 RETURNING item",
                params![draft.id, draft.body, draft.updated_at.0],
                |row| row.get(0),
            )
            .optional()?;
        Ok(item.map(|item| self.touch(Entity::Review, item)).is_some())
    }

    /// Deletes every draft of `item` (its review was submitted, or the user discarded it); how
    /// many there were.
    ///
    /// # Errors
    ///
    /// When the statement fails.
    pub fn discard_review_drafts(&mut self, item: &ItemKey) -> Result<usize> {
        let deleted = self
            .transaction
            .execute("DELETE FROM review_drafts WHERE item = ?1", [item.to_string()])?;
        if deleted > 0 {
            self.touch(Entity::Review, item.to_string());
        }
        Ok(deleted)
    }

    /// Marks `path` of `item` viewed in `version` (what identifies the change seen), or not
    /// viewed with `None`; told only when that changes something.
    ///
    /// # Errors
    ///
    /// When the statement fails.
    pub fn set_file_viewed(&mut self, item: &ItemKey, path: &str, version: Option<&str>, at: Timestamp) -> Result<()> {
        let key = item.to_string();
        let changed = match version {
            // Viewed in that version already: no row changes.
            Some(version) => self.transaction.execute(
                "INSERT INTO review_viewed (item, path, version, at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (item, path) DO UPDATE SET version = ?3, at = ?4 WHERE version != ?3",
                params![key, path, version, at.0],
            )?,
            None => self.transaction.execute(
                "DELETE FROM review_viewed WHERE item = ?1 AND path = ?2",
                params![key, path],
            )?,
        };
        if changed > 0 {
            self.touch(Entity::Review, key);
        }
        Ok(())
    }
}

impl Reader<'_> {
    /// The drafts of `item`, in the order written.
    ///
    /// # Errors
    ///
    /// When the query fails, or a stored side is not one.
    pub fn review_drafts(&self, item: &ItemKey) -> Result<Vec<ReviewDraft>> {
        let mut query = self.connection.prepare_cached(
            "SELECT id, path, side, start_line, line, body, created_at, updated_at
             FROM review_drafts WHERE item = ?1 ORDER BY id",
        )?;
        let rows = query
            .query_map([item.to_string()], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<u32>>(3)?,
                    row.get::<_, u32>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, i64>(6)?,
                    row.get::<_, i64>(7)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        rows.into_iter()
            .map(|(id, path, side, start_line, line, body, created_at, updated_at)| {
                let side = match side.as_str() {
                    "old" => Side::Old,
                    "new" => Side::New,
                    other => {
                        return Err(Error::Corrupt {
                            column: "review_drafts.side",
                            reason: format!("{other:?}"),
                        });
                    }
                };
                Ok(ReviewDraft {
                    id,
                    item: item.clone(),
                    path,
                    side,
                    start_line,
                    line,
                    body,
                    created_at: Timestamp(created_at),
                    updated_at: Timestamp(updated_at),
                })
            })
            .collect()
    }

    /// The files of `item` marked viewed, by path, with the version seen.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub fn viewed_files(&self, item: &ItemKey) -> Result<Vec<(String, String)>> {
        let mut query = self
            .connection
            .prepare_cached("SELECT path, version FROM review_viewed WHERE item = ?1 ORDER BY path")?;
        let viewed = query
            .query_map([item.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(viewed)
    }
}
