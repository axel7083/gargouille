//! The feeds: the tickets a JQL query or a saved filter returns, in its order.

use gargouille_model::{FeedEntry, Item, ItemKey, ItemState, ItemType, Label, Quota, Reason, Timestamp};
use gargouille_source::http::Request;
use gargouille_source::{Error, FeedConfig, FeedState, Poll, Result};

use crate::{Api, JiraConnector, KIND, api, time};

/// A JQL query: `query = "project = OCPBUGS AND component = Console"`.
pub(crate) const JQL: &str = "jql";
/// A saved filter: `filter = 12345`.
pub(crate) const FILTER: &str = "filter";
/// A board: `board = 42`, its cards in the board's order, with their column.
pub(crate) const BOARD: &str = "board";

/// The fields a feed reads of each ticket.
const FIELDS: &str = "summary,status,issuetype,assignee,reporter,created,updated,labels";
const PER_PAGE: u64 = 100;
/// At most 1 000 tickets.
const MAX_PAGES: usize = 10;

pub(crate) async fn poll(connector: &JiraConnector, feed: &FeedConfig, state: &FeedState) -> Result<Poll> {
    let me = connector.me().await?;
    let board = feed.kind == BOARD;
    let (issues, quota) = if board {
        board_cards(
            connector,
            &option(feed, "board")
                .filter(|id| is_id(id))
                .ok_or_else(|| Error::Other(format!("feed {:?} needs a `board` id", feed.id)))?,
        )
        .await?
    } else {
        search(connector, &query(feed)?).await?
    };
    let entries = issues
        .into_iter()
        .enumerate()
        .map(|(position, issue)| {
            let mine = me.is_some() && issue.fields.assignee.as_ref().and_then(api::User::id) == me.as_deref();
            let status = issue.fields.status.as_ref();
            let (column, color) = if board {
                (
                    status.map(|status| status.name.clone()),
                    status
                        .and_then(|status| status.status_category.as_ref())
                        .and_then(|category| category.color_name.clone()),
                )
            } else {
                (None, None)
            };
            FeedEntry {
                item: item(connector, issue),
                thread: None,
                // Assigned to you, or listed by a feed you set up to follow.
                reason: Some(if mine { Reason::Assigned } else { Reason::Watching }),
                unread: false,
                position: u32::try_from(position).ok(),
                board_status: column,
                board_color: color,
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

/// A feed option, a string or a number, as text.
fn option(feed: &FeedConfig, name: &str) -> Option<String> {
    feed.options.get(name).and_then(|value| match value {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

fn is_id(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_digit())
}

/// The feed's JQL.
fn query(feed: &FeedConfig) -> Result<String> {
    match feed.kind.as_str() {
        JQL => option(feed, "query").ok_or_else(|| Error::Other(format!("feed {:?} needs a `query`", feed.id))),
        FILTER => option(feed, "filter")
            .filter(|id| is_id(id))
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

/// Every card of board `id`, in the board's order, at most [`MAX_PAGES`] pages. The agile API
/// lives next to the REST one, on the same site.
async fn board_cards(connector: &JiraConnector, id: &str) -> Result<(Vec<api::Issue>, Option<Quota>)> {
    let url = format!("https://{}/rest/agile/1.0/board/{id}/issue", connector.site);
    let mut issues = Vec::new();
    let mut quota = None;
    for _ in 0..MAX_PAGES {
        let request = Request::get(url.clone())
            .query("fields", FIELDS)
            .query("maxResults", PER_PAGE.to_string())
            .query("startAt", issues.len().to_string());
        let response = connector.read.send(request).await?;
        quota = response.quota().or(quota);
        let page: api::Search = response.json()?;
        let read = page.issues.len();
        issues.extend(page.issues);
        if read == 0 || page.total.is_none_or(|total| page.start_at + (read as u64) >= total) {
            return Ok((issues, quota));
        }
    }
    tracing::warn!(
        connection = connector.connection,
        "more than {MAX_PAGES} pages of cards; the rest are left out"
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
