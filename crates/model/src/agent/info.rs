//! What an agent tells about a session besides the conversation: its slash commands, its usage,
//! notices for the user, context compactions, its title.
//!
//! An open string the protocol may extend (a notice's severity, a compaction's status) keeps a
//! value this version does not know, as sent: it is shown generically, never acted on.

/// A field of a patch: absent leaves it, `null` clears it, a value replaces it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Patch<T> {
    /// Absent: unchanged.
    #[default]
    Unchanged,
    /// `null`: no value any more.
    Cleared,
    /// The new value.
    Set(T),
}

/// A slash command the agent offers. The user runs it by sending `/name` and its input as an
/// ordinary prompt.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Command {
    /// Its name, without the `/`.
    pub name: String,
    /// What it does.
    pub description: String,
    /// What to type after it, shown until the user does; `None` when it takes nothing.
    pub input_hint: Option<String>,
}

/// What a session has cost so far, its sub-sessions' included.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cost {
    /// How much.
    pub amount: f64,
    /// Its unit: an ISO 4217 currency code (`USD`), or another unit (`credits`).
    pub currency: String,
}

/// How a notice presents itself; a hint only: even `Error` fails nothing.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoticeSeverity {
    /// Information.
    Info,
    /// A warning.
    Warning,
    /// An error.
    Error,
    /// One this version does not know, or the agent's own (`_…`), as sent.
    Other(String),
}

/// Where a context compaction stands.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompactionStatus {
    /// Started; also the status of a compaction first seen through a summary chunk.
    InProgress,
    /// Done.
    Completed,
    /// Failed.
    Failed,
    /// Cancelled before it finished.
    Cancelled,
    /// One this version does not know, or the agent's own (`_…`), as sent: no lifecycle is
    /// inferred from it.
    Other(String),
}

/// A piece of a compaction's summary.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryContent {
    /// Text, Markdown.
    Text(String),
    /// Anything else (images, resources, content of a later version): not shown yet.
    Other,
}
