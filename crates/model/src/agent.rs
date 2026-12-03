//! Sessions with coding agents, as plain types: what an agent streams and what a session is
//! doing. Shaped like the Agent Client Protocol's v2: a message is chunks with a role and an id, a
//! tool call is one upsert, a plan is replaced whole, a session has a state. The protocol versions
//! are mapped onto them by `gargouille-agent`.

use std::path::PathBuf;

/// A session, as the agent named it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionId(pub String);

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Something about one of an agent's sessions: what it streamed, or its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    /// The session.
    pub session: SessionId,
    /// What happened.
    pub update: Update,
}

/// One update of a session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Update {
    /// A chunk of a message, appended to it.
    Message(MessageChunk),
    /// A tool call started or changed.
    ToolCall(ToolCall),
    /// A plan, whole: it replaces the plan with the same id.
    Plan {
        /// The plan's id, unique in the session.
        id: String,
        /// The plan.
        plan: Plan,
    },
    /// The plan with this id is gone.
    PlanRemoved {
        /// The plan's id.
        id: String,
    },
    /// What the session is doing.
    State(SessionState),
    /// Anything else (commands, modes, usage, non-text content, updates of a later version…):
    /// not shown yet.
    Other,
}

/// A chunk of a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageChunk {
    /// Who speaks.
    pub role: MessageRole,
    /// The message it belongs to: a new id starts a new message. Optional in ACP v1.
    pub id: Option<String>,
    /// The text, appended to the message's.
    pub text: String,
}

/// Who a message is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageRole {
    /// The user, as the agent replays it.
    User,
    /// The agent's answer.
    Agent,
    /// The agent's reasoning.
    Thought,
}

/// A tool call, created or patched: a field left `None` is unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    /// Its id, unique in the session.
    pub id: String,
    /// What it does, for the user.
    pub title: Option<String>,
    /// What kind of tool it is.
    pub kind: Option<ToolKind>,
    /// Where it stands.
    pub status: Option<ToolStatus>,
}

/// What kind of tool a call uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    /// Reads files or data.
    Read,
    /// Edits files.
    Edit,
    /// Deletes files.
    Delete,
    /// Moves or renames files.
    Move,
    /// Searches.
    Search,
    /// Runs a command.
    Execute,
    /// Thinks.
    Think,
    /// Fetches from the network.
    Fetch,
    /// Switches the session's mode.
    SwitchMode,
    /// Anything else.
    Other,
}

/// Where a tool call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    /// Not started.
    Pending,
    /// Running.
    InProgress,
    /// Waiting for the user (ACP v2; v1 never sends it).
    Paused,
    /// Done.
    Completed,
    /// Failed.
    Failed,
    /// Cancelled (ACP v2; v1 never sends it).
    Cancelled,
}

/// A plan of the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// A checklist.
    Items(Vec<PlanEntry>),
    /// A Markdown document.
    Markdown {
        /// The Markdown.
        content: String,
        /// The file it is written to, if any.
        path: Option<PathBuf>,
    },
}

/// One step of a checklist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanEntry {
    /// What the step is.
    pub content: String,
    /// How much it matters.
    pub priority: PlanPriority,
    /// Where it stands.
    pub status: PlanStatus,
}

/// How much a plan step matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanPriority {
    /// High.
    High,
    /// Medium.
    Medium,
    /// Low.
    Low,
}

/// Where a plan step stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanStatus {
    /// Not started.
    Pending,
    /// Being done.
    InProgress,
    /// Done.
    Completed,
}

/// What a session is doing. Over ACP v1 the client infers it: `Running` once a prompt is sent,
/// `Idle` when the prompt is answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    /// A turn is running.
    Running,
    /// No turn is running.
    Idle {
        /// Why the last turn ended.
        stop_reason: StopReason,
    },
    /// The agent waits for the user (ACP v2).
    RequiresAction,
    /// Not known.
    Unknown,
}

/// Why a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The agent finished.
    EndTurn,
    /// The turn was cancelled.
    Cancelled,
    /// The agent reached its token limit.
    MaxTokens,
    /// The agent reached its limit of requests in one turn.
    MaxTurnRequests,
    /// The agent refused to go on.
    Refusal,
    /// The turn failed: over ACP v1, the prompt was answered with an error.
    Error,
}
