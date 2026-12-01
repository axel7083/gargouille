use gargouille_model::{Care, Item, ItemKey, ItemState, ItemType, Label, Reason, Revision, Timestamp};
use rusqlite::{Connection, OptionalExtension as _, Row};

use crate::{Change, Entity, Error, Result};

/// Reads, on a read connection ([`crate::Store::read`]).
#[derive(Debug)]
pub struct Reader<'a> {
    connection: &'a Connection,
}

/// What the user decided about an item.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserState {
    /// When it was marked done.
    pub done_at: Option<Timestamp>,
    /// The item's update time when it was marked done.
    pub done_version: Option<Timestamp>,
    /// The user's own verdict, if they gave one.
    pub care: Option<Care>,
    /// When the user read it.
    pub read_at: Option<Timestamp>,
}

impl UserState {
    /// Whether the item is still done: marked done, and not changed by its source since.
    #[must_use]
    pub fn is_done(&self, updated_at: Timestamp) -> bool {
        match (self.done_at, self.done_version) {
            (Some(_), Some(version)) => updated_at <= version,
            (Some(_), None) => true,
            (None, _) => false,
        }
    }
}

/// An entry of a feed, with what the user decided about its item.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedRow {
    /// The item.
    pub item: Item,
    /// Why it is in the feed.
    pub reason: Option<Reason>,
    /// Whether the source considers it unread.
    pub unread: bool,
    /// The source's id for the entry (to mark it done there).
    pub thread: Option<String>,
    /// What the user decided.
    pub state: UserState,
}

pub(crate) fn revision(connection: &Connection) -> Result<Revision> {
    let text: String = connection.query_row("SELECT value FROM meta WHERE name = 'revision'", [], |row| row.get(0))?;
    text.parse()
        .map(Revision)
        .map_err(|error: std::num::ParseIntError| Error::Corrupt {
            column: "meta.revision",
            reason: error.to_string(),
        })
}

const ITEM_COLUMNS: &str = "items.key, items.connection, items.item_type, items.title, items.state, items.url,
     items.author, items.author_is_bot, items.created_at, items.updated_at, items.ext";

const STATE_COLUMNS: &str = "item_state.done_at, item_state.done_version, item_state.care, item_state.read_at";

impl<'a> Reader<'a> {
    pub(crate) fn new(connection: &'a Connection) -> Self {
        Self { connection }
    }

    /// The store's current revision.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub fn revision(&self) -> Result<Revision> {
        revision(self.connection)
    }

    /// An item, if it is cached.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn item(&self, key: &ItemKey) -> Result<Option<Item>> {
        let item = self
            .connection
            .query_row(
                &format!("SELECT {ITEM_COLUMNS} FROM items WHERE key = ?1"),
                [key.to_string()],
                |row| Ok(item_from(row, 0)),
            )
            .optional()?;
        item.map(|item| self.with_labels(item?)).transpose()
    }

    /// What the user decided about `key` (default when nothing).
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn user_state(&self, key: &ItemKey) -> Result<UserState> {
        let state = self
            .connection
            .query_row(
                &format!("SELECT {STATE_COLUMNS} FROM item_state WHERE key = ?1"),
                [key.to_string()],
                |row| Ok(state_from(row, 0)),
            )
            .optional()?;
        Ok(state.transpose()?.unwrap_or_default())
    }

    /// The entries of `feed`, most recently updated first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn feed(&self, feed: &str) -> Result<Vec<FeedRow>> {
        let mut statement = self.connection.prepare(&format!(
            "SELECT {ITEM_COLUMNS}, feed_items.reason, feed_items.unread, feed_items.thread, {STATE_COLUMNS}
             FROM feed_items JOIN items ON items.key = feed_items.key
             LEFT JOIN item_state ON item_state.key = items.key
             WHERE feed_items.feed = ?1
             ORDER BY items.updated_at DESC"
        ))?;
        let rows = statement.query_map([feed], |row| {
            let reason: Option<String> = row.get(11)?;
            Ok((
                item_from(row, 0),
                reason,
                row.get::<_, bool>(12)?,
                row.get::<_, Option<String>>(13)?,
                state_from(row, 14),
            ))
        })?;
        let mut feed_rows = Vec::new();
        for row in rows {
            let (item, reason, unread, thread, state) = row?;
            feed_rows.push(FeedRow {
                item: self.with_labels(item?)?,
                reason: reason.map(|reason| parse(&reason, "feed_items.reason")).transpose()?,
                unread,
                thread,
                state: state?,
            });
        }
        Ok(feed_rows)
    }

    /// What changed after `revision`, in order: how a second process (or a late reader) catches up.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn changes_since(&self, revision: Revision) -> Result<Vec<(Revision, Change)>> {
        let mut statement = self
            .connection
            .prepare("SELECT rev, entity, key FROM changes WHERE rev > ?1 ORDER BY rev")?;
        let rows = statement.query_map([revision.0], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (rev, entity, key) = row?;
            let entity = Entity::parse(&entity).ok_or_else(|| Error::Corrupt {
                column: "changes.entity",
                reason: entity.clone(),
            })?;
            Ok((Revision(rev), Change { entity, key }))
        })
        .collect()
    }

    fn with_labels(&self, mut item: Item) -> Result<Item> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT name, color FROM item_labels WHERE key = ?1 ORDER BY name")?;
        item.labels = statement
            .query_map([item.key.to_string()], |row| {
                Ok(Label {
                    name: row.get(0)?,
                    color: row.get(1)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(item)
    }
}

/// Reads the item columns starting at `at` (see [`ITEM_COLUMNS`]); labels come separately.
fn item_from(row: &Row<'_>, at: usize) -> Result<Item> {
    let key: String = row.get(at)?;
    let item_type: String = row.get(at + 2)?;
    let state: String = row.get(at + 4)?;
    let ext: Option<String> = row.get(at + 10)?;
    Ok(Item {
        key: key
            .parse()
            .map_err(|error: gargouille_model::KeyError| Error::Corrupt {
                column: "items.key",
                reason: error.to_string(),
            })?,
        connection: row.get(at + 1)?,
        item_type: parse::<ItemType>(&item_type, "items.item_type")?,
        title: row.get(at + 3)?,
        state: parse::<ItemState>(&state, "items.state")?,
        url: row.get(at + 5)?,
        author: row.get(at + 6)?,
        author_is_bot: row.get(at + 7)?,
        created_at: row.get::<_, Option<i64>>(at + 8)?.map(Timestamp),
        updated_at: Timestamp(row.get(at + 9)?),
        labels: Vec::new(),
        ext: ext
            .map(|ext| serde_json::from_str(&ext))
            .transpose()
            .map_err(|error| Error::Corrupt {
                column: "items.ext",
                reason: error.to_string(),
            })?,
    })
}

/// Reads the state columns starting at `at` (see [`STATE_COLUMNS`]); all `NULL` without a row.
fn state_from(row: &Row<'_>, at: usize) -> Result<UserState> {
    let care: Option<String> = row.get(at + 2)?;
    Ok(UserState {
        done_at: row.get::<_, Option<i64>>(at)?.map(Timestamp),
        done_version: row.get::<_, Option<i64>>(at + 1)?.map(Timestamp),
        care: care.map(|care| parse::<Care>(&care, "item_state.care")).transpose()?,
        read_at: row.get::<_, Option<i64>>(at + 3)?.map(Timestamp),
    })
}

fn parse<T: std::str::FromStr>(text: &str, column: &'static str) -> Result<T> {
    text.parse().map_err(|_| Error::Corrupt {
        column,
        reason: format!("unknown value {text:?}"),
    })
}
