//! Sessions working in git: the worktree each runs in, and the items linked to it or offered for
//! linking (migration 7, `sql/user/0007.sql`; their order, migration 15): the pull or merge
//! requests its turns opened or pushed, any item the user linked, those it was started with.

use std::path::{Path, PathBuf};

use gargouille_model::agent::{LinkFound, LinkState, SessionKey, SessionLink, Worktree};
use gargouille_model::{ItemKey, Timestamp};
use rusqlite::{OptionalExtension as _, params};

use crate::{Entity, Error, Reader, Result, Writer};

impl Writer<'_> {
    /// Stores where session `key` works in git, replacing what was. A worktree Gargouille created
    /// is never the clone itself (it goes with the session): refused.
    ///
    /// # Errors
    ///
    /// When a path is not UTF-8, a created worktree is its clone, or a statement fails.
    pub fn set_session_worktree(&mut self, key: SessionKey, worktree: &Worktree) -> Result<()> {
        self.transaction.execute(
            "INSERT INTO session_worktrees (session, path, clone, branch, created, connection, repository)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (session) DO UPDATE SET path = ?2, clone = ?3, branch = ?4, created = ?5,
               connection = ?6, repository = ?7",
            params![
                key.0,
                text(&worktree.path, "session_worktrees.path")?,
                text(&worktree.clone, "session_worktrees.clone")?,
                worktree.branch,
                worktree.created,
                worktree.connection,
                worktree.repository,
            ],
        )?;
        self.touch(Entity::Session, key.0.to_string());
        Ok(())
    }

    /// Offers `found` for linking to session `key`: those new to it are stored suggested, the
    /// session's change published; one already offered, linked or dismissed is left as it is.
    /// The items new to it, in order.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn suggest_links(
        &mut self,
        key: SessionKey,
        found: &[(ItemKey, LinkFound)],
        now: Timestamp,
    ) -> Result<Vec<ItemKey>> {
        let mut new = Vec::new();
        let mut insert = self.transaction.prepare_cached(
            "INSERT INTO session_links (session, item, state, found, at)
             SELECT ?1, ?2, 'suggested', ?3, ?4 WHERE EXISTS (SELECT 1 FROM sessions WHERE id = ?1)
             ON CONFLICT (session, item) DO NOTHING",
        )?;
        for (item, how) in found {
            if insert.execute(params![key.0, item.to_string(), how.as_str(), now.0])? > 0 {
                new.push(item.clone());
            }
        }
        drop(insert);
        if !new.is_empty() {
            self.touch(Entity::Session, key.0.to_string());
        }
        Ok(new)
    }

    /// The user's choice for `item` of session `key`: linked or dismissed (`found` when it was
    /// never offered). False when there is no such session.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn set_link(
        &mut self,
        key: SessionKey,
        item: &ItemKey,
        state: LinkState,
        found: LinkFound,
        now: Timestamp,
    ) -> Result<bool> {
        let changed = self.transaction.execute(
            "INSERT INTO session_links (session, item, state, found, at)
             SELECT ?1, ?2, ?3, ?4, ?5 WHERE EXISTS (SELECT 1 FROM sessions WHERE id = ?1)
             ON CONFLICT (session, item) DO UPDATE SET state = ?3, at = ?5 WHERE state IS NOT ?3",
            params![key.0, item.to_string(), state.as_str(), found.as_str(), now.0],
        )? > 0;
        if changed {
            self.touch(Entity::Session, key.0.to_string());
            return Ok(true);
        }
        Ok(self
            .transaction
            .query_row("SELECT 1 FROM sessions WHERE id = ?1", [key.0], |_| Ok(()))
            .optional()?
            .is_some())
    }
}

impl Writer<'_> {
    /// Links `items` to session `key`, which was started with them (chosen together by the user),
    /// keeping their order. False when there is no such session.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn link_from_start(&mut self, key: SessionKey, items: &[ItemKey], now: Timestamp) -> Result<bool> {
        let mut stored = true;
        for (position, item) in items.iter().enumerate() {
            stored &= self.set_link(key, item, LinkState::Linked, LinkFound::User, now)?;
            self.transaction.execute(
                "UPDATE session_links SET position = ?3 WHERE session = ?1 AND item = ?2",
                params![key.0, item.to_string(), i64::try_from(position).unwrap_or(i64::MAX)],
            )?;
        }
        Ok(stored)
    }
}

impl Reader<'_> {
    /// Where session `key` works in git; `None` when it does not (or is not stored).
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn session_worktree(&self, key: SessionKey) -> Result<Option<Worktree>> {
        self.connection
            .prepare_cached(
                "SELECT path, clone, branch, created, connection, repository FROM session_worktrees WHERE session = ?1",
            )?
            .query_row([key.0], |row| {
                Ok(Worktree {
                    path: PathBuf::from(row.get::<_, String>(0)?),
                    clone: PathBuf::from(row.get::<_, String>(1)?),
                    branch: row.get(2)?,
                    created: row.get(3)?,
                    connection: row.get(4)?,
                    repository: row.get(5)?,
                })
            })
            .optional()
            .map_err(Error::from)
    }

    /// The items linked to session `key`, or offered or dismissed: those it was started with
    /// first, in the order chosen ([`Writer::link_from_start`]), then the others by item.
    ///
    /// # Errors
    ///
    /// When a statement fails, or a stored value does not read back.
    pub fn session_links(&self, key: SessionKey) -> Result<Vec<SessionLink>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT item, state, found, at FROM session_links WHERE session = ?1
                 ORDER BY position IS NULL, position, item",
        )?;
        let rows = statement.query_map([key.0], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })?;
        rows.map(|row| {
            let (item, state, found, at) = row?;
            let corrupt = |column: &'static str, value: &str| Error::Corrupt {
                column,
                reason: format!("{value:?}"),
            };
            Ok(SessionLink {
                item: item.parse().map_err(|_| corrupt("session_links.item", &item))?,
                state: state.parse().map_err(|()| corrupt("session_links.state", &state))?,
                found: found.parse().map_err(|()| corrupt("session_links.found", &found))?,
                at: Timestamp(at),
            })
        })
        .collect()
    }

    /// The items session `key` was started with, in the order chosen ([`Writer::link_from_start`]),
    /// whatever became of their links since.
    ///
    /// # Errors
    ///
    /// When the statement fails, or a stored key does not read back.
    pub fn started_with(&self, key: SessionKey) -> Result<Vec<ItemKey>> {
        let mut statement = self.connection.prepare_cached(
            "SELECT item FROM session_links WHERE session = ?1 AND position IS NOT NULL ORDER BY position",
        )?;
        let items = statement.query_map([key.0], |row| row.get::<_, String>(0))?;
        items
            .map(|item| {
                let item = item?;
                item.parse().map_err(|_| Error::Corrupt {
                    column: "session_links.item",
                    reason: format!("{item:?}"),
                })
            })
            .collect()
    }

    /// The entry (its `seq`) of session `key`'s last prompt, the user's: a turn is what came
    /// after it.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn last_user_message(&self, key: SessionKey) -> Result<Option<i64>> {
        self.connection
            .prepare_cached(
                "SELECT seq FROM session_entries WHERE session = ?1 AND kind = 'message' AND role = 'user'
                 ORDER BY seq DESC LIMIT 1",
            )?
            .query_row([key.0], |row| row.get(0))
            .optional()
            .map_err(Error::from)
    }
}

/// `path` as stored: UTF-8, or refused.
fn text<'p>(path: &'p Path, column: &'static str) -> Result<&'p str> {
    path.to_str().ok_or_else(|| Error::Unstorable {
        column,
        reason: format!("{} is not UTF-8", path.display()),
    })
}
