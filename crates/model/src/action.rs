use serde::{Deserialize, Serialize};

use crate::ItemKey;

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
        /// The head commit the comments were written on: the review is given on it, and refused
        /// where the source needs the head and it moved since. `None`: the head now.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        head: Option<String>,
    },
    /// Answer in a review thread.
    Reply {
        /// The thread, as the source names it ([`ReviewThread::id`](crate::ReviewThread::id)).
        thread: String,
        /// The text.
        body: String,
    },
    /// Merge a change.
    Merge {
        /// How.
        method: MergeMethod,
        /// The head commit the user saw: merging is refused if it moved.
        head_sha: String,
        /// The merge commit's message, when the user edited it.
        message: Option<String>,
        /// Whether to delete the source branch once merged, when the user chose; `None` leaves
        /// it to the source's setting. Left out when `None`: a merge reads as it did before.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delete_branch: Option<bool>,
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
    /// Run one check again: its job when it has one, else its whole run.
    Rerun {
        /// The run it belongs to.
        run_id: String,
        /// Its job, when the source runs one job again on its own.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        job_id: Option<String>,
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
    /// Assign the item to the account writing.
    AssignToMe,
    /// Close an issue, as done.
    Close {
        /// The change that did it, said in a comment posted first.
        with: Option<ItemKey>,
    },
    /// Move a ticket along its workflow.
    Transition {
        /// The source's id of the transition.
        id: String,
        /// The status it leads to, as the source names it.
        to: String,
    },
    /// Ask someone to review a change.
    RequestReview {
        /// Their login, or a team as `@team` (`@org/team` where the source names it so).
        reviewer: String,
    },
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

/// Whether `reviewer` names someone a review can be asked of: a login (`ada`), or a team as
/// `@team` or `@org/team`; letters, digits, `-`, `_` and `.` only.
#[must_use]
pub fn is_reviewer(reviewer: &str) -> bool {
    let name = |part: &str| {
        !part.is_empty()
            && !part.starts_with('.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    match reviewer.strip_prefix('@') {
        Some(team) => {
            let mut parts = team.split('/');
            let first = parts.next().unwrap_or_default();
            match (parts.next(), parts.next()) {
                (None, _) => name(first),
                (Some(slug), None) => name(first) && name(slug),
                (Some(_), Some(_)) => false,
            }
        }
        None => name(reviewer),
    }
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
            Self::Reply { .. } => "reply",
            Self::Merge { .. } => "merge",
            Self::AutoMerge { .. } => "auto_merge",
            Self::MergeQueue { .. } => "merge_queue",
            Self::RerunFailed { .. } => "rerun_failed",
            Self::Rerun { .. } => "rerun",
            Self::UpdateBranch { .. } => "update_branch",
            Self::ReadyForReview => "ready_for_review",
            Self::DeleteBranch => "delete_branch",
            Self::AssignToMe => "assign_to_me",
            Self::Close { .. } => "close",
            Self::Transition { .. } => "transition",
            Self::RequestReview { .. } => "request_review",
        }
    }
}

/// What the user did on an item in Gargouille (a write performed at their click, or the item
/// marked done): told in the sessions about the item ([`ItemEvent`]). A write that changes nothing
/// an agent works from (marked read, unsubscribed, a branch deleted) is not one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "did", rename_all = "snake_case")]
pub enum UserAction {
    /// Approved the change.
    Approved,
    /// Asked for changes.
    RequestedChanges,
    /// Reviewed it, neither approving nor asking for changes.
    Reviewed,
    /// Commented on it.
    Commented,
    /// Answered in one of its review threads.
    Replied,
    /// Merged it.
    Merged {
        /// The branch it went into, as its details named it when known (untrusted).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        into: Option<String>,
    },
    /// Ran some of its checks again.
    ReranChecks,
    /// Updated its branch with its base.
    UpdatedBranch,
    /// Marked it ready for review.
    MarkedReady,
    /// Closed it.
    Closed,
    /// Moved it along its workflow.
    Moved {
        /// The status it went to, as its source names it (untrusted).
        to: String,
    },
    /// Marked it done.
    MarkedDone,
}

impl UserAction {
    /// What performing `action` did, when it is told; a merge without the branch it went into
    /// (the action does not say).
    #[must_use]
    pub fn of(action: &Action) -> Option<Self> {
        Some(match action {
            Action::Review { verdict, .. } => match verdict {
                Verdict::Approve => Self::Approved,
                Verdict::RequestChanges => Self::RequestedChanges,
                Verdict::Comment => Self::Reviewed,
            },
            Action::Comment { .. } => Self::Commented,
            Action::Reply { .. } => Self::Replied,
            Action::Merge { .. } => Self::Merged { into: None },
            Action::Rerun { .. } | Action::RerunFailed { .. } => Self::ReranChecks,
            Action::UpdateBranch { .. } => Self::UpdatedBranch,
            Action::ReadyForReview => Self::MarkedReady,
            Action::Close { .. } => Self::Closed,
            Action::Transition { to, .. } => Self::Moved { to: to.clone() },
            Action::MarkDone => Self::MarkedDone,
            Action::MarkRead
            | Action::Unsubscribe
            | Action::AutoMerge { .. }
            | Action::MergeQueue { .. }
            | Action::DeleteBranch
            | Action::AssignToMe
            | Action::RequestReview { .. } => return None,
        })
    }
}

/// What the user did on an item, as the sessions about it keep it: the item's own session and
/// those linking it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemEvent {
    /// The item.
    pub item: ItemKey,
    /// What the user did.
    pub action: UserAction,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_the_user_performs_is_told_as_what_they_did_and_one_that_changes_nothing_is_not() {
        let review = |verdict| Action::Review {
            verdict,
            body: String::new(),
            comments: Vec::new(),
            head: None,
        };
        assert_eq!(UserAction::of(&review(Verdict::Approve)), Some(UserAction::Approved));
        assert_eq!(
            UserAction::of(&review(Verdict::RequestChanges)),
            Some(UserAction::RequestedChanges)
        );
        assert_eq!(UserAction::of(&review(Verdict::Comment)), Some(UserAction::Reviewed));
        assert_eq!(
            UserAction::of(&Action::RerunFailed { run_id: "1".into() }),
            Some(UserAction::ReranChecks)
        );
        assert_eq!(
            UserAction::of(&Action::Transition {
                id: "21".into(),
                to: "In review".into()
            }),
            Some(UserAction::Moved { to: "In review".into() })
        );
        assert_eq!(UserAction::of(&Action::MarkDone), Some(UserAction::MarkedDone));
        assert_eq!(UserAction::of(&Action::MarkRead), None);
        assert_eq!(UserAction::of(&Action::DeleteBranch), None);
    }

    #[test]
    fn an_item_event_serializes_with_what_was_done_as_its_tag() {
        let event = ItemEvent {
            item: "github:github.com/acme/widget#12".parse().unwrap(),
            action: UserAction::Merged {
                into: Some("main".into()),
            },
        };
        let json = serde_json::to_value(&event).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"item": "github:github.com/acme/widget#12", "action": {"did": "merged", "into": "main"}})
        );
        assert_eq!(serde_json::from_value::<ItemEvent>(json).unwrap(), event);
    }

    #[test]
    fn a_merge_without_a_branch_choice_serializes_as_before() {
        let merge = Action::Merge {
            method: MergeMethod::Squash,
            head_sha: "abc".into(),
            message: None,
            delete_branch: None,
        };
        let json = serde_json::to_value(&merge).unwrap();
        assert!(
            json.get("delete_branch").is_none(),
            "what fingerprints briefs is unchanged"
        );
        assert_eq!(serde_json::from_value::<Action>(json).unwrap(), merge);
    }

    #[test]
    fn the_name_is_the_serialized_tag() {
        let actions = [
            Action::MarkDone,
            Action::Comment { body: "hi".into() },
            Action::Merge {
                method: MergeMethod::Squash,
                head_sha: "abc".into(),
                message: None,
                delete_branch: None,
            },
            Action::RerunFailed { run_id: "1".into() },
            Action::Rerun {
                run_id: "1".into(),
                job_id: Some("2".into()),
            },
            Action::AssignToMe,
            Action::Close { with: None },
            Action::Transition {
                id: "21".into(),
                to: "In review".into(),
            },
            Action::RequestReview { reviewer: "ada".into() },
            Action::Review {
                verdict: Verdict::Comment,
                body: String::new(),
                comments: Vec::new(),
                head: None,
            },
            Action::Reply {
                thread: "t".into(),
                body: "ok".into(),
            },
        ];
        for action in actions {
            assert_eq!(serde_json::to_value(&action).unwrap()["action"], action.name());
        }
    }

    #[test]
    fn a_review_logged_before_it_had_a_head_reads_back() {
        let logged = serde_json::json!({"action": "review", "verdict": "approve", "body": "", "comments": []});
        let Action::Review { head, .. } = serde_json::from_value(logged).unwrap() else {
            panic!("a review")
        };
        assert_eq!(head, None);
    }
}
