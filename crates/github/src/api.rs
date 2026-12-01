//! The parts of GitHub's REST responses we read.

use serde::Deserialize;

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
    #[serde(default)]
    pub labels: Vec<Label>,
    #[serde(default)]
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
    #[serde(default)]
    pub requested_reviewers: Vec<User>,
    #[serde(default)]
    pub requested_teams: Vec<Team>,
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
}

#[derive(Debug, Deserialize)]
pub(crate) struct CheckRuns {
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

#[derive(Debug, Deserialize)]
pub(crate) struct Comment {
    pub user: Option<User>,
    #[serde(default)]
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
}

fn yes() -> bool {
    true
}
