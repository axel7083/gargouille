//! The parts of Jira's REST responses we read: v3 on Cloud, v2 on Server and Data Center.

use serde::{Deserialize, Deserializer};

/// A field Jira may send as `null` as well as leave out: both mean its default.
fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// A page of search results. Cloud pages with a token; Server with an offset and a total.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Search {
    #[serde(default, deserialize_with = "null_as_default")]
    pub issues: Vec<Issue>,
    pub next_page_token: Option<String>,
    #[serde(default)]
    pub start_at: u64,
    pub total: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Issue {
    pub key: String,
    pub fields: Fields,
    /// Where it may move next, when asked for (`expand=transitions`).
    #[serde(default, deserialize_with = "null_as_default")]
    pub transitions: Vec<Transition>,
    /// What happened to it, when asked for (`expand=changelog`).
    pub changelog: Option<Changelog>,
}

/// A ticket's changes (Cloud gives the latest first, Server the oldest).
#[derive(Debug, Deserialize)]
pub(crate) struct Changelog {
    #[serde(default, deserialize_with = "null_as_default")]
    pub histories: Vec<History>,
}

/// The fields one person changed at once.
#[derive(Debug, Deserialize)]
pub(crate) struct History {
    pub author: Option<User>,
    pub created: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub items: Vec<HistoryItem>,
}

/// A field changed: its values before and after, as ids (`from`, `to`) and as words.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct HistoryItem {
    #[serde(default, deserialize_with = "null_as_default")]
    pub field: String,
    pub from: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub from_string: String,
    pub to: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub to_string: String,
}

/// A move a ticket's workflow offers the reader.
#[derive(Debug, Deserialize)]
pub(crate) struct Transition {
    pub id: String,
    pub to: Option<Named>,
}

/// What a write created.
#[derive(Debug, Deserialize)]
pub(crate) struct Created {
    pub id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Fields {
    #[serde(default, deserialize_with = "null_as_default")]
    pub summary: String,
    pub status: Option<Status>,
    pub issuetype: Option<Named>,
    pub priority: Option<Named>,
    pub assignee: Option<User>,
    pub reporter: Option<User>,
    pub created: Option<String>,
    pub updated: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub labels: Vec<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub fix_versions: Vec<Named>,
    pub parent: Option<Linked>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub issuelinks: Vec<IssueLink>,
    /// Plain text (v2), or an Atlassian Document (v3).
    #[serde(default)]
    pub description: serde_json::Value,
    pub comment: Option<Comments>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    pub name: String,
    pub status_category: Option<Category>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Category {
    /// `new`, `indeterminate`, `done`.
    pub key: String,
    /// `blue-gray`, `yellow`, `green`.
    pub color_name: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Named {
    pub name: String,
}

/// Someone: identified by `accountId` on Cloud, `name` on Server.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct User {
    pub account_id: Option<String>,
    pub name: Option<String>,
    /// Server's key for them (`JIRAUSER10100` on Data Center 8+): what a ticket's changes name
    /// them by, apart from their name.
    pub key: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub display_name: String,
    /// What kind of account (Cloud): `atlassian` (a person), `app` (an app's: a bot), `customer`.
    pub account_type: Option<String>,
    /// Whether the account may still sign in: `false` once deactivated.
    #[serde(default)]
    pub active: Option<bool>,
    /// Their picture in each size, by `"48x48"`.
    #[serde(default, deserialize_with = "null_as_default")]
    pub avatar_urls: std::collections::HashMap<String, String>,
}

impl User {
    /// Whether an app acts through this account (Cloud's `accountType: "app"`): a bot. Server
    /// does not say.
    pub fn is_bot(&self) -> bool {
        self.account_type.as_deref() == Some("app")
    }

    /// What identifies the user: their account id (Cloud), or their name (Server).
    pub fn id(&self) -> Option<&str> {
        self.account_id.as_deref().or(self.name.as_deref())
    }

    /// Their picture, at the size people are shown (48×48).
    pub fn avatar(&self) -> Option<String> {
        self.avatar_urls.get("48x48").cloned()
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct Linked {
    pub key: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IssueLink {
    #[serde(rename = "type")]
    pub kind: Named,
    pub inward_issue: Option<Linked>,
    pub outward_issue: Option<Linked>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Comments {
    #[serde(default, deserialize_with = "null_as_default")]
    pub comments: Vec<Comment>,
    /// How many comments the ticket has, those not embedded too.
    pub total: u32,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Comment {
    /// Jira's id for it.
    pub id: String,
    pub author: Option<User>,
    /// Plain text (v2), or an Atlassian Document (v3).
    #[serde(default)]
    pub body: serde_json::Value,
    pub created: String,
}
