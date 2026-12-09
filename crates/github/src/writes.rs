//! What a click may do on a pull request or an issue, and doing it with the write token: REST
//! where it can, GraphQL for what REST cannot (ready for review, auto-merge).

use gargouille_model::{
    Action, CheckConclusion, CheckStatus, ItemKey, ItemRef, ItemState, MergeMethod, MergeStatus, Section,
};
use gargouille_source::http::{Method, Request, Response};
use gargouille_source::{Error, Receipt, Result, Target};
use serde::Deserialize;

use crate::GitHubConnector;

/// The actions of an item in `state` with `sections`: done, a comment; on an open pull
/// request, its merge box's (merge with each allowed method for the head commit shown, merge when
/// ready, update the branch, ready for review) and a rerun per failed Actions run.
pub(crate) fn actions(state: ItemState, sections: &[Section]) -> Vec<Action> {
    let mut actions = vec![Action::MarkDone, Action::Comment { body: String::new() }];
    let open = matches!(state, ItemState::Open | ItemState::Draft | ItemState::Unknown);
    let merge = sections.iter().find_map(|section| match section {
        Section::Merge(merge) => Some(merge),
        _ => None,
    });
    if let Some(merge) = merge.filter(|_| open) {
        if merge.status == MergeStatus::Draft {
            actions.push(Action::ReadyForReview);
        } else {
            actions.extend(merge.methods.iter().map(|&method| Action::Merge {
                method,
                head_sha: merge.head_sha.clone(),
                message: None,
            }));
        }
        if merge.auto_merge {
            actions.push(Action::AutoMerge {
                enable: false,
                method: None,
            });
        } else if matches!(merge.status, MergeStatus::Blocked(_) | MergeStatus::Checking)
            && let Some(&method) = merge.methods.first()
        {
            actions.push(Action::AutoMerge {
                enable: true,
                method: Some(method),
            });
        }
        if merge.can_update_branch {
            actions.push(Action::UpdateBranch { rebase: false });
        }
    }
    let mut runs: Vec<&str> = Vec::new();
    for section in sections {
        let Section::Checks(checks) = section else { continue };
        for check in checks {
            let failed = check.status == CheckStatus::Completed
                && matches!(
                    check.conclusion,
                    Some(CheckConclusion::Failure | CheckConclusion::TimedOut | CheckConclusion::Cancelled)
                );
            if let Some(run) = check.run_id.as_deref().filter(|run| failed && !runs.contains(run)) {
                runs.push(run);
            }
        }
    }
    if open {
        actions.extend(
            runs.into_iter()
                .map(|run| Action::RerunFailed { run_id: run.to_owned() }),
        );
    }
    actions
}

/// Performs `action` on `target`, the write token's.
pub(crate) async fn perform(connector: &GitHubConnector, target: &Target, action: &Action) -> Result<Receipt> {
    let (repository, number) = repository_and_number(&target.key)?;
    let repo = format!("/repos/{repository}");
    only_on_a_pull_request(target, action)?;
    let response = match action {
        Action::MarkDone => {
            // Done on GitHub is a notification's: without a thread there is none.
            let thread = target.thread.as_deref().ok_or(Error::NotFound)?;
            send(
                connector,
                Request::new(Method::Delete, format!("/notifications/threads/{thread}")),
            )
            .await?
        }
        Action::Comment { body } => {
            if body.trim().is_empty() {
                return Err(Error::Other("an empty comment is not posted".to_owned()));
            }
            let response = send(
                connector,
                Request::new(Method::Post, format!("{repo}/issues/{number}/comments"))
                    .json(serde_json::json!({ "body": body })),
            )
            .await?;
            let created: Created = response.json()?;
            return Ok(Receipt {
                link: created.html_url,
                quota: response.quota(),
                ..Receipt::default()
            });
        }
        Action::Merge {
            method,
            head_sha,
            message,
        } => {
            let mut body = serde_json::json!({ "merge_method": method_name(*method), "sha": head_sha });
            if let Some(message) = message {
                body["commit_message"] = message.clone().into();
            }
            send(
                connector,
                Request::new(Method::Put, format!("{repo}/pulls/{number}/merge")).json(body),
            )
            .await?
        }
        Action::RerunFailed { run_id } => {
            if run_id.is_empty() || !run_id.chars().all(|c| c.is_ascii_digit()) {
                return Err(Error::Other(format!("not an Actions run: {run_id:?}")));
            }
            send(
                connector,
                Request::new(Method::Post, format!("{repo}/actions/runs/{run_id}/rerun-failed-jobs")),
            )
            .await?
        }
        Action::UpdateBranch { rebase: false } => {
            send(
                connector,
                Request::new(Method::Put, format!("{repo}/pulls/{number}/update-branch")).json(serde_json::json!({})),
            )
            .await?
        }
        Action::ReadyForReview => {
            let id = node_id(connector, &repo, number).await?;
            mutation(
                connector,
                "mutation($id: ID!) { markPullRequestReadyForReview(input: {pullRequestId: $id}) { clientMutationId } }",
                serde_json::json!({ "id": id }),
            )
            .await?
        }
        Action::AutoMerge { enable: true, method } => {
            let id = node_id(connector, &repo, number).await?;
            let method = method.unwrap_or(MergeMethod::Merge);
            mutation(
                connector,
                "mutation($id: ID!, $method: PullRequestMergeMethod!) { enablePullRequestAutoMerge(input: {pullRequestId: $id, mergeMethod: $method}) { clientMutationId } }",
                serde_json::json!({ "id": id, "method": method_name(method).to_ascii_uppercase() }),
            )
            .await?
        }
        Action::AutoMerge { enable: false, .. } => {
            let id = node_id(connector, &repo, number).await?;
            mutation(
                connector,
                "mutation($id: ID!) { disablePullRequestAutoMerge(input: {pullRequestId: $id}) { clientMutationId } }",
                serde_json::json!({ "id": id }),
            )
            .await?
        }
        _ => return Err(Error::Unsupported),
    };
    Ok(Receipt {
        quota: response.quota(),
        ..Receipt::default()
    })
}

/// Refuses a pull request's write on an issue: they share their numbers, so it would reach the
/// pull request numbered as the issue.
fn only_on_a_pull_request(target: &Target, action: &Action) -> Result<()> {
    let pull_only = matches!(
        action,
        Action::Merge { .. } | Action::UpdateBranch { .. } | Action::ReadyForReview | Action::AutoMerge { .. }
    );
    if pull_only && !matches!(target.key.item(), ItemRef::Change(_)) {
        return Err(Error::Unsupported);
    }
    Ok(())
}

fn repository_and_number(key: &ItemKey) -> Result<(&str, u64)> {
    match key.item() {
        ItemRef::Change(number) | ItemRef::Issue(number) => Ok((key.path(), *number)),
        ItemRef::Ticket(_) => Err(Error::Unsupported),
    }
}

async fn send(connector: &GitHubConnector, request: Request) -> Result<Response> {
    connector.write.send(request).await
}

/// GitHub's name of a merge method, as REST takes it.
fn method_name(method: MergeMethod) -> &'static str {
    match method {
        MergeMethod::Merge => "merge",
        MergeMethod::Squash => "squash",
        MergeMethod::Rebase => "rebase",
    }
}

#[derive(Debug, Deserialize)]
struct Created {
    html_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct NodeId {
    node_id: String,
}

/// The GraphQL id of pull request `number`.
async fn node_id(connector: &GitHubConnector, repo: &str, number: u64) -> Result<String> {
    let pull: NodeId = send(connector, Request::get(format!("{repo}/pulls/{number}")))
        .await?
        .json()?;
    Ok(pull.node_id)
}

#[derive(Debug, Deserialize)]
struct Answer {
    #[serde(default)]
    errors: Vec<GraphQlError>,
}

#[derive(Debug, Deserialize)]
struct GraphQlError {
    message: String,
    #[serde(rename = "type")]
    kind: Option<String>,
}

/// Sends `query` with `variables`; an error GitHub answers with (a 200 with `errors`) is one.
async fn mutation(connector: &GitHubConnector, query: &str, variables: serde_json::Value) -> Result<Response> {
    let response = send(
        connector,
        Request::new(Method::Post, connector.graphql())
            .json(serde_json::json!({ "query": query, "variables": variables })),
    )
    .await?;
    let answer: Answer = response.json()?;
    if let Some(error) = answer.errors.first() {
        return Err(match error.kind.as_deref() {
            Some("NOT_FOUND") => Error::NotFound,
            Some("FORBIDDEN") => Error::Unauthorized(error.message.clone()),
            _ => Error::Other(format!("GitHub: {}", error.message)),
        });
    }
    Ok(response)
}
