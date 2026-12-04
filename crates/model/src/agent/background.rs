//! Background work: what a session runs independently of its foreground work (ACP v2 only; an
//! agent speaking v1 reports none). Shaped like ACP v2's: no entity of its own, but the session's
//! tool calls, terminals and sub-agents, listed by the agent on each state it tells.
//!
//! - **The list** ([`Update::Background`](super::Update::Background)) is a snapshot: a concrete
//!   list replaces the previous one, an empty one says nothing runs. `None` says the agent does
//!   not report its background work, never that nothing runs: what is unfinished is then neither
//!   live nor abandoned.
//! - **Tool calls** can outlive the turn that started them (`pending`, `in_progress`, `paused`)
//!   and may be cancelled on their own while they allow it ([`ToolCapabilities::cancel`]).
//! - **Terminals** are the agent's processes, shown, never driven: their command, output and exit
//!   status ([`TerminalUpdate`], [`Update::TerminalOutput`](super::Update::TerminalOutput)); a
//!   tool call shows one by reference ([`ToolContent::Terminal`](super::ToolContent::Terminal)).
//!   One may be stopped while it allows it ([`TerminalCapabilities::cancel`]).
//! - A cancel is accepted, not done: the tool call's final status, or the terminal's exit status,
//!   says when the work stopped.

use std::path::PathBuf;

use super::{Data, Patch, SessionId};

/// How many items of a background list are kept: a runaway agent does not fill the memory. Beyond,
/// the rest is dropped (and the list still says that work runs).
pub const MAX_BACKGROUND: usize = 1024;

/// One piece of work running independently of a session's foreground work, as the agent listed
/// it: a reference to something the session already shows.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundWork {
    /// A tool call of the session (by id) whose work goes on without a process of its own: a
    /// watcher, a workflow, a scheduled wake-up. Pending and paused ones are listed too.
    ToolCall(String),
    /// A terminal of the session (by id): a process still running, until its exit status. A tool
    /// call showing it is live too, though not listed.
    Terminal(String),
    /// A child session (a sub-agent) with something running: its own work, or background work of
    /// its own.
    Subagent(SessionId),
    /// An item this version does not know, or the agent's own (`_…`): work runs all the same,
    /// even if it cannot be shown or stopped.
    Other {
        /// Its type, as sent.
        kind: String,
        /// The item, as JSON text (an object).
        raw: String,
    },
}

/// What the user may do with a tool call on its own, as the agent last told: cancelled or never
/// told, nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ToolCapabilities {
    /// It may be cancelled without cancelling the rest of the session's work (ACP v2
    /// `tool_call/cancel`).
    pub cancel: bool,
}

/// What the user may do with a terminal, as the agent last told: cleared or never told, nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalCapabilities {
    /// Its process may be stopped (ACP v2 `terminal/cancel`).
    pub cancel: bool,
}

/// How a terminal's process ended: what is known of it (either may be unknown, both too).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExitStatus {
    /// Its exit code.
    pub code: Option<i64>,
    /// The signal that ended it, by name (`SIGTERM`).
    pub signal: Option<String>,
}

/// The size a terminal's command runs with, in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TerminalSize {
    /// Columns, at least 1.
    pub cols: u16,
    /// Rows, at least 1.
    pub rows: u16,
}

/// A terminal of the agent's, created or patched (ACP v2 `terminal_update`): a field `Unchanged`
/// keeps what was told, `Cleared` forgets it, a value replaces it. One first seen starts with
/// nothing known and no output.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TerminalUpdate {
    /// Its id, unique in the session, never reused.
    pub id: String,
    /// The command it runs.
    pub command: Patch<String>,
    /// Its working directory, absolute.
    pub cwd: Patch<PathBuf>,
    /// Its size.
    pub size: Patch<TerminalSize>,
    /// Its whole output, replacing what was kept (bytes, as the process wrote them); `Cleared`
    /// empties it.
    pub output: Patch<Data>,
    /// How its process ended: set, it has exited.
    pub exit: Patch<ExitStatus>,
    /// What the user may do with it.
    pub capabilities: Patch<TerminalCapabilities>,
}

/// A terminal, as a transcript keeps it: its output is kept apart (its last bytes only) and read
/// on demand.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Terminal {
    /// Its id.
    pub id: String,
    /// The command it runs, when told.
    pub command: Option<String>,
    /// Its working directory, when told.
    pub cwd: Option<PathBuf>,
    /// Its size, when told.
    pub size: Option<TerminalSize>,
    /// How its process ended, once it did; `None` while it runs (or nothing was told).
    pub exit: Option<ExitStatus>,
    /// What the user may do with it, as last told.
    pub capabilities: TerminalCapabilities,
    /// How many bytes of its output are kept: its last ones.
    pub output_bytes: u64,
    /// How many bytes of its output were dropped, from its start, to keep only its last ones.
    pub output_dropped: u64,
}
