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
    /// How much a change changes: lines added and removed, files touched.
    Changes(ChangeSize),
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
    /// The rules the base branch sets for merging, and where the change stands on each (none
    /// when the source cannot say).
    #[serde(default)]
    pub requirements: Vec<MergeRequirement>,
    /// The commit message the source proposes for each method that writes one.
    #[serde(default)]
    pub messages: Vec<MergeMessage>,
    /// Whether merging deletes the source branch by default, when the user may choose.
    #[serde(default)]
    pub delete_branch: Option<bool>,
    /// Whether the user may push to its repository (run its checks again); `None` when the
    /// source does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub can_push: Option<bool>,
}

fn allowed() -> bool {
    true
}

/// A rule the base branch sets for merging, and where the change stands on it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeRequirement {
    /// The rule.
    pub rule: MergeRule,
    /// Where the change stands on it.
    pub state: RuleState,
}

impl MergeRequirement {
    /// `rule`, in `state`.
    #[must_use]
    pub fn new(rule: MergeRule, state: RuleState) -> Self {
        Self { rule, state }
    }
}

/// A rule a change must follow to merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "snake_case")]
pub enum MergeRule {
    /// Approving reviews: how many it has, how many it needs (0: some, the source does not
    /// say how many).
    Approvals {
        /// Approvals given.
        have: u32,
        /// Approvals needed.
        need: u32,
    },
    /// No reviewer asks for changes; who does.
    NoChangesRequested {
        /// Who asks for changes.
        by: Vec<String>,
    },
    /// The checks the branch requires, by name: those that failed, those not done yet.
    RequiredChecks {
        /// How many are required.
        total: u32,
        /// Those that failed.
        failed: Vec<String>,
        /// Those running, queued or not reported yet.
        pending: Vec<String>,
    },
    /// The pipeline must succeed.
    Pipeline,
    /// Every conversation resolved; how many are not.
    ResolvedConversations {
        /// Conversations not resolved.
        unresolved: u32,
    },
    /// Signed commits.
    SignedCommits,
    /// No conflicts with the base branch.
    NoConflicts {
        /// The base branch.
        base: String,
    },
    /// Up to date with the base branch.
    UpToDate {
        /// The base branch.
        base: String,
    },
    /// Another rule, as the source words it.
    Other {
        /// What the source says.
        reason: String,
    },
}

/// Where a change stands on a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleState {
    /// It follows it.
    Met,
    /// Not yet: something it waits on is running.
    Pending,
    /// It does not.
    Unmet,
}

/// The commit message a source proposes for merging with a method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeMessage {
    /// The method.
    pub method: crate::MergeMethod,
    /// The message: its title, a blank line, its body.
    pub message: String,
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

/// How much a change changes, as its source counts it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSize {
    /// Lines added.
    pub added: u64,
    /// Lines removed.
    pub removed: u64,
    /// Files touched.
    pub files: u64,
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
    fn a_changes_size_serializes_as_numbers() {
        let section = Section::Changes(ChangeSize {
            added: 145,
            removed: 26,
            files: 5,
        });
        let json = serde_json::to_value(&section).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"section": "changes", "data": {"added": 145, "removed": 26, "files": 5}})
        );
        assert_eq!(serde_json::from_value::<Section>(json).unwrap(), section);
    }

    #[test]
    fn details_cached_before_the_merge_rules_were_read_still_read() {
        let json = serde_json::json!({
            "status": {"status": "clean"}, "can_merge": true, "can_bypass": false,
            "can_update_branch": false, "methods": ["squash"], "head_sha": "abc",
            "auto_merge": false, "queue": null
        });
        let merge: Mergeability = serde_json::from_value(json).unwrap();
        assert!(merge.requirements.is_empty() && merge.messages.is_empty());
        assert_eq!(merge.delete_branch, None);
    }

    #[test]
    fn a_requirement_serializes_with_its_rule() {
        let requirement = MergeRequirement::new(MergeRule::Approvals { have: 1, need: 2 }, RuleState::Unmet);
        let json = serde_json::to_value(&requirement).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"rule": {"rule": "approvals", "have": 1, "need": 2}, "state": "unmet"})
        );
        assert_eq!(serde_json::from_value::<MergeRequirement>(json).unwrap(), requirement);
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
