use serde::{Deserialize, Serialize};

/// A write to a source, after a click or an explicit command. It carries what the source needs
/// from the details (head commit, run id…), so performing it reads nothing first.
///
/// A source offers the actions it supports for an item; a missing one is a visible gap.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Action {
    /// Take the item out of the source's inbox (notification done, todo done).
    MarkDone,
    /// Mark the item read at the source.
    MarkRead,
    /// Stop notifications about the item.
    Unsubscribe,
    /// Post a comment.
    Comment {
        /// The text.
        body: String,
    },
    /// Submit a review, with its line comments.
    Review {
        /// The verdict.
        verdict: Verdict,
        /// The summary.
        body: String,
        /// The line comments.
        comments: Vec<LineComment>,
    },
    /// Merge a change.
    Merge {
        /// How.
        method: MergeMethod,
        /// The head commit the user saw: merging is refused if it moved.
        head_sha: String,
        /// The merge commit's message, when the user edited it.
        message: Option<String>,
    },
    /// Turn merging when the checks pass on or off.
    AutoMerge {
        /// On or off.
        enable: bool,
        /// How, when turning it on.
        method: Option<MergeMethod>,
    },
    /// Add the change to the merge queue, or take it out.
    MergeQueue {
        /// Add or remove.
        add: bool,
    },
    /// Rerun the failed jobs of a CI run.
    RerunFailed {
        /// The run.
        run_id: String,
    },
    /// Bring the change's branch up to date with its base.
    UpdateBranch {
        /// Rebase instead of merging the base in.
        rebase: bool,
    },
    /// Mark a draft change ready for review.
    ReadyForReview,
    /// Delete the change's branch (after merging).
    DeleteBranch,
}

/// A review's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Comment only.
    Comment,
    /// Approve.
    Approve,
    /// Ask for changes.
    RequestChanges,
}

/// A comment on lines of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineComment {
    /// The file.
    pub path: String,
    /// Which side of the diff.
    pub side: Side,
    /// First line, when it spans several.
    pub start_line: Option<u32>,
    /// Last (or only) line.
    pub line: u32,
    /// The text.
    pub body: String,
}

/// A side of a diff.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    /// Before the change.
    Old,
    /// After the change.
    New,
}

/// How a change is merged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    /// A merge commit.
    Merge,
    /// One squashed commit.
    Squash,
    /// The commits rebased onto the base.
    Rebase,
}

impl Action {
    /// The name the write log and the CLI use.
    #[must_use]
    pub fn name(&self) -> &'static str {
        match self {
            Self::MarkDone => "mark_done",
            Self::MarkRead => "mark_read",
            Self::Unsubscribe => "unsubscribe",
            Self::Comment { .. } => "comment",
            Self::Review { .. } => "review",
            Self::Merge { .. } => "merge",
            Self::AutoMerge { .. } => "auto_merge",
            Self::MergeQueue { .. } => "merge_queue",
            Self::RerunFailed { .. } => "rerun_failed",
            Self::UpdateBranch { .. } => "update_branch",
            Self::ReadyForReview => "ready_for_review",
            Self::DeleteBranch => "delete_branch",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_serialized_tag() {
        let actions = [
            Action::MarkDone,
            Action::Comment { body: "hi".into() },
            Action::Merge {
                method: MergeMethod::Squash,
                head_sha: "abc".into(),
                message: None,
            },
            Action::RerunFailed { run_id: "1".into() },
        ];
        for action in actions {
            assert_eq!(serde_json::to_value(&action).unwrap()["action"], action.name());
        }
    }
}
