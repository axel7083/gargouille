//! Sessions with coding agents and their transcripts (user data, `sql/user/0003.sql`).
//!
//! A session's updates are folded into its transcript as they arrive ([`Writer::apply_update`]):
//! a message chunk grows its message (the last message of its role and id: ACP starts a new
//! message when the id changes; without ids, a chunk continues the transcript's last entry only),
//! a tool call, a plan and a compaction are one entry each, patched or replaced, a permission
//! request or a question one entry with its answer and how it closed. Config options, commands and
//! usage keep their latest value only. A change of an entry touches
//! [`Entity::Transcript`] and [`Entity::Session`]
//! (lists sort by `updated_at`); a change of the session's row only the latter.
//!
//! Updates about a session that is no longer stored (deleted meanwhile) are dropped.

use std::path::{Path, PathBuf};

use gargouille_model::agent::{
    CloseReason, Command, CompactionStatus, ConfigOption, Cost, Entry, MessageRole, Patch, PermissionAnswer,
    QuestionAnswer, RequestId, SessionAbout, SessionId, SessionKey, SessionState, SessionStatus, SessionSummary,
    SummaryContent, SystemPromptSent, ToolCall, Transcript, TranscriptEntry, Update, Usage,
};
use gargouille_model::{ItemKey, Timestamp};
use rusqlite::{OptionalExtension as _, Row, params};

use crate::read::parse;
use crate::{Entity, Error, Reader, Result, Writer};

/// A session to store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewSession<'a> {
    /// Its agent's id in `agents.toml`.
    pub agent: &'a str,
    /// The agent's id for it.
    pub agent_session: &'a SessionId,
    /// Its folder, absolute.
    pub folder: &'a Path,
    /// The directories the agent may work in besides the folder, absolute, in order.
    pub additional_directories: &'a [PathBuf],
    /// What it is about.
    pub about: Option<&'a SessionAbout>,
    /// The agent's title for it, when known (an imported session).
    pub agent_title: Option<&'a str>,
    /// The system prompt it starts with.
    pub system_prompt: Option<&'a str>,
    /// How the system prompt reached the agent, when it already did.
    pub system_prompt_sent: Option<SystemPromptSent>,
    /// Whether an agent is attached.
    pub status: SessionStatus,
    /// When it was created.
    pub created_at: Timestamp,
    /// When it was last active (`created_at` for a new one).
    pub updated_at: Timestamp,
}

const SUMMARY_COLUMNS: &str = "id, agent, agent_session, folder, additional_directories, about_kind, about, title,
     agent_title, created_at, updated_at, last_message_at, done_at, unread, system_prompt, system_prompt_sent, status";

fn kind_of(entry: &Entry) -> &'static str {
    match entry {
        Entry::Message { .. } => "message",
        Entry::ToolCall(_) => "tool_call",
        Entry::Plan { .. } => "plan",
        Entry::Permission { .. } => "permission",
        Entry::Question { .. } => "question",
        Entry::Notice { .. } => "notice",
        Entry::Compaction { .. } => "compaction",
    }
}

fn role_str(role: MessageRole) -> &'static str {
    match role {
        MessageRole::User => "user",
        MessageRole::Agent => "agent",
        MessageRole::Thought => "thought",
    }
}

fn role_from(text: &str) -> Result<MessageRole> {
    match text {
        "user" => Ok(MessageRole::User),
        "agent" => Ok(MessageRole::Agent),
        "thought" => Ok(MessageRole::Thought),
        other => Err(Error::Corrupt {
            column: "session_entries.role",
            reason: format!("unknown value {other:?}"),
        }),
    }
}

fn path_text<'p>(path: &'p Path, column: &'static str) -> Result<&'p str> {
    path.to_str().ok_or_else(|| Error::Unstorable {
        column,
        reason: format!("{} is not UTF-8", path.display()),
    })
}

fn to_json<T: serde::Serialize>(value: &T, column: &'static str) -> Result<String> {
    serde_json::to_string(value).map_err(|error| Error::Unstorable {
        column,
        reason: error.to_string(),
    })
}

fn from_json<T: serde::de::DeserializeOwned>(text: &str, column: &'static str) -> Result<T> {
    serde_json::from_str(text).map_err(|error| Error::Corrupt {
        column,
        reason: error.to_string(),
    })
}

impl Writer<'_> {
    /// Stores a new session; returns its key.
    ///
    /// # Errors
    ///
    /// [`Error::Unstorable`] for a path that is not UTF-8; a statement failing, as when the agent's
    /// session is already stored.
    pub fn create_session(&mut self, session: &NewSession<'_>) -> Result<SessionKey> {
        let directories = session
            .additional_directories
            .iter()
            .map(|path| path_text(path, "sessions.additional_directories"))
            .collect::<Result<Vec<_>>>()?;
        let (about_kind, about) = match session.about {
            Some(SessionAbout::Item(key)) => (Some("item"), Some(key.to_string())),
            None => (None, None),
        };
        let system_prompt = session.system_prompt.filter(|prompt| !prompt.trim().is_empty());
        self.transaction.execute(
            "INSERT INTO sessions (agent, agent_session, folder, additional_directories, about_kind, about, agent_title,
                                   created_at, updated_at, system_prompt, system_prompt_sent, status, rev)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            params![
                session.agent,
                session.agent_session.0,
                path_text(session.folder, "sessions.folder")?,
                to_json(&directories, "sessions.additional_directories")?,
                about_kind,
                about,
                session.agent_title,
                session.created_at.0,
                session.updated_at.0,
                system_prompt,
                system_prompt.and(session.system_prompt_sent).map(SystemPromptSent::as_str),
                session.status.as_str(),
                self.revision.0,
            ],
        )?;
        let key = SessionKey(self.transaction.last_insert_rowid());
        self.touch(Entity::Session, key.0.to_string());
        Ok(key)
    }

    /// Updates columns of session `key` with `set` (SQL, `?1` is the key, then `values`), when it
    /// changes something; touches the session then. Returns whether the session is stored.
    fn update_session(
        &mut self,
        key: SessionKey,
        set: &str,
        when: &str,
        values: &[&dyn rusqlite::ToSql],
    ) -> Result<bool> {
        if !self.has_session(key)? {
            return Ok(false);
        }
        let mut all: Vec<&dyn rusqlite::ToSql> = vec![&key.0];
        all.extend_from_slice(values);
        let changed = self.transaction.execute(
            &format!("UPDATE sessions SET {set} WHERE id = ?1 AND ({when})"),
            all.as_slice(),
        )?;
        if changed > 0 {
            self.transaction.execute(
                "UPDATE sessions SET rev = ?2 WHERE id = ?1",
                params![key.0, self.revision.0],
            )?;
            self.touch(Entity::Session, key.0.to_string());
        }
        Ok(true)
    }

    /// The stored session of `agent` the agent names `agent_session`, if any.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub fn session_by_agent(&self, agent: &str, agent_session: &SessionId) -> Result<Option<SessionKey>> {
        Ok(self
            .transaction
            .query_row(
                "SELECT id FROM sessions WHERE agent = ?1 AND agent_session = ?2",
                params![agent, agent_session.0],
                |row| row.get(0).map(SessionKey),
            )
            .optional()?)
    }

    fn has_session(&self, key: SessionKey) -> Result<bool> {
        Ok(self
            .transaction
            .prepare_cached("SELECT 1 FROM sessions WHERE id = ?1")?
            .query_row([key.0], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// The user's title for session `key`; `None` or blank goes back to the agent's. Returns
    /// whether the session is stored.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn rename_session(&mut self, key: SessionKey, title: Option<&str>, now: Timestamp) -> Result<bool> {
        let title = title.map(str::trim).filter(|title| !title.is_empty());
        self.update_session(key, "title = ?2, updated_at = ?3", "title IS NOT ?2", &[&title, &now.0])
    }

    /// Marks session `key` done, or not. Returns whether the session is stored.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn set_session_done(&mut self, key: SessionKey, done: bool, now: Timestamp) -> Result<bool> {
        if done {
            self.update_session(key, "done_at = ?2", "done_at IS NULL", &[&now.0])
        } else {
            self.update_session(key, "done_at = NULL", "done_at IS NOT NULL", &[])
        }
    }

    /// Marks session `key` unread, or read. Returns whether the session is stored.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn set_session_unread(&mut self, key: SessionKey, unread: bool) -> Result<bool> {
        self.update_session(key, "unread = ?2", "unread IS NOT ?2", &[&unread])
    }

    /// Sets whether an agent is attached to session `key`. Returns whether the session is stored.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn set_session_status(&mut self, key: SessionKey, status: SessionStatus, now: Timestamp) -> Result<bool> {
        self.update_session(
            key,
            "status = ?2, updated_at = ?3",
            "status IS NOT ?2",
            &[&status.as_str(), &now.0],
        )
    }

    /// Claims the sending of session `key`'s system prompt before its first prompt's text: true
    /// once only, when it has one that has not reached the agent yet (it is then recorded as
    /// [`SystemPromptSent::Prompt`]).
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn claim_system_prompt(&mut self, key: SessionKey) -> Result<bool> {
        let claimed = self.transaction.execute(
            "UPDATE sessions SET system_prompt_sent = 'prompt', rev = ?2
             WHERE id = ?1 AND system_prompt IS NOT NULL AND system_prompt_sent IS NULL",
            params![key.0, self.revision.0],
        )? > 0;
        if claimed {
            self.touch(Entity::Session, key.0.to_string());
        }
        Ok(claimed)
    }

    /// Deletes session `key` and its transcript. Returns whether it was stored.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn delete_session(&mut self, key: SessionKey) -> Result<bool> {
        let deleted = self
            .transaction
            .execute("DELETE FROM sessions WHERE id = ?1", [key.0])?
            > 0;
        if deleted {
            self.touch(Entity::Session, key.0.to_string());
            self.touch(Entity::Transcript, key.0.to_string());
        }
        Ok(deleted)
    }

    /// Every open session becomes detached (no agent runs: Gargouille just started), and what its
    /// agent asked that still waited is closed ([`CloseReason::Stopped`]). Returns the sessions
    /// detached.
    ///
    /// # Errors
    ///
    /// When a statement fails or a stored entry is corrupt.
    pub fn detach_open_sessions(&mut self, now: Timestamp) -> Result<Vec<SessionKey>> {
        let keys: Vec<SessionKey> = self
            .transaction
            .prepare("SELECT id FROM sessions WHERE status = 'open' ORDER BY id")?
            .query_map([], |row| row.get(0).map(SessionKey))?
            .collect::<rusqlite::Result<_>>()?;
        for key in &keys {
            self.set_session_status(*key, SessionStatus::Detached, now)?;
        }
        let waiting: Vec<(i64, i64, String)> = self
            .transaction
            .prepare(
                "SELECT session, seq, content FROM session_entries
                 WHERE kind IN ('permission','question') AND COALESCE(json_extract(content, '$.permission.closed'), json_extract(content, '$.question.closed')) IS NULL",
            )?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (session, seq, content) in waiting {
            let mut entry: Entry = from_json(&content, "session_entries.content")?;
            if close_request(&mut entry, CloseReason::Stopped) {
                self.put_entry(SessionKey(session), seq, &entry, now)?;
            }
        }
        Ok(keys)
    }

    /// Adds the user's prompt to session `key`'s transcript, as they wrote it.
    ///
    /// # Errors
    ///
    /// When a statement fails.
    pub fn add_user_message(&mut self, key: SessionKey, text: &str, now: Timestamp) -> Result<()> {
        if self.has_session(key)? {
            self.insert_message(key, MessageRole::User, None, text, now)?;
        }
        Ok(())
    }

    /// Records the user's answer to permission request `id` of session `key`.
    ///
    /// # Errors
    ///
    /// When a statement fails or the stored entry is corrupt.
    pub fn record_permission_answer(
        &mut self,
        key: SessionKey,
        id: RequestId,
        answer: &PermissionAnswer,
        now: Timestamp,
    ) -> Result<()> {
        self.patch_request(key, "permission", id, now, |entry| {
            if let Entry::Permission { answer: stored, .. } = entry {
                *stored = Some(answer.clone());
            }
        })
    }

    /// Records the user's answer to question `id` of session `key`.
    ///
    /// # Errors
    ///
    /// When a statement fails or the stored entry is corrupt.
    pub fn record_question_answer(
        &mut self,
        key: SessionKey,
        id: RequestId,
        answer: &QuestionAnswer,
        now: Timestamp,
    ) -> Result<()> {
        self.patch_request(key, "question", id, now, |entry| {
            if let Entry::Question { answer: stored, .. } = entry {
                *stored = Some(answer.clone());
            }
        })
    }

    /// Folds `update`, told by session `key`'s agent at `now`, into the session (see the module).
    /// Nothing happens when the session is not stored.
    ///
    /// # Errors
    ///
    /// When a statement fails or a stored entry is corrupt.
    pub fn apply_update(&mut self, key: SessionKey, update: &Update, now: Timestamp) -> Result<()> {
        if !self.has_session(key)? {
            return Ok(());
        }
        match update {
            Update::Message(chunk) => self.add_chunk(key, chunk.role, chunk.id.as_deref(), &chunk.text, now),
            Update::ToolCall(call) => self.patch_tool_call(key, call, now),
            Update::Plan { id, plan } => {
                let entry = Entry::Plan {
                    id: id.clone(),
                    plan: plan.clone(),
                };
                match self.latest(key, "plan", id)? {
                    Some((seq, _)) => self.put_entry(key, seq, &entry, now),
                    None => self.insert_entry(key, Some(id), &entry, now),
                }
            }
            Update::PlanRemoved { id } => {
                if let Some((seq, _)) = self.latest(key, "plan", id)? {
                    self.transaction.execute(
                        "DELETE FROM session_entries WHERE session = ?1 AND seq = ?2",
                        params![key.0, seq],
                    )?;
                    self.entries_changed(key, now)?;
                }
                Ok(())
            }
            Update::Notice {
                severity,
                title,
                description,
            } => {
                let entry = Entry::Notice {
                    severity: severity.clone(),
                    title: title.clone(),
                    description: description.clone(),
                };
                self.insert_entry(key, None, &entry, now)
            }
            Update::PermissionRequested(request) => {
                let entry = Entry::Permission {
                    request: request.clone(),
                    answer: None,
                    closed: None,
                };
                self.insert_entry(key, Some(&request.id.0.to_string()), &entry, now)?;
                self.set_session_unread(key, true).map(drop)
            }
            Update::QuestionAsked(question) => {
                let entry = Entry::Question {
                    question: question.clone(),
                    answer: None,
                    closed: None,
                };
                self.insert_entry(key, Some(&question.id.0.to_string()), &entry, now)?;
                self.set_session_unread(key, true).map(drop)
            }
            Update::RequestClosed { id, why } => {
                for kind in ["permission", "question"] {
                    self.patch_request(key, kind, *id, now, |entry| {
                        close_request(entry, *why);
                    })?;
                }
                Ok(())
            }
            told => self.apply_told(key, told, now),
        }
    }

    /// What `apply_update` folds into the session's row or patched entries: the latest config
    /// options, commands and usage, compactions, the title, the state.
    fn apply_told(&mut self, key: SessionKey, update: &Update, now: Timestamp) -> Result<()> {
        match update {
            Update::ConfigOptions(options) => {
                let options = to_json(options, "sessions.config_options")?;
                self.latest_state(key, "config_options = ?2", "config_options IS NOT ?2", &[&options])
            }
            Update::Commands(commands) => {
                let commands = to_json(commands, "sessions.commands")?;
                self.latest_state(key, "commands = ?2", "commands IS NOT ?2", &[&commands])
            }
            Update::Usage { used, size, cost } => {
                let (used, size) = (
                    i64::try_from(*used).unwrap_or(i64::MAX),
                    i64::try_from(*size).unwrap_or(i64::MAX),
                );
                let (amount, currency) = (
                    cost.as_ref().map(|cost| cost.amount),
                    cost.as_ref().map(|cost| &cost.currency),
                );
                self.latest_state(
                    key,
                    "usage_used = ?2, usage_size = ?3, cost_amount = ?4, cost_currency = ?5",
                    "(usage_used, usage_size, cost_amount, cost_currency) IS NOT (?2, ?3, ?4, ?5)",
                    &[&used, &size, &amount, &currency],
                )
            }
            Update::Compaction {
                id,
                status,
                summary,
                error,
            } => self.patch_compaction(key, id, now, |stored_status, stored_summary, stored_error| {
                *stored_status = status.clone();
                apply_patch(stored_summary, summary, Vec::new);
                let mut kept = stored_error.take();
                apply_patch_option(&mut kept, error);
                *stored_error = kept;
            }),
            Update::CompactionSummary { id, content } => {
                self.patch_compaction(key, id, now, |_, summary, _| summary.push(content.clone()))
            }
            Update::SessionInfo { title, .. } => match title {
                Patch::Unchanged => Ok(()),
                Patch::Cleared => self
                    .update_session(
                        key,
                        "agent_title = NULL, updated_at = ?2",
                        "agent_title IS NOT NULL",
                        &[&now.0],
                    )
                    .map(drop),
                Patch::Set(title) => self
                    .update_session(
                        key,
                        "agent_title = ?2, updated_at = ?3",
                        "agent_title IS NOT ?2",
                        &[title, &now.0],
                    )
                    .map(drop),
            },
            Update::State(SessionState::Idle { .. } | SessionState::RequiresAction) => {
                self.set_session_unread(key, true).map(drop)
            }
            Update::State(SessionState::Running | SessionState::Unknown)
            | Update::Other
            | Update::Message(_)
            | Update::ToolCall(_)
            | Update::Plan { .. }
            | Update::PlanRemoved { .. }
            | Update::Notice { .. }
            | Update::PermissionRequested(_)
            | Update::QuestionAsked(_)
            | Update::RequestClosed { .. } => Ok(()),
        }
    }

    /// The latest of what the agent tells about session `key` changed: its transcript.
    fn latest_state(&mut self, key: SessionKey, set: &str, when: &str, values: &[&dyn rusqlite::ToSql]) -> Result<()> {
        let mut all: Vec<&dyn rusqlite::ToSql> = vec![&key.0];
        all.extend_from_slice(values);
        let changed = self.transaction.execute(
            &format!("UPDATE sessions SET {set} WHERE id = ?1 AND ({when})"),
            all.as_slice(),
        )?;
        if changed > 0 {
            self.touch(Entity::Transcript, key.0.to_string());
        }
        Ok(())
    }

    /// A chunk of a message: appended to the message it continues, else a new one.
    fn add_chunk(
        &mut self,
        key: SessionKey,
        role: MessageRole,
        id: Option<&str>,
        text: &str,
        now: Timestamp,
    ) -> Result<()> {
        // With an id, the session's last message, whatever came since (a tool call); without,
        // the transcript's last entry only.
        let last: Option<(i64, String, Option<String>, Option<String>)> = self
            .transaction
            .prepare_cached(if id.is_some() {
                "SELECT seq, kind, role, ref FROM session_entries WHERE session = ?1 AND kind = 'message'
                 ORDER BY seq DESC LIMIT 1"
            } else {
                "SELECT seq, kind, role, ref FROM session_entries WHERE session = ?1 ORDER BY seq DESC LIMIT 1"
            })?
            .query_row([key.0], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))
            .optional()?;
        match last {
            Some((seq, kind, Some(last_role), last_id))
                if kind == "message" && last_role == role_str(role) && last_id.as_deref() == id =>
            {
                self.transaction
                    .prepare_cached(
                        "UPDATE session_entries SET text = text || ?3, updated_at = ?4 WHERE session = ?1 AND seq = ?2",
                    )?
                    .execute(params![key.0, seq, text, now.0])?;
                self.message_said(key, now)
            }
            _ => self.insert_message(key, role, id, text, now),
        }
    }

    fn insert_message(
        &mut self,
        key: SessionKey,
        role: MessageRole,
        id: Option<&str>,
        text: &str,
        now: Timestamp,
    ) -> Result<()> {
        self.transaction
            .prepare_cached(
                "INSERT INTO session_entries (session, seq, kind, ref, role, text, at, updated_at)
                 VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM session_entries WHERE session = ?1), 'message',
                         ?2, ?3, ?4, ?5, ?5)",
            )?
            .execute(params![key.0, id, role_str(role), text, now.0])?;
        self.message_said(key, now)
    }

    fn message_said(&mut self, key: SessionKey, now: Timestamp) -> Result<()> {
        self.transaction
            .prepare_cached("UPDATE sessions SET last_message_at = ?2 WHERE id = ?1")?
            .execute(params![key.0, now.0])?;
        self.entries_changed(key, now)
    }

    /// An entry of session `key` changed at `now`.
    fn entries_changed(&mut self, key: SessionKey, now: Timestamp) -> Result<()> {
        self.transaction
            .prepare_cached("UPDATE sessions SET updated_at = ?2, rev = ?3 WHERE id = ?1")?
            .execute(params![key.0, now.0, self.revision.0])?;
        self.touch(Entity::Transcript, key.0.to_string());
        self.touch(Entity::Session, key.0.to_string());
        Ok(())
    }

    fn insert_entry(&mut self, key: SessionKey, reference: Option<&str>, entry: &Entry, now: Timestamp) -> Result<()> {
        self.transaction
            .prepare_cached(
                "INSERT INTO session_entries (session, seq, kind, ref, content, at, updated_at)
                 VALUES (?1, (SELECT COALESCE(MAX(seq), 0) + 1 FROM session_entries WHERE session = ?1), ?2, ?3, ?4,
                         ?5, ?5)",
            )?
            .execute(params![
                key.0,
                kind_of(entry),
                reference,
                to_json(entry, "session_entries.content")?,
                now.0
            ])?;
        self.entries_changed(key, now)
    }

    fn put_entry(&mut self, key: SessionKey, seq: i64, entry: &Entry, now: Timestamp) -> Result<()> {
        self.transaction
            .prepare_cached("UPDATE session_entries SET content = ?3, updated_at = ?4 WHERE session = ?1 AND seq = ?2")?
            .execute(params![key.0, seq, to_json(entry, "session_entries.content")?, now.0])?;
        self.entries_changed(key, now)
    }

    /// The latest entry of `kind` named `reference` in session `key`: its place and content.
    fn latest(&self, key: SessionKey, kind: &str, reference: &str) -> Result<Option<(i64, Entry)>> {
        let found: Option<(i64, String)> = self
            .transaction
            .prepare_cached(
                "SELECT seq, content FROM session_entries WHERE session = ?1 AND kind = ?2 AND ref = ?3
                 ORDER BY seq DESC LIMIT 1",
            )?
            .query_row(params![key.0, kind, reference], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?;
        found
            .map(|(seq, content)| Ok((seq, from_json(&content, "session_entries.content")?)))
            .transpose()
    }

    fn patch_tool_call(&mut self, key: SessionKey, call: &ToolCall, now: Timestamp) -> Result<()> {
        match self.latest(key, "tool_call", &call.id)? {
            Some((seq, Entry::ToolCall(mut stored))) => {
                merge_tool_call(&mut stored, call);
                self.put_entry(key, seq, &Entry::ToolCall(stored), now)
            }
            _ => self.insert_entry(key, Some(&call.id), &Entry::ToolCall(call.clone()), now),
        }
    }

    fn patch_compaction(
        &mut self,
        key: SessionKey,
        id: &str,
        now: Timestamp,
        patch: impl FnOnce(&mut CompactionStatus, &mut Vec<SummaryContent>, &mut Option<String>),
    ) -> Result<()> {
        let (seq, mut status, mut summary, mut error) = match self.latest(key, "compaction", id)? {
            Some((
                seq,
                Entry::Compaction {
                    status, summary, error, ..
                },
            )) => (Some(seq), status, summary, error),
            _ => (None, CompactionStatus::InProgress, Vec::new(), None),
        };
        patch(&mut status, &mut summary, &mut error);
        let entry = Entry::Compaction {
            id: id.to_owned(),
            status,
            summary,
            error,
        };
        match seq {
            Some(seq) => self.put_entry(key, seq, &entry, now),
            None => self.insert_entry(key, Some(id), &entry, now),
        }
    }

    /// Patches the latest request entry of `kind` with id `id` in session `key`, when there is one.
    fn patch_request(
        &mut self,
        key: SessionKey,
        kind: &str,
        id: RequestId,
        now: Timestamp,
        patch: impl FnOnce(&mut Entry),
    ) -> Result<()> {
        if let Some((seq, mut entry)) = self.latest(key, kind, &id.0.to_string())? {
            let before = entry.clone();
            patch(&mut entry);
            if entry != before {
                self.put_entry(key, seq, &entry, now)?;
            }
        }
        Ok(())
    }
}

/// Closes a request entry still waiting; returns whether it did.
fn close_request(entry: &mut Entry, why: CloseReason) -> bool {
    match entry {
        Entry::Permission { closed, .. } | Entry::Question { closed, .. } if closed.is_none() => {
            *closed = Some(why);
            true
        }
        _ => false,
    }
}

/// `patch` applied to `stored`: a field given replaces the stored one.
fn merge_tool_call(stored: &mut ToolCall, patch: &ToolCall) {
    let ToolCall {
        id: _,
        title,
        kind,
        status,
        content,
        locations,
        raw_input,
    } = patch.clone();
    stored.title = title.or(stored.title.take());
    stored.kind = kind.or(stored.kind);
    stored.status = status.or(stored.status);
    stored.content = content.or(stored.content.take());
    stored.locations = locations.or(stored.locations.take());
    stored.raw_input = raw_input.or(stored.raw_input.take());
}

fn apply_patch<T: Clone>(stored: &mut T, patch: &Patch<T>, cleared: impl FnOnce() -> T) {
    match patch {
        Patch::Unchanged => {}
        Patch::Cleared => *stored = cleared(),
        Patch::Set(value) => *stored = value.clone(),
    }
}

fn apply_patch_option<T: Clone>(stored: &mut Option<T>, patch: &Patch<T>) {
    match patch {
        Patch::Unchanged => {}
        Patch::Cleared => *stored = None,
        Patch::Set(value) => *stored = Some(value.clone()),
    }
}

impl Reader<'_> {
    /// Every stored session, most recently changed first.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn sessions(&self) -> Result<Vec<SessionSummary>> {
        let mut statement = self.connection.prepare(&format!(
            "SELECT {SUMMARY_COLUMNS} FROM sessions ORDER BY updated_at DESC, id DESC"
        ))?;
        let rows = statement.query_map([], |row| Ok(summary_from(row)))?;
        rows.map(|row| row?).collect()
    }

    /// Session `key`, if it is stored.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn session(&self, key: SessionKey) -> Result<Option<SessionSummary>> {
        self.connection
            .query_row(
                &format!("SELECT {SUMMARY_COLUMNS} FROM sessions WHERE id = ?1"),
                [key.0],
                |row| Ok(summary_from(row)),
            )
            .optional()?
            .transpose()
    }

    /// The stored session of `agent` the agent names `agent_session`, if any.
    ///
    /// # Errors
    ///
    /// When the query fails.
    pub fn session_by_agent(&self, agent: &str, agent_session: &SessionId) -> Result<Option<SessionKey>> {
        Ok(self
            .connection
            .query_row(
                "SELECT id FROM sessions WHERE agent = ?1 AND agent_session = ?2",
                params![agent, agent_session.0],
                |row| row.get(0).map(SessionKey),
            )
            .optional()?)
    }

    /// Session `key` with its transcript, if it is stored.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn transcript(&self, key: SessionKey) -> Result<Option<Transcript>> {
        let Some(summary) = self.session(key)? else {
            return Ok(None);
        };
        let (config_options, commands, used, size, amount, currency): Latest = self.connection.query_row(
            "SELECT config_options, commands, usage_used, usage_size, cost_amount, cost_currency FROM sessions WHERE id = ?1",
            [key.0],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
        )?;
        let config_options: Vec<ConfigOption> = config_options
            .map(|options| from_json(&options, "sessions.config_options"))
            .transpose()?
            .unwrap_or_default();
        let commands: Vec<Command> = commands
            .map(|commands| from_json(&commands, "sessions.commands"))
            .transpose()?
            .unwrap_or_default();
        let usage = used.zip(size).map(|(used, size)| Usage {
            used: u64::try_from(used).unwrap_or(0),
            size: u64::try_from(size).unwrap_or(0),
            cost: amount.zip(currency).map(|(amount, currency)| Cost { amount, currency }),
        });
        let mut statement = self.connection.prepare(
            "SELECT kind, ref, role, text, content, at, updated_at FROM session_entries WHERE session = ?1 ORDER BY seq",
        )?;
        let rows = statement.query_map([key.0], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, i64>(5)?,
                row.get::<_, i64>(6)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (kind, reference, role, text, content, at, updated_at) = row?;
            let entry = match (kind.as_str(), role, text, content) {
                ("message", Some(role), Some(text), _) => Entry::Message {
                    role: role_from(&role)?,
                    id: reference,
                    text,
                },
                (_, _, _, Some(content)) => from_json(&content, "session_entries.content")?,
                _ => {
                    return Err(Error::Corrupt {
                        column: "session_entries.content",
                        reason: format!("a {kind} entry without content"),
                    });
                }
            };
            entries.push(TranscriptEntry {
                at: Timestamp(at),
                updated_at: Timestamp(updated_at),
                entry,
            });
        }
        Ok(Some(Transcript {
            summary,
            entries,
            config_options,
            commands,
            usage,
        }))
    }
}

/// What a session's row keeps of the latest its agent told: config options, commands, usage.
type Latest = (
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
    Option<f64>,
    Option<String>,
);

fn summary_from(row: &Row<'_>) -> Result<SessionSummary> {
    let directories: String = row.get(4)?;
    let directories: Vec<PathBuf> = from_json(&directories, "sessions.additional_directories")?;
    let about_kind: Option<String> = row.get(5)?;
    let about: Option<String> = row.get(6)?;
    let about = match (about_kind.as_deref(), about) {
        (Some("item"), Some(key)) => Some(SessionAbout::Item(parse::<ItemKey>(&key, "sessions.about")?)),
        (None, None) => None,
        (kind, _) => {
            return Err(Error::Corrupt {
                column: "sessions.about_kind",
                reason: format!("{kind:?}"),
            });
        }
    };
    let sent: Option<String> = row.get(15)?;
    let status: String = row.get(16)?;
    Ok(SessionSummary {
        key: SessionKey(row.get(0)?),
        agent: row.get(1)?,
        agent_session: SessionId(row.get(2)?),
        folder: PathBuf::from(row.get::<_, String>(3)?),
        additional_directories: directories,
        about,
        title: row.get(7)?,
        agent_title: row.get(8)?,
        created_at: Timestamp(row.get(9)?),
        updated_at: Timestamp(row.get(10)?),
        last_message_at: row.get::<_, Option<i64>>(11)?.map(Timestamp),
        done_at: row.get::<_, Option<i64>>(12)?.map(Timestamp),
        unread: row.get(13)?,
        system_prompt: row.get(14)?,
        system_prompt_sent: sent
            .map(|sent| parse::<SystemPromptSent>(&sent, "sessions.system_prompt_sent"))
            .transpose()?,
        status: parse::<SessionStatus>(&status, "sessions.status")?,
    })
}
