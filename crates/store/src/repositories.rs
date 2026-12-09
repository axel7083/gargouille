//! The repositories each connection lists, cached for the clone picker (`sql/cache.sql`): what
//! the source said, read again when stale or on demand.

use gargouille_model::Timestamp;
use gargouille_model::agent::{ListedRepository, RepositoryList};
use rusqlite::{OptionalExtension as _, params};

use crate::{Entity, Reader, Result, Writer};

impl Writer<'_> {
    /// Caches `repositories` as what `connection` lists, read at `read_at`: the list before is
    /// replaced whole. A repository listed twice is kept once, at its first place.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn set_repositories(
        &mut self,
        connection: &str,
        repositories: &[ListedRepository],
        read_at: Timestamp,
    ) -> Result<()> {
        self.transaction.execute(
            "INSERT INTO connection_state (connection, rev) VALUES (?1, ?2) ON CONFLICT (connection) DO NOTHING",
            params![connection, self.revision.0],
        )?;
        self.transaction.execute(
            "INSERT INTO repository_lists (connection, read_at) VALUES (?1, ?2)
             ON CONFLICT (connection) DO UPDATE SET read_at = ?2",
            params![connection, read_at.0],
        )?;
        self.transaction
            .execute("DELETE FROM repositories WHERE connection = ?1", [connection])?;
        let mut insert = self.transaction.prepare_cached(
            "INSERT INTO repositories (connection, position, path, default_branch) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (connection, path) DO NOTHING",
        )?;
        for (position, repository) in repositories.iter().enumerate() {
            insert.execute(params![
                connection,
                i64::try_from(position).unwrap_or(i64::MAX),
                repository.path,
                repository.default_branch
            ])?;
        }
        drop(insert);
        self.touch(Entity::Connection, connection.to_owned());
        Ok(())
    }
}

impl Reader<'_> {
    /// What `connection` lists, as cached; `None` when it was never listed.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub fn repositories(&self, connection: &str) -> Result<Option<RepositoryList>> {
        let Some(read_at) = self
            .connection
            .query_row(
                "SELECT read_at FROM repository_lists WHERE connection = ?1",
                [connection],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok(None);
        };
        let mut query = self
            .connection
            .prepare_cached("SELECT path, default_branch FROM repositories WHERE connection = ?1 ORDER BY position")?;
        let repositories = query
            .query_map([connection], |row| {
                Ok(ListedRepository {
                    path: row.get(0)?,
                    default_branch: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(Some(RepositoryList {
            repositories,
            read_at: Timestamp(read_at),
        }))
    }
}
