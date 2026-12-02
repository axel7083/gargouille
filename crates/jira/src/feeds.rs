//! The feeds: the tickets a JQL query or a saved filter returns, in its order.

use gargouille_model::{FeedEntry, Item, ItemKey, ItemState, ItemType, Label, Quota, Reason, Timestamp};
use gargouille_source::http::Request;
use gargouille_source::{Error, FeedConfig, FeedState, Poll, Result};

use crate::{Api, JiraConnector, KIND, api, time};

/// A JQL query: `query = "project = OCPBUGS AND component = Console"`.
pub(crate) const JQL: &str = "jql";
/// A saved filter: `filter = 12345`.
pub(crate) const FILTER: &str = "filter";

/// The fields a feed reads of each ticket.
const FIELDS: &str = "summary,status,issuetype,assignee,reporter,created,updated,labels";
const PER_PAGE: u64 = 100;
/// At most 1 000 tickets.
const MAX_PAGES: usize = 10;

pub(crate) async fn poll(connector: &JiraConnector, feed: &FeedConfig, state: &FeedState) -> Result<Poll> {
    let jql = query(feed)?;
    let me = connector.me().await?;
    let (issues, quota) = search(connector, &jql).await?;
    let entries = issues
        .into_iter()
        .enumerate()
        .map(|(position, issue)| {
            let mine = me.is_some() && issue.fields.assignee.as_ref().and_then(api::User::id) == me.as_deref();
            FeedEntry {
                item: item(connector, issue),
                thread: None,
                // Assigned to you, or listed by a feed you set up to follow.
                reason: Some(if mine { Reason::Assigned } else { Reason::Watching }),
                unread: false,
                position: u32::try_from(position).ok(),
                board_status: None,
                board_color: None,
                keep_stored_item: false,
            }
        })
        .collect();
    Ok(Poll {
        entries,
        unchanged: false,
        complete: true,
        state: state.clone(),
        next_poll_after: None,
        quota,
    })
}

/// The feed's JQL.
fn query(feed: &FeedConfig) -> Result<String> {
    let option = |name: &str| {
        feed.options.get(name).and_then(|value| match value {
            serde_json::Value::String(text) => Some(text.clone()),
            serde_json::Value::Number(number) => Some(number.to_string()),
            _ => None,
        })
    };
    match feed.kind.as_str() {
        JQL => option("query").ok_or_else(|| Error::Other(format!("feed {:?} needs a `query`", feed.id))),
        FILTER => option("filter")
            .filter(|id| id.chars().all(|c| c.is_ascii_digit()))
            .map(|id| format!("filter = {id}"))
            .ok_or_else(|| Error::Other(format!("feed {:?} needs a `filter` id", feed.id))),
        other => Err(Error::Other(format!("Jira has no {other:?} feed"))),
    }
}

/// Every page of a search, at most [`MAX_PAGES`]: Cloud pages with a token, Server with an offset.
async fn search(connector: &JiraConnector, jql: &str) -> Result<(Vec<api::Issue>, Option<Quota>)> {
    let mut issues = Vec::new();
    let mut quota = None;
    let mut token: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let request = match connector.api {
            Api::Cloud => {
                let request = Request::get("/search/jql")
                    .query("jql", jql)
                    .query("fields", FIELDS)
                    .query("maxResults", PER_PAGE.to_string());
                match &token {
                    Some(token) => request.query("nextPageToken", token.clone()),
                    None => request,
                }
            }
            Api::Server => Request::get("/search")
                .query("jql", jql)
                .query("fields", FIELDS)
                .query("maxResults", PER_PAGE.to_string())
                .query("startAt", issues.len().to_string()),
        };
        let response = connector.read.send(request).await?;
        quota = response.quota().or(quota);
        let page: api::Search = response.json()?;
        let read = page.issues.len();
        issues.extend(page.issues);
        let more = match connector.api {
            Api::Cloud => {
                token = page.next_page_token;
                token.is_some()
            }
            Api::Server => page.total.is_some_and(|total| page.start_at + (read as u64) < total) && read > 0,
        };
        if !more {
            return Ok((issues, quota));
        }
    }
    tracing::warn!(
        connection = connector.connection,
        "more than {MAX_PAGES} pages of tickets; the rest are left out"
    );
    Ok((issues, quota))
}

fn item(connector: &JiraConnector, issue: api::Issue) -> Item {
    let fields = issue.fields;
    let state = match fields
        .status
        .as_ref()
        .and_then(|status| status.status_category.as_ref())
    {
        Some(category) if category.key == "done" => ItemState::Done,
        Some(_) => ItemState::Open,
        None => ItemState::Unknown,
    };
    Item {
        url: format!("https://{}/browse/{}", connector.site, issue.key),
        key: ItemKey::ticket(KIND, &connector.host, &issue.key),
        connection: connector.connection.clone(),
        item_type: ItemType::Ticket,
        title: fields.summary,
        state,
        author: fields.reporter.map(|reporter| reporter.display_name),
        author_is_bot: false,
        created_at: fields.created.as_deref().and_then(time),
        updated_at: fields.updated.as_deref().and_then(time).unwrap_or(Timestamp(0)),
        labels: fields
            .labels
            .into_iter()
            .map(|name| Label { name, color: None })
            .collect(),
        ext: None,
    }
}
