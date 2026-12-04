//! The feeds: pending todos, and the open merge requests that ask for your review.

use gargouille_model::{FeedEntry, Item, ItemKey, ItemState, ItemType, Label, Quota, Reason, Timestamp};
use gargouille_source::http::{Request, Response};
use gargouille_source::{FeedState, Poll, Result};

use crate::{GitLabConnector, KIND, api};

/// Pending todos: everything GitLab wants you to see.
pub(crate) const TODOS: &str = "todos";
/// Open merge requests where you are a reviewer, with or without a todo.
pub(crate) const REVIEW_REQUESTS: &str = "review_requests";

const PER_PAGE: &str = "100";
/// At most 1 000 entries.
const MAX_PAGES: usize = 10;

pub(crate) async fn todos(connector: &GitLabConnector, state: &FeedState) -> Result<Poll> {
    let first = Request::get("/todos")
        .query("state", "pending")
        .query("per_page", PER_PAGE);
    let (todos, quota) = pages::<api::Todo>(connector, first).await?;
    let entries = todos
        .into_iter()
        .filter_map(|todo| {
            let project = todo.project?.path_with_namespace;
            let target = todo.target?;
            let item_type = match todo.target_type.as_str() {
                "MergeRequest" => ItemType::MergeRequest,
                "Issue" => ItemType::Issue,
                other => {
                    tracing::debug!(kind = other, "todo target not supported yet; left out");
                    return None;
                }
            };
            Some(FeedEntry {
                item: item(connector, item_type, &project, target),
                thread: Some(todo.id.to_string()),
                reason: Some(reason(&todo.action_name)),
                unread: true,
                position: None,
                board_status: None,
                board_color: None,
                keep_stored_item: false,
            })
        })
        .collect();
    Ok(poll(entries, state, quota))
}

pub(crate) async fn review_requests(connector: &GitLabConnector, state: &FeedState) -> Result<Poll> {
    let username = connector.username().await?;
    let first = Request::get("/merge_requests")
        .query("scope", "all")
        .query("state", "opened")
        .query("reviewer_username", username)
        .query("per_page", PER_PAGE);
    let (requests, quota) = pages::<api::Target>(connector, first).await?;
    let entries = requests
        .into_iter()
        .filter_map(|request| {
            // `group/sub/app!12`: the project, across projects.
            let project = request.references.as_ref()?.full.rsplit_once('!')?.0.to_owned();
            Some(FeedEntry {
                item: item(connector, ItemType::MergeRequest, &project, request),
                thread: None,
                reason: Some(Reason::ReviewRequested),
                unread: false,
                position: None,
                board_status: None,
                board_color: None,
                keep_stored_item: false,
            })
        })
        .collect();
    Ok(poll(entries, state, quota))
}

fn poll(entries: Vec<FeedEntry>, state: &FeedState, quota: Option<Quota>) -> Poll {
    Poll {
        entries,
        unchanged: false,
        complete: true,
        state: state.clone(),
        next_poll_after: None,
        quota,
    }
}

/// Every page of a list, following `Link: rel="next"`, at most [`MAX_PAGES`].
async fn pages<T: serde::de::DeserializeOwned>(
    connector: &GitLabConnector,
    first: Request,
) -> Result<(Vec<T>, Option<Quota>)> {
    let mut response: Response = connector.read.send(first).await?;
    let mut quota = response.quota();
    let mut all: Vec<T> = response.json()?;
    for _ in 1..MAX_PAGES {
        let Some(next) = response.next_page() else { break };
        response = connector.read.send(Request::get(next)).await?;
        quota = response.quota().or(quota);
        all.extend(response.json::<Vec<T>>()?);
    }
    if response.next_page().is_some() {
        tracing::warn!(
            connection = connector.connection,
            "more than {MAX_PAGES} pages; the oldest are left out"
        );
    }
    Ok((all, quota))
}

pub(crate) fn item(connector: &GitLabConnector, item_type: ItemType, project: &str, target: api::Target) -> Item {
    let key = match item_type {
        ItemType::MergeRequest => ItemKey::change(KIND, &connector.host, project, target.iid),
        _ => ItemKey::issue(KIND, &connector.host, project, target.iid),
    };
    let state = match target.state.as_str() {
        "merged" => ItemState::Merged,
        "closed" => ItemState::Closed,
        "opened" if target.draft => ItemState::Draft,
        "opened" => ItemState::Open,
        _ => ItemState::Unknown,
    };
    let updated_at = Timestamp::parse(&target.updated_at).unwrap_or(Timestamp(0));
    Item {
        key,
        connection: connector.connection.clone(),
        item_type,
        title: target.title,
        state,
        url: target.web_url,
        author: target.author.as_ref().map(|author| author.username.clone()),
        author_is_bot: target.author.as_ref().is_some_and(|author| author.bot),
        created_at: target.created_at.as_deref().and_then(Timestamp::parse),
        updated_at,
        labels: target
            .labels
            .into_iter()
            .map(|name| Label { name, color: None })
            .collect(),
        ext: None,
    }
}

/// GitLab's todo actions.
pub(crate) fn reason(action: &str) -> Reason {
    match action {
        "review_requested" => Reason::ReviewRequested,
        "approval_required" => Reason::ApprovalRequired,
        "mentioned" | "directly_addressed" => Reason::Mention,
        // `marked`: you added it yourself, you mean to do it.
        "assigned" | "marked" => Reason::Assigned,
        "build_failed" => Reason::CiFailed,
        "unmergeable" => Reason::Unmergeable,
        _ => Reason::Other,
    }
}
