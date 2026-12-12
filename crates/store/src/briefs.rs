//! Briefs and their outcomes (migration 10, `sql/user/0010.sql`; failed calls in a row, 13). A new row of an item is added
//! when what its brief is asked from changes: a brief (the model's, or the rules' alone when no
//! model is asked), or an attempt that wrote none (`failure`: waiting for a call, a call that gave
//! no answer, an answer refused). The latest row is where the next call stands
//! ([`Reader::brief`]); the item's brief, the one shown, is its latest brief, never an attempt
//! after it ([`Reader::shown_brief`], #581): an attempt is shown only while the item has no
//! brief. A brief replaced by a newer one with no outcome is recorded as ignored.
//! [`Writer::prune_briefs`] removes the earlier ones the eval sets will not need.

use std::collections::HashMap;

use gargouille_model::{ItemKey, Timestamp};
use rusqlite::{OptionalExtension as _, params};

use crate::{Entity, Error, Reader, Result, Writer};

/// A brief to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBrief {
    /// The item.
    pub item: ItemKey,
    /// The item's update time it was written for.
    pub version: Timestamp,
    /// Of what it was asked from.
    pub fingerprint: String,
    /// What the rules found (`checks_failed`…).
    pub rule: Option<String>,
    /// Where it puts the item: `needs_you`, `handled`, `fyi`.
    pub group: Option<String>,
    /// The suggested actions, as JSON.
    pub actions: String,
    /// What the model wrote, once guarded; none: the rules' alone.
    pub written: Option<WrittenRow>,
    /// The call it cost (`llm_calls.call`).
    pub call: Option<i64>,
    /// Why the model's text is not here: `guard`, `call`, `budget`. Set, it is an attempt that
    /// wrote no brief: it does not replace the item's brief.
    pub failure: Option<String>,
    /// What the guard or the call said.
    pub rejected: Option<String>,
    /// How many calls failed in a row (`failure` is `call`), asked from the same fingerprint.
    pub call_failures: u32,
    /// When it was written.
    pub at: Timestamp,
}

/// What a model wrote, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenRow {
    /// One line.
    pub title: String,
    /// A sentence or two.
    pub body: String,
    /// Why it is here.
    pub why: String,
    /// The prompt's version.
    pub prompt_version: String,
    /// The provider's id.
    pub provider: String,
    /// The model's id.
    pub model: String,
}

/// A stored brief.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefRow {
    /// Its id.
    pub id: i64,
    /// The rest, as stored.
    pub item: ItemKey,
    /// The item's update time it was written for.
    pub version: Timestamp,
    /// Of what it was asked from.
    pub fingerprint: String,
    /// What the rules found.
    pub rule: Option<String>,
    /// Where it puts the item.
    pub group: Option<String>,
    /// The suggested actions, as JSON.
    pub actions: String,
    /// What the model wrote.
    pub written: Option<WrittenRow>,
    /// The call it cost.
    pub call: Option<i64>,
    /// Why the model's text is not here.
    pub failure: Option<String>,
    /// What the guard or the call said.
    pub rejected: Option<String>,
    /// How many calls failed in a row (`failure` is `call`), asked from the same fingerprint.
    pub call_failures: u32,
    /// When it was written.
    pub at: Timestamp,
}

/// What the user did with a brief, as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutcomeRow {
    /// Its id.
    pub id: i64,
    /// The brief.
    pub brief: i64,
    /// `accepted`, `edited`, `ignored`, `corrected`, `up`, `down`.
    pub kind: String,
    /// The action, the group moved to.
    pub detail: Option<String>,
    /// When.
    pub at: Timestamp,
}

/// The id of each item's brief shown, grouped by item: its latest brief (no `failure`), else its
/// latest attempt.
const SHOWN_IDS: &str =
    "SELECT COALESCE(MAX(CASE WHEN failure IS NULL THEN id END), MAX(id)) FROM briefs GROUP BY item";

const COLUMNS: &str = "id, item, version, fingerprint, rule, grp, actions, title, body, why, prompt_version, provider,
  model, call, failure, rejected, at, call_failures";

fn brief_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<BriefRow> {
    let title: Option<String> = row.get(7)?;
    let written = match title {
        Some(title) => Some(WrittenRow {
            title,
            body: row.get::<_, Option<String>>(8)?.unwrap_or_default(),
            why: row.get::<_, Option<String>>(9)?.unwrap_or_default(),
            prompt_version: row.get::<_, Option<String>>(10)?.unwrap_or_default(),
            provider: row.get::<_, Option<String>>(11)?.unwrap_or_default(),
            model: row.get::<_, Option<String>>(12)?.unwrap_or_default(),
        }),
        None => None,
    };
    let key: String = row.get(1)?;
    let item = key.parse().map_err(|error: gargouille_model::KeyError| {
        rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(error))
    })?;
    Ok(BriefRow {
        id: row.get(0)?,
        item,
        version: Timestamp(row.get(2)?),
        fingerprint: row.get(3)?,
        rule: row.get(4)?,
        group: row.get(5)?,
        actions: row.get(6)?,
        written,
        call: row.get(13)?,
        failure: row.get(14)?,
        rejected: row.get(15)?,
        at: Timestamp(row.get(16)?),
        call_failures: row.get(17)?,
    })
}

impl Writer<'_> {
    /// Adds `brief` as its item's latest. A brief (no `failure`) replaces the one shown: that one,
    /// when the model wrote it and the user did nothing with it, is recorded as ignored; an
    /// attempt replaces nothing. The item is touched ([`Entity::ItemState`]: what the user is told
    /// of it may have changed).
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn put_brief(&mut self, brief: &NewBrief) -> Result<i64> {
        let item = brief.item.to_string();
        let replaced: Option<(i64, bool)> = if brief.failure.is_none() {
            self.transaction
                .query_row(
                    "SELECT id, title IS NOT NULL FROM briefs WHERE item = ?1 AND failure IS NULL
                     ORDER BY id DESC LIMIT 1",
                    [&item],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .optional()?
        } else {
            None
        };
        if let Some((replaced, true)) = replaced {
            self.transaction.execute(
                "INSERT INTO outcomes (brief, kind, at)
                 SELECT ?1, 'ignored', ?2 WHERE NOT EXISTS (SELECT 1 FROM outcomes WHERE brief = ?1)",
                params![replaced, brief.at.0],
            )?;
        }
        let written = brief.written.as_ref();
        self.transaction.execute(
            "INSERT INTO briefs (item, version, fingerprint, rule, grp, actions, title, body, why, prompt_version,
               provider, model, call, failure, rejected, at, call_failures)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                item,
                brief.version.0,
                brief.fingerprint,
                brief.rule,
                brief.group,
                brief.actions,
                written.map(|written| &written.title),
                written.map(|written| &written.body),
                written.map(|written| &written.why),
                written.map(|written| &written.prompt_version),
                written.map(|written| &written.provider),
                written.map(|written| &written.model),
                brief.call,
                brief.failure,
                brief.rejected,
                brief.at.0,
                brief.call_failures,
            ],
        )?;
        let id = self.transaction.last_insert_rowid();
        self.touch(Entity::ItemState, item);
        Ok(id)
    }

    /// Brief `brief` still holds for its item at `version`: asked from the same, it is not
    /// written again. Its item is touched.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn brief_holds(&mut self, brief: i64, version: Timestamp) -> Result<()> {
        let item: Option<String> = self
            .transaction
            .query_row(
                "UPDATE briefs SET version = MAX(version, ?2) WHERE id = ?1 RETURNING item",
                params![brief, version.0],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(item) = item {
            self.touch(Entity::ItemState, item);
        }
        Ok(())
    }

    /// Removes the briefs the improvement loop's eval sets will not need, with their outcomes:
    /// a brief is kept when the user did something with it (any outcome but `ignored`: accepted,
    /// edited, corrected, rated), when it is its item's brief shown, or when it is one of its
    /// item's `keep` latest (those before the latest, what the user let be most recently). Returns
    /// how many went. Nothing the user is told changes: no item is touched.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn prune_briefs(&mut self, keep: usize) -> Result<usize> {
        let keep = i64::try_from(keep).unwrap_or(i64::MAX);
        let pruned = format!(
            "SELECT ranked.id FROM (
               SELECT id, ROW_NUMBER() OVER (PARTITION BY item ORDER BY id DESC) AS newer FROM briefs
             ) AS ranked
             WHERE ranked.newer > ?1
               AND ranked.id NOT IN ({SHOWN_IDS})
               AND NOT EXISTS (SELECT 1 FROM outcomes AS done WHERE done.brief = ranked.id AND done.kind <> 'ignored')"
        );
        // Only `ignored` outcomes go: the others keep their brief.
        self.transaction
            .execute(&format!("DELETE FROM outcomes WHERE brief IN ({pruned})"), [keep])?;
        let removed = self
            .transaction
            .execute(&format!("DELETE FROM briefs WHERE id IN ({pruned})"), [keep])?;
        Ok(removed)
    }

    /// Records what the user did with brief `brief`; its item is touched. Returns the outcome's
    /// id.
    ///
    /// # Errors
    ///
    /// When there is no such brief, or a statement fails.
    pub fn record_outcome(&mut self, brief: i64, kind: &str, detail: Option<&str>, at: Timestamp) -> Result<i64> {
        let item: Option<String> = self
            .transaction
            .query_row("SELECT item FROM briefs WHERE id = ?1", [brief], |row| row.get(0))
            .optional()?;
        let Some(item) = item else {
            return Err(Error::Unstorable {
                column: "outcomes.brief",
                reason: format!("no brief {brief}"),
            });
        };
        self.transaction.execute(
            "INSERT INTO outcomes (brief, kind, detail, at) VALUES (?1, ?2, ?3, ?4)",
            params![brief, kind, detail, at.0],
        )?;
        let id = self.transaction.last_insert_rowid();
        self.touch(Entity::ItemState, item);
        Ok(id)
    }

    /// Keeps what the user said was wrong, `what`, as the detail of the 👎 `outcome` (a `down`
    /// outcome, as [`Writer::record_outcome`] returned it); its item is touched.
    ///
    /// # Errors
    ///
    /// When `outcome` is not a 👎 (no such outcome, or of another kind), or a statement fails.
    pub fn explain_down(&mut self, outcome: i64, what: &str) -> Result<()> {
        let item: Option<String> = self
            .transaction
            .query_row(
                "SELECT briefs.item FROM outcomes JOIN briefs ON briefs.id = outcomes.brief
                 WHERE outcomes.id = ?1 AND outcomes.kind = 'down'",
                [outcome],
                |row| row.get(0),
            )
            .optional()?;
        let Some(item) = item else {
            return Err(Error::Unstorable {
                column: "outcomes.detail",
                reason: format!("outcome {outcome} is not a 👎"),
            });
        };
        self.transaction
            .execute("UPDATE outcomes SET detail = ?2 WHERE id = ?1", params![outcome, what])?;
        self.touch(Entity::ItemState, item);
        Ok(())
    }
}

impl Reader<'_> {
    /// Each item's latest row: where its next call stands (a brief, or an attempt after it).
    ///
    /// # Errors
    ///
    /// When a statement fails, or a stored key is not one.
    pub fn latest_briefs(&self) -> Result<HashMap<ItemKey, BriefRow>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM briefs WHERE id IN (SELECT MAX(id) FROM briefs GROUP BY item)"
        ))?;
        let rows = statement.query_map([], brief_row)?;
        let mut briefs = HashMap::new();
        for row in rows {
            let row = row?;
            briefs.insert(row.item.clone(), row);
        }
        Ok(briefs)
    }

    /// `key`'s latest row: where its next call stands (a brief, or an attempt after it).
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn brief(&self, key: &ItemKey) -> Result<Option<BriefRow>> {
        let row = self
            .connection
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM briefs WHERE item = ?1 ORDER BY id DESC LIMIT 1"
            ))?
            .query_row([key.to_string()], brief_row)
            .optional()?;
        Ok(row)
    }

    /// Each item's brief shown: its latest brief, else (none written yet) its latest attempt.
    ///
    /// # Errors
    ///
    /// When a statement fails, or a stored key is not one.
    pub fn shown_briefs(&self) -> Result<HashMap<ItemKey, BriefRow>> {
        let mut statement = self
            .connection
            .prepare_cached(&format!("SELECT {COLUMNS} FROM briefs WHERE id IN ({SHOWN_IDS})"))?;
        let rows = statement.query_map([], brief_row)?;
        let mut briefs = HashMap::new();
        for row in rows {
            let row = row?;
            briefs.insert(row.item.clone(), row);
        }
        Ok(briefs)
    }

    /// `key`'s brief shown: its latest brief, else (none written yet) its latest attempt.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn shown_brief(&self, key: &ItemKey) -> Result<Option<BriefRow>> {
        let row = self
            .connection
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM briefs WHERE item = ?1 ORDER BY failure IS NULL DESC, id DESC LIMIT 1"
            ))?
            .query_row([key.to_string()], brief_row)
            .optional()?;
        Ok(row)
    }

    /// `key`'s briefs, oldest first.
    ///
    /// # Errors
    ///
    /// When a statement fails, or a stored key is not one.
    pub fn item_briefs(&self, key: &ItemKey) -> Result<Vec<BriefRow>> {
        let mut statement = self
            .connection
            .prepare_cached(&format!("SELECT {COLUMNS} FROM briefs WHERE item = ?1 ORDER BY id"))?;
        let rows = statement.query_map([key.to_string()], brief_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What the user did with brief `brief`, in order.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn outcomes(&self, brief: i64) -> Result<Vec<OutcomeRow>> {
        let mut statement = self
            .connection
            .prepare_cached("SELECT id, brief, kind, detail, at FROM outcomes WHERE brief = ?1 ORDER BY id")?;
        let rows = statement.query_map([brief], |row| {
            Ok(OutcomeRow {
                id: row.get(0)?,
                brief: row.get(1)?,
                kind: row.get(2)?,
                detail: row.get(3)?,
                at: Timestamp(row.get(4)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// How many model calls of `role` were sent since `since` (a call's attempts count once).
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn llm_calls_since(&self, role: &str, since: Timestamp) -> Result<u64> {
        let count: i64 = self.connection.query_row(
            "SELECT COUNT(DISTINCT call) FROM llm_calls WHERE role = ?1 AND at >= ?2",
            params![role, since.0],
            |row| row.get(0),
        )?;
        Ok(u64::try_from(count).unwrap_or(0))
    }
}
