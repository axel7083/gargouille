//! What a click may do on a merge request or an issue, and doing it with the write token.

use gargouille_model::{
    Action, CheckConclusion, CheckStatus, Item, ItemRef, ItemState, ItemType, MergeMethod, MergeStatus, Section,
};
use gargouille_source::http::{Method, Request};
use gargouille_source::{Error, Receipt, Result, Target};

use crate::{GitLabConnector, project_id};

/// The actions of `item` with `sections`: done, a comment; on an open merge request, its merge
/// box's (merge with each allowed method for the head commit shown, merge when the pipeline
/// succeeds, rebase) and a retry of its failed pipeline.
pub(crate) fn actions(item: &Item, sections: &[Section]) -> Vec<Action> {
    let mut actions = vec![Action::MarkDone, Action::Comment { body: String::new() }];
    let open = item.item_type == ItemType::MergeRequest
        && matches!(item.state, ItemState::Open | ItemState::Draft | ItemState::Unknown);
    if !open {
        return actions;
    }
    if let Some(merge) = sections.iter().find_map(|section| match section {
        Section::Merge(merge) => Some(merge),
        _ => None,
    }) {
        if merge.status != MergeStatus::Draft {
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
            actions.push(Action::UpdateBranch { rebase: true });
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
    actions.extend(
        runs.into_iter()
            .map(|run| Action::RerunFailed { run_id: run.to_owned() }),
    );
    actions
}

/// Performs `action` on `target`, the write token's.
pub(crate) async fn perform(connector: &GitLabConnector, target: &Target, action: &Action) -> Result<Receipt> {
    let project = format!("/projects/{}", project_id(target.key.path()));
    let (noun, iid) = match target.key.item() {
        ItemRef::Change(iid) => ("merge_requests", *iid),
        ItemRef::Issue(iid) => ("issues", *iid),
        ItemRef::Ticket(_) => return Err(Error::Unsupported),
    };
    let item = format!("{project}/{noun}/{iid}");
    let change = |path: &str| {
        if noun == "merge_requests" {
            Ok(format!("{item}/{path}"))
        } else {
            Err(Error::Unsupported)
        }
    };
    let request = match action {
        Action::MarkDone => {
            // Done on GitLab is a todo's: without one, there is none.
            let todo = target.thread.as_deref().ok_or(Error::NotFound)?;
            Request::new(Method::Post, format!("/todos/{todo}/mark_as_done"))
        }
        Action::Comment { body } => {
            if body.trim().is_empty() {
                return Err(Error::Other("an empty comment is not posted".to_owned()));
            }
            Request::new(Method::Post, format!("{item}/notes")).json(serde_json::json!({ "body": body }))
        }
        Action::Merge {
            method,
            head_sha,
            message,
        } => {
            let mut body = serde_json::json!({ "sha": head_sha, "squash": *method == MergeMethod::Squash });
            if let Some(message) = message {
                body["merge_commit_message"] = message.clone().into();
            }
            Request::new(Method::Put, change("merge")?).json(body)
        }
        // `auto_merge` since GitLab 17; `merge_when_pipeline_succeeds` before.
        Action::AutoMerge { enable: true, method } => {
            Request::new(Method::Put, change("merge")?).json(serde_json::json!({
                "squash": *method == Some(MergeMethod::Squash),
                "auto_merge": true,
                "merge_when_pipeline_succeeds": true,
            }))
        }
        Action::AutoMerge { enable: false, .. } => {
            Request::new(Method::Post, change("cancel_merge_when_pipeline_succeeds")?)
        }
        Action::UpdateBranch { rebase: true } => Request::new(Method::Put, change("rebase")?),
        Action::RerunFailed { run_id } => {
            if run_id.is_empty() || !run_id.chars().all(|c| c.is_ascii_digit()) {
                return Err(Error::Other(format!("not a pipeline: {run_id:?}")));
            }
            Request::new(Method::Post, format!("{project}/pipelines/{run_id}/retry"))
        }
        _ => return Err(Error::Unsupported),
    };
    let response = connector.write.send(request).await?;
    Ok(Receipt {
        quota: response.quota(),
        ..Receipt::default()
    })
}
