//! Sub-agents: sessions an agent opens itself to delegate work (its children), and the messages
//! sessions send each other. Shaped like the Agent Client Protocol's (v1 `subagents`, unchanged in
//! v2): a child has its own [`SessionId`] and transcript, and is announced by its parent.
//!
//! - The first [`SubagentUpdate`] for a child announces it: the session it arrives on is its parent,
//!   for good. Later ones patch what the parent says about it.
//! - A child's own updates and requests carry its id. The user answers its permission requests and
//!   questions, attributed to it, but never prompts it: only its parent drives it. Its work state
//!   is the one its parent last told ([`SubagentState`]); it is cancelled only while its
//!   capabilities allow it ([`SubagentCapabilities::cancel`]), and never closed, resumed or
//!   deleted on its own.
//! - Its usage is its own: a parent's cost already includes its children's, so one is never added
//!   to another. Its slash commands are kept for display only: they are never offered as input,
//!   to it or to its parent.
//! - Sessions tell each other things ([`SessionMessage`]): shown as a message from (or to) another
//!   session, never as the user's words.

use std::path::PathBuf;

use super::{BackgroundWork, Patch, SessionId, StopReason};

/// How many sub-agents one agent may announce, all told: each is followed, and stored as a
/// session, so a runaway agent fills neither the memory nor the database. Beyond, announcements of
/// new children are refused.
pub const MAX_SUBAGENTS: usize = 1024;

/// What a parent tells about one of its children: a patch. A field `Unchanged` keeps what was
/// told before, `Cleared` forgets it; a value replaces it whole (capabilities and state too,
/// never merged).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentUpdate {
    /// The child.
    pub child: SessionId,
    /// The parent's name for it, for display; need not be unique.
    pub title: Patch<String>,
    /// The parent's description of its role, for display.
    pub description: Patch<String>,
    /// Its folder, absolute; cleared or never told, it is its parent's.
    pub cwd: Patch<PathBuf>,
    /// The directories it works in besides its folder, absolute; cleared or never told, they are
    /// its parent's. An empty list is none.
    pub additional_directories: Patch<Vec<PathBuf>>,
    /// What the user may do with it: cleared or never told, nothing.
    pub capabilities: Patch<SubagentCapabilities>,
    /// What its work is doing; cleared or never told, it is not known.
    pub state: Patch<SubagentState>,
    /// The child's background list, as its parent mirrors it with its state (ACP v2): the child's
    /// own [`Update::Background`](super::Update::Background), applied only when this announcement
    /// is accepted, so that a session can never write the list of another than its own child.
    /// `None`: the parent says nothing of it (never that nothing runs).
    pub background: Option<Vec<BackgroundWork>>,
}

/// What the user may do with a child, as its parent last told: nothing else is ever sent for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SubagentCapabilities {
    /// Its work may be cancelled on its own (ACP `session/cancel` for the child).
    pub cancel: bool,
}

/// What a child's work is doing, as its parent tells. No state does not mean idle, nor cancelled.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentState {
    /// It works.
    Running,
    /// It waits for the user: a permission request or a question of it is open.
    RequiresAction,
    /// It does not work now; its parent may give it more. Not an outcome: the child stays.
    Idle {
        /// Why its work stopped, when told.
        stop_reason: Option<SubagentStop>,
    },
    /// Not known any more: its agent cannot follow it, or Gargouille no longer runs its agent (the
    /// session was resumed, detached or closed). An earlier `Running` is no longer confirmed.
    Unknown,
    /// A state this version does not know, or the agent's own (`_…`), kept as sent: it says
    /// neither that the work ended nor that the child closed.
    Other {
        /// Its name.
        name: String,
        /// Its other fields, as JSON text (an object).
        fields: String,
    },
}

impl SubagentState {
    /// Whether its work ended on a failure: an error, or a refusal.
    #[must_use]
    pub fn failed(&self) -> bool {
        matches!(
            self,
            Self::Idle {
                stop_reason: Some(SubagentStop::Error { .. } | SubagentStop::Reason(StopReason::Refusal))
            }
        )
    }
}

/// Why a child's work stopped.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubagentStop {
    /// As a turn's: it finished, was cancelled, reached a limit, refused. Never
    /// [`StopReason::Error`]: a failure is [`SubagentStop::Error`].
    Reason(StopReason),
    /// It failed; the only place this is told.
    Error {
        /// The JSON-RPC error code, when the agent gave the error.
        code: Option<i64>,
        /// What it said, when it gave the error.
        message: Option<String>,
    },
    /// A reason this version does not know, or the agent's own (`_…`), kept as sent.
    Other {
        /// Its name.
        name: String,
        /// Its other fields, as JSON text (an object).
        fields: String,
    },
}

/// A message a session sent to another, or received from one, as the session it arrives on keeps
/// it: a patch of the message with this id, created where first seen. Never the user's words, nor
/// an answer to the user; Gargouille never forwards it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionMessage {
    /// Its id, unique in the session it arrives on.
    pub id: String,
    /// The session that sent it, when known.
    pub sender: Patch<SessionId>,
    /// The session it is addressed to, when known.
    pub recipient: Patch<SessionId>,
    /// In the recipient's transcript, the id of the same message in the sender's.
    pub sender_message: Patch<String>,
    /// In the sender's transcript, the id of the same message in the recipient's.
    pub recipient_message: Patch<String>,
    /// What it says, replaced whole; `Cleared` empties it (as an empty list does).
    pub content: Patch<Vec<SessionContent>>,
}

/// A piece of a message between sessions.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionContent {
    /// Text.
    Text(String),
    /// Anything else (images, resources, content of a later version): not shown yet.
    Other,
}

/// A child, as its parent last told: what a stored child session has besides a session's own.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Subagent {
    /// The parent's name for it.
    pub title: Option<String>,
    /// The parent's description of its role.
    pub description: Option<String>,
    /// What the user may do with it. None after a resume, a detach or a close until its parent
    /// tells again.
    pub capabilities: SubagentCapabilities,
    /// What its work is doing; `None` when never told (or cleared).
    pub state: Option<SubagentState>,
}
