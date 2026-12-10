//! The notifications feed: the bell's, which Jira's REST API does not have. Atlassian's GraphQL
//! gateway does (`notifications.notificationFeed`), with the email and API token a Jira Cloud
//! connection already has. It is in the gateway's public schema but not in its reference: the feed
//! is marked experimental.
//!
//! The feed covers every site of the account: only this connection's host is kept. Each ticket is
//! one entry, the item other Jira feeds bring, read again only when a notification about it came
//! since the previous poll (the feed's cursor: the newest notification it saw).

use std::sync::PoisonError;
use std::time::Duration;

use futures::StreamExt as _;
use gargouille_model::{FeedEntry, Item, ItemKey, ItemRef, ItemState, ItemType, Reason, Timestamp};
use gargouille_source::http::{Method, Request};
use gargouille_source::{Error, FeedState, Poll, PollReport, Result, SourceKind as _};
use serde::Deserialize;

use crate::{Api, Jira, JiraConnector, feeds, time};

/// The feed's kind in `sources.toml`.
pub(crate) const FEED: &str = "notifications";
/// Why it may stop working, for the settings.
pub(crate) const EXPERIMENTAL: &str = "Uses an undocumented Atlassian API; it may stop working.";
/// Polled at most this often: the gateway is shared by every Atlassian product of the account.
pub(crate) const EVERY: Duration = Duration::from_secs(120);
/// At most this many pages of [`PER_PAGE`] notifications: the newest 100.
pub(crate) const MAX_PAGES: usize = 5;
const PER_PAGE: u32 = 20;
/// Tickets read at once.
const CONCURRENCY: usize = 8;
/// Tickets read between two reports to the engine.
const BATCH: usize = 25;

/// The query, as checked against a real site, paged.
const QUERY: &str = "query Feed($ari: String!, $after: String, $first: Int) {
  notifications {
    notificationFeed(first: $first, after: $after, collabContextRoutingAri: $ari) {
      nodes { groupSize headNotification { notificationId category readState timestamp
        content { type message url actor { displayName } entity { title } } } }
      pageInfo { hasNextPage endCursor }
    }
  }
}";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tenant {
    cloud_id: String,
}

#[derive(Debug, Deserialize)]
struct Answer {
    data: Option<Data>,
    #[serde(default)]
    errors: Vec<GraphError>,
}

#[derive(Debug, Deserialize)]
struct GraphError {
    message: String,
}

#[derive(Debug, Deserialize)]
struct Data {
    notifications: Option<Notifications>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Notifications {
    notification_feed: Option<Page>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    nodes: Vec<Group>,
    page_info: Option<PageInfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    #[serde(default)]
    has_next_page: bool,
    end_cursor: Option<String>,
}

/// Notifications grouped by Jira; the newest one heads the group.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    head_notification: Option<Notification>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Notification {
    /// `direct` or `watching`.
    #[serde(default)]
    category: String,
    /// `unread` or `read`.
    #[serde(default)]
    read_state: String,
    #[serde(default)]
    timestamp: String,
    content: Option<Content>,
}

#[derive(Debug, Deserialize)]
struct Content {
    /// `mentioned`, `assigned`, `created`, `updated`…
    #[serde(rename = "type", default)]
    kind: String,
    #[serde(default)]
    url: String,
    entity: Option<Entity>,
}

#[derive(Debug, Deserialize)]
struct Entity {
    #[serde(default)]
    title: String,
}

/// A ticket of the feed, from its notifications.
struct Ticket {
    key: ItemKey,
    reason: Reason,
    unread: bool,
    /// Its newest notification's time.
    at: Timestamp,
    title: String,
}

pub(crate) async fn poll(connector: &JiraConnector, state: &FeedState, report: &dyn PollReport) -> Result<Poll> {
    if connector.api != Api::Cloud {
        return Err(Error::Other(
            "Jira notifications are read on Jira Cloud (*.atlassian.net) only".to_owned(),
        ));
    }
    if !connector.signed_in {
        return Err(Error::Unauthorized(
            "Jira notifications need an account (auth = \"none\" reads public projects only)".to_owned(),
        ));
    }
    let ari = format!("ari:cloud:jira::site/{}", cloud_id(connector).await?);
    let gateway = format!("https://{}/gateway/api/graphql", connector.host);
    let mut tickets: Vec<Ticket> = Vec::new();
    let mut after: Option<String> = None;
    let mut quota = None;
    let mut pages = 0;
    loop {
        let request = Request::new(Method::Post, gateway.clone()).json(serde_json::json!({
            "operationName": "Feed",
            "query": QUERY,
            "variables": { "ari": ari, "after": after, "first": PER_PAGE },
        }));
        let response = connector.read.send(request).await?;
        quota = response.quota().or(quota);
        pages += 1;
        let answer: Answer = response.json()?;
        if let Some(error) = answer.errors.first() {
            return Err(Error::Other(format!(
                "Jira notifications: the gateway answered {:?}",
                error.message
            )));
        }
        let feed = answer
            .data
            .and_then(|data| data.notifications)
            .and_then(|notifications| notifications.notification_feed)
            .ok_or_else(|| Error::Other("Jira notifications: the gateway sent no feed".to_owned()))?;
        for notification in feed.nodes.into_iter().filter_map(|group| group.head_notification) {
            add(connector, &mut tickets, notification);
        }
        let next = feed
            .page_info
            .filter(|info| info.has_next_page)
            .and_then(|info| info.end_cursor);
        match next {
            Some(_) if pages == MAX_PAGES => {
                tracing::debug!(
                    connection = connector.connection,
                    "more than {MAX_PAGES} pages of notifications; the older ones are left out"
                );
                break;
            }
            Some(cursor) => after = Some(cursor),
            None => break,
        }
    }
    // Freshness is the notifications': a ticket is read again when a notification came since the
    // previous poll (its `updated` may be older than its notification, or not move at all).
    let seen = state.cursor.as_deref().and_then(|cursor| cursor.parse::<i64>().ok());
    let newest = tickets.iter().map(|ticket| ticket.at.0).max();
    let mut entries = Vec::with_capacity(tickets.len());
    let mut to_read = Vec::new();
    for ticket in &tickets {
        let stored = state.known.contains_key(&ticket.key);
        if !stored || seen.is_none_or(|seen| ticket.at.0 > seen) {
            to_read.push(entries.len());
        }
        entries.push(entry(connector, ticket, stored));
    }
    report.entries(entries.clone(), true).await;
    let failed = read_tickets(connector, &mut entries, &tickets, to_read, report).await?;
    // A ticket left unread is read again next poll: the cursor stays before its notification.
    let cursor = match failed {
        Some(oldest) => seen.map_or(oldest - 1, |seen| seen.max(oldest - 1)),
        None => seen.max(newest).unwrap_or_default(),
    };
    Ok(Poll {
        entries,
        unchanged: false,
        complete: true,
        state: FeedState {
            cursor: Some(cursor.to_string()),
            ..state.clone()
        },
        next_poll_after: Some(EVERY),
        quota,
    })
}

/// Reads the tickets at `to_read` (indexes in `entries` and `tickets`), [`CONCURRENCY`] at once,
/// each batch reported as it completes. One that cannot be read stays as its notification says,
/// or as stored; the time of the oldest such notification. The quota spent or the network gone
/// stops the reads: the error.
async fn read_tickets(
    connector: &JiraConnector,
    entries: &mut [FeedEntry],
    tickets: &[Ticket],
    to_read: Vec<usize>,
    report: &dyn PollReport,
) -> Result<Option<i64>> {
    let total = u32::try_from(to_read.len()).unwrap_or(u32::MAX);
    let mut done = 0u32;
    let mut failed: Option<i64> = None;
    if total > 0 {
        report.progress(0, total);
    }
    for batch in to_read.chunks(BATCH) {
        let mut reads = futures::stream::iter(batch.iter().copied())
            .map(|index| async move {
                let ItemRef::Ticket(key) = tickets[index].key.item() else {
                    return (index, Ok(None));
                };
                (index, feeds::ticket(connector, key).await)
            })
            .buffered(CONCURRENCY);
        let mut updated = Vec::new();
        let mut stopped = None;
        while let Some((index, read)) = reads.next().await {
            done += 1;
            match read {
                Ok(Some(item)) => {
                    let entry = &mut entries[index];
                    entry.item = item;
                    entry.keep_stored_item = false;
                    updated.push(entry.clone());
                }
                // Gone, or not this account's to read any more: what the notification said.
                Ok(None) | Err(Error::Unauthorized(_)) => {}
                Err(error @ (Error::RateLimited { .. } | Error::Unreachable(_))) => {
                    // No more reads this round; the poll fails so that the engine backs off.
                    stopped = Some(error);
                    break;
                }
                Err(error) => {
                    tracing::warn!(
                        connection = connector.connection,
                        "a ticket of the Jira notifications could not be read, read again next poll: {error}"
                    );
                    let at = tickets[index].at.0;
                    failed = Some(failed.map_or(at, |oldest| oldest.min(at)));
                }
            }
        }
        drop(reads);
        if !updated.is_empty() {
            report.entries(updated, false).await;
        }
        report.progress(done, total);
        if let Some(error) = stopped {
            return Err(error);
        }
    }
    Ok(failed)
}

/// The site's cloud id, which routes the feed to it (without it the feed is empty): asked once
/// per connection.
async fn cloud_id(connector: &JiraConnector) -> Result<String> {
    if let Some(id) = connector
        .cloud_id
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    {
        return Ok(id);
    }
    let url = format!("https://{}/_edge/tenant_info", connector.host);
    let tenant: Tenant = connector.read.send(Request::get(url)).await?.json()?;
    let id = tenant.cloud_id;
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(Error::Other("Jira notifications: the site gave no cloud id".to_owned()));
    }
    connector
        .cloud_id
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(id.clone());
    Ok(id)
}

/// Adds `notification` to its ticket's entry, when it is about a ticket of this site. The feed
/// comes newest first.
fn add(connector: &JiraConnector, tickets: &mut Vec<Ticket>, notification: Notification) {
    let Some(content) = notification.content else { return };
    let Some(key) = Jira.parse_link(&content.url) else {
        return;
    };
    if key.host() != connector.host {
        return;
    }
    let reason = reason(&notification.category, &content.kind);
    let unread = notification.read_state == "unread";
    let at = time(&notification.timestamp).unwrap_or(Timestamp(0));
    match tickets.iter_mut().find(|ticket| ticket.key == key) {
        Some(ticket) => {
            // The feed is newest first: the newest says why, unless an older one says more (a
            // mention or an assignment over a change, a change on the user's ticket over one
            // watched).
            if rank(reason) > rank(ticket.reason) {
                ticket.reason = reason;
            }
            ticket.unread |= unread;
            ticket.at = ticket.at.max(at);
        }
        None => tickets.push(Ticket {
            key,
            reason,
            unread,
            at,
            title: content.entity.map_or_else(String::new, |entity| entity.title),
        }),
    }
}

/// Why a notification of `category` (`direct`, `watching`) and `kind` (its `content.type`) brings
/// its ticket: a mention or an assignment needs the user; a comment, a change can wait.
fn reason(category: &str, kind: &str) -> Reason {
    match kind {
        "mentioned" => Reason::Mention,
        "assigned" => Reason::Assigned,
        "commented" | "comment" | "comment_created" | "replied" => Reason::Comment,
        // Something else happened to a ticket of the user's (they report it, are assigned it):
        // a change.
        _ if category == "direct" => Reason::StateChange,
        _ => Reason::Watching,
    }
}

/// How much `reason` says about the user's part in a ticket.
fn rank(reason: Reason) -> u8 {
    match reason {
        Reason::Mention | Reason::Assigned => 2,
        Reason::Watching => 0,
        _ => 1,
    }
}

/// The entry of `ticket`, as its notification says: the stored item stays when there is one.
fn entry(connector: &JiraConnector, ticket: &Ticket, stored: bool) -> FeedEntry {
    let key = match ticket.key.item() {
        ItemRef::Ticket(key) => key,
        _ => "",
    };
    FeedEntry {
        item: Item {
            url: format!("https://{}/browse/{key}", connector.site),
            key: ticket.key.clone(),
            connection: connector.connection.clone(),
            item_type: ItemType::Ticket,
            title: ticket.title.clone(),
            state: ItemState::Unknown,
            author: None,
            author_is_bot: false,
            created_at: None,
            updated_at: ticket.at,
            labels: Vec::new(),
            ext: None,
        },
        thread: None,
        reason: Some(ticket.reason),
        unread: ticket.unread,
        position: None,
        board_status: None,
        board_color: None,
        keep_stored_item: stored,
    }
}
