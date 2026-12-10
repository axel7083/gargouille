//! The notifications feed: the bell's, which Jira's REST API does not have. Atlassian's GraphQL
//! gateway does (`notifications.notificationFeed`), with the email and API token a Jira Cloud
//! connection already has. It is in the gateway's public schema but not in its reference: the feed
//! is marked experimental.
//!
//! The feed covers every site of the account: only this connection's host is kept. Each ticket is
//! one entry, the item other Jira feeds bring, read again only when its notification is newer than
//! the stored copy.

use std::sync::PoisonError;
use std::time::Duration;

use gargouille_model::{FeedEntry, Item, ItemKey, ItemRef, ItemState, ItemType, Reason, Timestamp};
use gargouille_source::http::{Method, Request};
use gargouille_source::{Error, FeedState, Poll, Result, SourceKind as _};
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
    direct: bool,
    unread: bool,
    /// Its newest notification's time.
    at: Timestamp,
    title: String,
}

pub(crate) async fn poll(connector: &JiraConnector, state: &FeedState) -> Result<Poll> {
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
    let mut entries = Vec::with_capacity(tickets.len());
    for ticket in tickets {
        entries.push(entry(connector, state, ticket).await?);
    }
    Ok(Poll {
        entries,
        unchanged: false,
        complete: true,
        state: state.clone(),
        next_poll_after: Some(EVERY),
        quota,
    })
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
    let direct = notification.category == "direct";
    let reason = if !direct {
        Reason::Watching
    } else if content.kind.contains("assign") {
        Reason::Assigned
    } else {
        // Mentioned, or anything else addressed to the user: it needs them.
        Reason::Mention
    };
    let unread = notification.read_state == "unread";
    let at = time(&notification.timestamp).unwrap_or(Timestamp(0));
    match tickets.iter_mut().find(|ticket| ticket.key == key) {
        Some(ticket) => {
            // The newest direct one says why; watching only when none is direct.
            if direct && !ticket.direct {
                ticket.reason = reason;
                ticket.direct = true;
            }
            ticket.unread |= unread;
            ticket.at = ticket.at.max(at);
        }
        None => tickets.push(Ticket {
            key,
            reason,
            direct,
            unread,
            at,
            title: content.entity.map_or_else(String::new, |entity| entity.title),
        }),
    }
}

/// The entry of `ticket`: the stored item when it is as new as the notification, else read again;
/// one that cannot be read stands in from its notification.
async fn entry(connector: &JiraConnector, state: &FeedState, ticket: Ticket) -> Result<FeedEntry> {
    let ItemRef::Ticket(key) = ticket.key.item() else {
        return Err(Error::Unsupported);
    };
    let stand_in = || Item {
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
    };
    let current = state.known.get(&ticket.key).is_some_and(|stored| *stored >= ticket.at);
    let (item, keep_stored_item) = if current {
        (stand_in(), true)
    } else {
        match feeds::ticket(connector, key).await {
            Ok(Some(item)) => (item, false),
            // Gone, or not the user's to read any more: what the notification said.
            Ok(None) | Err(Error::Unauthorized(_)) => (stand_in(), false),
            Err(error) => return Err(error),
        }
    };
    Ok(FeedEntry {
        item,
        thread: None,
        reason: Some(ticket.reason),
        unread: ticket.unread,
        position: None,
        board_status: None,
        board_color: None,
        keep_stored_item,
    })
}
