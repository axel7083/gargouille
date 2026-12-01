//! The notifications feed: `GET /notifications`, read and unread, over the last days, then each
//! changed thread's pull request or issue.

use std::sync::PoisonError;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt as _;
use gargouille_model::{FeedEntry, Item, ItemKey, ItemState, ItemType, Label, Reason, Timestamp};
use gargouille_source::http::{Request, Response};
use gargouille_source::{Error, FeedConfig, FeedState, Poll, Quota, Result};

use crate::{GitHubConnector, KIND, api};

/// The feed's kind id.
pub(crate) const FEED: &str = "notifications";

/// How far back the feed reads, unless the feed sets `days`.
const DEFAULT_DAYS: u64 = 14;
const PER_PAGE: &str = "50";
/// At most 1 000 notifications.
const MAX_PAGES: usize = 20;
/// Pull requests and issues read at once.
const CONCURRENCY: usize = 8;
const DAY_MS: i64 = 86_400_000;

/// What a thread was last read as.
#[derive(Debug, Clone)]
pub(crate) struct Cached {
    updated_at: String,
    item: Item,
}

pub(crate) async fn poll(connector: &GitHubConnector, feed: &FeedConfig, state: &FeedState) -> Result<Poll> {
    let days = feed
        .options
        .get("days")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(DEFAULT_DAYS);
    // Midnight UTC: the URL stays the same all day, so the ETag can match.
    let now = Timestamp::now().0;
    let since = Timestamp(
        now - now.rem_euclid(DAY_MS) - i64::try_from(days).unwrap_or(i64::MAX / DAY_MS).saturating_mul(DAY_MS),
    );
    let first = connector
        .read
        .send(
            Request::get("/notifications")
                .query("all", "true")
                .query("per_page", PER_PAGE)
                .query("since", since.to_rfc3339())
                .etag(state.etag.clone()),
        )
        .await?;
    let next_poll_after = first.poll_interval();
    let mut quota = first.quota();
    if first.not_modified() {
        return Ok(Poll {
            entries: Vec::new(),
            unchanged: true,
            complete: true,
            state: FeedState {
                etag: first.etag().map(str::to_owned).or_else(|| state.etag.clone()),
                ..state.clone()
            },
            next_poll_after,
            quota,
        });
    }
    let etag = first.etag().map(str::to_owned);

    let mut notifications: Vec<api::Notification> = first.json()?;
    let mut next = first.next_page();
    let mut pages = 1;
    while let Some(url) = next.take() {
        if pages == MAX_PAGES {
            tracing::warn!(
                connection = connector.connection,
                "more than {MAX_PAGES} pages of notifications; the oldest are left out"
            );
            break;
        }
        let page = connector.read.send(Request::get(url)).await?;
        quota = page.quota().or(quota);
        notifications.extend(page.json::<Vec<api::Notification>>()?);
        next = page.next_page();
        pages += 1;
    }

    let failed = AtomicBool::new(false);
    let read: Vec<(Option<FeedEntry>, Option<Quota>)> = futures::stream::iter(notifications)
        .map(|notification| entry(connector, notification, &failed))
        .buffered(CONCURRENCY)
        .collect()
        .await;
    let mut entries = Vec::with_capacity(read.len());
    for (entry, read_quota) in read {
        quota = read_quota.or(quota);
        entries.extend(entry);
    }
    let complete = !failed.load(Ordering::Relaxed);
    Ok(Poll {
        entries,
        unchanged: false,
        complete,
        state: FeedState { etag, ..state.clone() },
        next_poll_after,
        quota,
    })
}

/// The entry of one notification, reading its subject unless it is unchanged. After a first
/// failed read the others are not tried (the quota may be spent): they keep what was read before.
async fn entry(
    connector: &GitHubConnector,
    notification: api::Notification,
    failed: &AtomicBool,
) -> (Option<FeedEntry>, Option<Quota>) {
    let Some((item_type, key)) = key(connector, &notification) else {
        tracing::debug!(
            kind = notification.subject.kind,
            "notification subject not supported yet; left out"
        );
        return (None, None);
    };
    let cached = connector
        .subjects
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&notification.id)
        .cloned();
    let mut quota = None;
    let item = match cached {
        Some(cached) if cached.updated_at == notification.updated_at => cached.item,
        cached => {
            let read = match (&notification.subject.url, failed.load(Ordering::Relaxed)) {
                (Some(url), false) => Some(read_subject(connector, url).await),
                _ => None,
            };
            match read {
                Some(Ok((subject, response))) => {
                    quota = response.quota();
                    let item = item(connector, key.clone(), item_type, &notification, Some(&subject));
                    connector
                        .subjects
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .insert(
                            notification.id.clone(),
                            Cached {
                                updated_at: notification.updated_at.clone(),
                                item: item.clone(),
                            },
                        );
                    item
                }
                // Gone, or no longer visible to the token: keep what the notification says.
                Some(Err(Error::NotFound)) => item(connector, key.clone(), item_type, &notification, None),
                other => {
                    if let Some(Err(error)) = other {
                        tracing::warn!(item = %key, "cannot read the subject: {error}");
                    }
                    failed.store(true, Ordering::Relaxed);
                    cached.map_or_else(
                        || item(connector, key.clone(), item_type, &notification, None),
                        |cached| cached.item,
                    )
                }
            }
        }
    };
    connector
        .threads
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, notification.id.clone());
    let entry = FeedEntry {
        item,
        thread: Some(notification.id),
        reason: Some(reason(&notification.reason)),
        unread: notification.unread,
        position: None,
        board_status: None,
        board_color: None,
    };
    (Some(entry), quota)
}

async fn read_subject(connector: &GitHubConnector, url: &str) -> Result<(api::Issue, Response)> {
    let response = connector.read.send(Request::get(url)).await?;
    Ok((response.json()?, response))
}

fn key(connector: &GitHubConnector, notification: &api::Notification) -> Option<(ItemType, ItemKey)> {
    let number = notification.subject.url.as_deref()?.rsplit('/').next()?.parse().ok()?;
    let path = &notification.repository.full_name;
    match notification.subject.kind.as_str() {
        "PullRequest" => Some((
            ItemType::PullRequest,
            ItemKey::change(KIND, &connector.host, path, number),
        )),
        "Issue" => Some((ItemType::Issue, ItemKey::issue(KIND, &connector.host, path, number))),
        _ => None,
    }
}

/// The item of a notification, from its subject when it was read.
fn item(
    connector: &GitHubConnector,
    key: ItemKey,
    item_type: ItemType,
    notification: &api::Notification,
    subject: Option<&api::Issue>,
) -> Item {
    let notified_at = Timestamp::parse(&notification.updated_at).unwrap_or(Timestamp(0));
    let Some(subject) = subject else {
        let segment = if item_type == ItemType::PullRequest {
            "pull"
        } else {
            "issues"
        };
        let number = match key.item() {
            gargouille_model::ItemRef::Change(number) | gargouille_model::ItemRef::Issue(number) => *number,
            gargouille_model::ItemRef::Ticket(_) => 0,
        };
        return Item {
            url: format!("{}/{segment}/{number}", notification.repository.html_url),
            key,
            connection: connector.connection.clone(),
            item_type,
            title: notification.subject.title.clone(),
            state: ItemState::Unknown,
            author: None,
            author_is_bot: false,
            created_at: None,
            updated_at: notified_at,
            labels: Vec::new(),
            ext: None,
        };
    };
    let state = if subject.merged_at.is_some() {
        ItemState::Merged
    } else if subject.state == "closed" {
        ItemState::Closed
    } else if subject.draft {
        ItemState::Draft
    } else {
        ItemState::Open
    };
    Item {
        key,
        connection: connector.connection.clone(),
        item_type,
        title: subject.title.clone(),
        state,
        url: subject.html_url.clone(),
        author: subject.user.as_ref().map(|user| user.login.clone()),
        author_is_bot: subject.user.as_ref().is_some_and(api::User::is_bot),
        created_at: subject.created_at.as_deref().and_then(Timestamp::parse),
        // The later of the two: a new comment moves the notification, an edit the subject.
        updated_at: Timestamp::parse(&subject.updated_at).map_or(notified_at, |at| at.max(notified_at)),
        labels: subject
            .labels
            .iter()
            .map(|label| Label {
                name: label.name.clone(),
                color: label.color.clone(),
            })
            .collect(),
        ext: None,
    }
}

/// GitHub's notification reasons.
pub(crate) fn reason(reason: &str) -> Reason {
    match reason {
        "review_requested" => Reason::ReviewRequested,
        "mention" => Reason::Mention,
        "team_mention" => Reason::TeamMention,
        "assign" => Reason::Assigned,
        "author" => Reason::Author,
        "comment" => Reason::Comment,
        "state_change" => Reason::StateChange,
        "ci_activity" => Reason::CiFailed,
        "security_alert" => Reason::SecurityAlert,
        "approval_requested" => Reason::ApprovalRequired,
        "subscribed" | "manual" => Reason::Subscribed,
        _ => Reason::Other,
    }
}
