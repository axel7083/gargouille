//! The views the user made (migration 12, `sql/user/0012.sql`): each a name, the group of the
//! Views place it is listed in, and what it keeps and how it shows it, as JSON the engine reads.

use gargouille_model::Timestamp;
use rusqlite::params;

use crate::{Entity, Reader, Result, Writer};

/// A view to store, or what a view becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewView {
    /// What it is called: not empty.
    pub name: String,
    /// The group of the Views place it is listed in: not empty.
    pub place: String,
    /// What it keeps and how it shows it: a JSON object.
    pub definition: String,
}

/// A view as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredView {
    /// Its id: never another's, even once it is deleted.
    pub id: i64,
    /// What it is called.
    pub name: String,
    /// The group of the Views place it is listed in.
    pub place: String,
    /// What it keeps and how it shows it: a JSON object.
    pub definition: String,
}

impl Writer<'_> {
    /// Adds `view`; its id.
    ///
    /// # Errors
    ///
    /// When its name or place is empty, its definition is not a JSON object, or a statement fails.
    pub fn add_view(&mut self, view: &NewView, now: Timestamp) -> Result<i64> {
        self.transaction.execute(
            "INSERT INTO views (name, place, definition, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?4)",
            params![view.name, view.place, view.definition, now.0],
        )?;
        let id = self.transaction.last_insert_rowid();
        self.touch(Entity::View, id.to_string());
        Ok(id)
    }

    /// Replaces what view `id` is with `view`; false when there is no such view.
    ///
    /// # Errors
    ///
    /// As [`Writer::add_view`].
    pub fn edit_view(&mut self, id: i64, view: &NewView, now: Timestamp) -> Result<bool> {
        let found = self.transaction.execute(
            "UPDATE views SET name = ?2, place = ?3, definition = ?4, updated_at = ?5 WHERE id = ?1",
            params![id, view.name, view.place, view.definition, now.0],
        )? > 0;
        if found {
            self.touch(Entity::View, id.to_string());
        }
        Ok(found)
    }

    /// Deletes view `id`; false when it was gone.
    ///
    /// # Errors
    ///
    /// When the statement fails.
    pub fn delete_view(&mut self, id: i64) -> Result<bool> {
        let deleted = self.transaction.execute("DELETE FROM views WHERE id = ?1", [id])? > 0;
        if deleted {
            self.touch(Entity::View, id.to_string());
        }
        Ok(deleted)
    }
}

impl Reader<'_> {
    /// The views the user made, in the order they were made.
    ///
    /// # Errors
    ///
    /// When the statement fails.
    pub fn views(&self) -> Result<Vec<StoredView>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT id, name, place, definition FROM views ORDER BY id")?;
        let rows = statement.query_map([], |row| {
            Ok(StoredView {
                id: row.get(0)?,
                name: row.get(1)?,
                place: row.get(2)?,
                definition: row.get(3)?,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }
}
