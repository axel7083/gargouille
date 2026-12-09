use serde::{Deserialize, Serialize};

use crate::{ItemKey, Timestamp};

/// One part of an item's details, as its panel shows it. A kind fills the sections it has; the
/// app renders every section the same way, whichever kind filled it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "section", content = "data", rename_all = "snake_case")]
pub enum Section {
    /// CI: check runs, statuses, pipeline jobs.
    Checks(Vec<Check>),
    /// Whether and how a change can be merged.
    Merge(Mergeability),
    /// Reviews, latest per reviewer.
    Reviews(Vec<Review>),
    /// The conversation.
    Discussion(Vec<Comment>),
    /// Related items.
    Links(Vec<Link>),
    /// Short facts: branches, priority, fix version…
    Facts(Vec<Fact>),
    /// What the author wrote to describe it (untrusted text).
    Description(String),
    /// Where a ticket may move next along its workflow, as the source offers it to the reader.
    Transitions(Vec<Transition>),
}

/// A move a ticket's workflow offers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Transition {
    /// The source's id for it.
    pub id: String,
    /// The status it leads to.
    pub to: String,
}

/// One check of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub status: CheckStatus,
    /// How it ended, once completed.
    pub conclusion: Option<CheckConclusion>,
    /// Its page.
    pub url: Option<String>,
    /// The run it belongs to, for reruns.
    pub run_id: Option<String>,
    /// Its job, for live progress and logs.
    pub job_id: Option<String>,
    /// When it started.
    pub started_at: Option<Timestamp>,
    /// When it ended.
    pub completed_at: Option<Timestamp>,
    /// Its steps, in order, when the source says them (read while it runs and is shown).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub steps: Vec<CheckStep>,
}

/// One step of a check: an Actions job's step, a pipeline's job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckStep {
    /// Its name.
    pub name: String,
    /// Where it stands.
    pub status: CheckStatus,
    /// How it ended, once completed.
    pub conclusion: Option<CheckConclusion>,
}

/// Where a check stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    /// Waiting to start.
    Queued,
    /// Running.
    InProgress,
    /// Finished.
    Completed,
}

/// How a completed check ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckConclusion {
    /// Passed.
    Success,
    /// Failed.
    Failure,
    /// Did not run, by design.
    Skipped,
    /// Stopped.
    Cancelled,
    /// Passed with a warning, or not required.
    Neutral,
    /// Gave up.
    TimedOut,
}

/// Whether and how a change can be merged, with the ids a merge needs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent capabilities the source reports"
)]
pub struct Mergeability {
    /// Where it stands.
    pub status: MergeStatus,
    /// Whether the user may merge.
    pub can_merge: bool,
    /// Whether the user may merge despite the rules.
    pub can_bypass: bool,
    /// Whether the user may update the branch.
    pub can_update_branch: bool,
    /// The methods the repository allows, in its order of preference.
    pub methods: Vec<crate::MergeMethod>,
    /// The head commit a merge must be for (merging another one is refused).
    pub head_sha: String,
    /// Whether merging when the checks pass is on.
    pub auto_merge: bool,
    /// Whether the repository has a merge queue, and whether the change is in it.
    pub queue: Option<bool>,
    /// Whether the repository lets a change merge once its checks pass (details read before
    /// the source said so had it allowed).
    #[serde(default = "allowed")]
    pub auto_merge_allowed: bool,
}

fn allowed() -> bool {
    true
}

/// Where a change stands for merging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "reason", rename_all = "snake_case")]
pub enum MergeStatus {
    /// Ready.
    Clean,
    /// Ready, with failing checks that are not required.
    Unstable,
    /// Blocked, with the reason the source gives.
    Blocked(String),
    /// Behind its base.
    Behind,
    /// In conflict with its base.
    Conflicts,
    /// Still a draft.
    Draft,
    /// The source is still working it out.
    Checking,
}

/// A reviewer's latest review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    /// Who reviewed (or is asked to).
    pub reviewer: String,
    /// Their verdict.
    pub state: ReviewState,
    /// Their summary, as written (untrusted).
    pub body: Option<String>,
    /// When.
    pub at: Option<Timestamp>,
    /// The user's: their own review, or a review asked of them, directly or through a team of
    /// theirs.
    #[serde(default)]
    pub mine: bool,
    /// Out of date: given on an earlier head commit (pushed since), or asked again since.
    #[serde(default)]
    pub outdated: bool,
}

/// A reviewer's verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    /// Asked, not reviewed yet.
    Requested,
    /// Commented only.
    Commented,
    /// Approved.
    Approved,
    /// Asked for changes.
    ChangesRequested,
    /// Withdrawn.
    Dismissed,
}

/// One comment of the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    /// Who wrote it.
    pub author: String,
    /// Whether that is a bot.
    pub author_is_bot: bool,
    /// What it says, as written (untrusted).
    pub body: String,
    /// When.
    pub at: Timestamp,
}

/// A related item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// How it relates.
    pub relation: Relation,
    /// Which item.
    pub key: ItemKey,
}

/// How two items relate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    /// This change fixes it.
    Fixes,
    /// Merging this change closes it.
    Closes,
    /// Merging it closes this item.
    ClosedBy,
    /// This item blocks it.
    Blocks,
    /// This item is blocked by it.
    BlockedBy,
    /// It is this item's parent.
    Parent,
    /// It is a child of this item.
    Child,
    /// Related.
    Related,
    /// This item follows it up.
    FollowUp,
    /// This item is part of it.
    PartOf,
    /// This change backports it.
    BackportOf,
}

/// A short fact about an item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    /// What it is about: `base`, `priority`, `fix version`.
    pub label: String,
    /// Its value.
    pub value: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_serialize_with_their_name() {
        let section = Section::Facts(vec![Fact {
            label: "base".into(),
            value: "main".into(),
        }]);
        let json = serde_json::to_value(&section).unwrap();
        assert_eq!(json["section"], "facts");
        assert_eq!(serde_json::from_value::<Section>(json).unwrap(), section);
    }

    #[test]
    fn a_blocked_merge_keeps_its_reason() {
        let json = serde_json::to_value(MergeStatus::Blocked("review required".into())).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"status": "blocked", "reason": "review required"})
        );
    }
}
