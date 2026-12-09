//! The parts of GitHub's REST responses we read.

use serde::{Deserialize, Deserializer};

/// A field GitHub may send as `null` as well as leave out: both mean its default.
pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Deserialize)]
pub(crate) struct User {
    pub login: String,
    #[serde(default, rename = "type")]
    pub kind: String,
}

impl User {
    pub fn is_bot(&self) -> bool {
        self.kind == "Bot"
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Notification {
    pub id: String,
    pub unread: bool,
    pub reason: String,
    pub updated_at: String,
    pub subject: Subject,
    pub repository: Repository,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Subject {
    pub title: String,
    pub url: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Repository {
    pub full_name: String,
    pub html_url: String,
}

/// A pull request or an issue, as `GET /repos/{r}/pulls/{n}` and `…/issues/{n}` return them.
#[derive(Debug, Deserialize)]
pub(crate) struct Issue {
    pub title: String,
    pub state: String,
    pub html_url: String,
    pub user: Option<User>,
    pub created_at: Option<String>,
    pub updated_at: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<Label>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub draft: bool,
    pub merged_at: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub body: String,
    /// Set when an issue's endpoint answers with a pull request: GitHub numbers both alike.
    #[serde(default)]
    pub pull_request: Option<serde::de::IgnoredAny>,
}

/// A pull request in a list (`GET /repos/{r}/pulls`), or as `POST /repos/{r}/pulls` created it.
#[derive(Debug, Deserialize)]
pub(crate) struct PullSummary {
    pub number: u64,
    pub title: String,
    pub state: String,
    pub html_url: String,
    pub user: Option<User>,
    pub created_at: Option<String>,
    pub updated_at: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<Label>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub draft: bool,
    pub merged_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Label {
    pub name: String,
    pub color: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Pull {
    pub state: String,
    pub user: Option<User>,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub merged: bool,
    pub mergeable_state: Option<String>,
    pub auto_merge: Option<serde_json::Value>,
    pub head: Branch,
    pub base: Branch,
    #[serde(default)]
    pub additions: u64,
    #[serde(default)]
    pub deletions: u64,
    #[serde(default)]
    pub changed_files: u64,
    #[serde(default, deserialize_with = "null_as_default")]
    pub requested_reviewers: Vec<User>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub requested_teams: Vec<Team>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub body: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Branch {
    #[serde(rename = "ref")]
    pub name: String,
    pub sha: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Team {
    pub slug: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Review {
    pub user: Option<User>,
    pub state: String,
    pub body: Option<String>,
    pub submitted_at: Option<String>,
    /// The head commit it was given on.
    pub commit_id: Option<String>,
}

/// A team the user is in (`GET /user/teams`).
#[derive(Debug, Deserialize)]
pub(crate) struct MyTeam {
    pub slug: String,
    pub organization: Organization,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Organization {
    pub login: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CombinedStatus {
    #[serde(default, deserialize_with = "null_as_default")]
    pub statuses: Vec<Status>,
}

/// A commit status (the API before check runs; still used by many CI services).
#[derive(Debug, Deserialize)]
pub(crate) struct Status {
    pub context: String,
    pub state: String,
    pub target_url: Option<String>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CheckRuns {
    #[serde(default, deserialize_with = "null_as_default")]
    pub check_runs: Vec<CheckRun>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CheckRun {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
    pub html_url: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
}

/// An Actions job, as `GET /repos/{r}/actions/jobs/{id}` returns it.
#[derive(Debug, Deserialize)]
pub(crate) struct Job {
    pub status: String,
    pub conclusion: Option<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub steps: Vec<JobStep>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct JobStep {
    pub name: String,
    pub status: String,
    pub conclusion: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Comment {
    pub user: Option<User>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "the repository's merge settings, as GitHub has them"
)]
pub(crate) struct RepositorySettings {
    #[serde(default = "yes")]
    pub allow_merge_commit: bool,
    #[serde(default = "yes")]
    pub allow_squash_merge: bool,
    #[serde(default = "yes")]
    pub allow_rebase_merge: bool,
    /// Said only to those who may push: unknown, it is offered and the forge decides.
    #[serde(default = "yes")]
    pub allow_auto_merge: bool,
}

fn yes() -> bool {
    true
}

/// A repository in `GET /user/repos`.
#[derive(Debug, Deserialize)]
pub(crate) struct OwnRepository {
    pub full_name: String,
    pub clone_url: String,
    #[serde(default)]
    pub default_branch: Option<String>,
}

/// The answer to the query of the changes closing an issue.
#[derive(Debug, Deserialize)]
pub(crate) struct Closing {
    pub data: Option<ClosingData>,
    #[serde(default)]
    pub errors: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ClosingData {
    pub repository: Option<ClosingRepository>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ClosingRepository {
    pub issue: Option<ClosingIssue>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClosingIssue {
    pub closed_by_pull_requests_references: ClosingNodes,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ClosingNodes {
    pub nodes: Vec<ClosingChange>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ClosingChange {
    pub number: u64,
    pub repository: ClosingChangeRepository,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ClosingChangeRepository {
    pub name_with_owner: String,
}
