//! A merge request's or an issue's details, as sections.

use gargouille_model::{
    Check, CheckConclusion, CheckStatus, Comment, Fact, MergeMethod, MergeStatus, Mergeability, Review, ReviewState,
    Section, Timestamp,
};
use gargouille_source::Result;
use gargouille_source::http::{Request, Transport};

use crate::{api, project_id};

/// The latest comments shown.
const COMMENTS: usize = 50;

/// Description, facts, merge box (while open), reviewers, the head pipeline and the latest
/// comments of merge request `iid` in `project`.
pub(crate) async fn merge_request(transport: &dyn Transport, project: &str, iid: u64) -> Result<Vec<Section>> {
    let project = format!("/projects/{}", project_id(project));
    let base = format!("{project}/merge_requests/{iid}");
    let (request, reviewers, settings, comments) = futures::try_join!(
        get::<api::MergeRequest>(transport, Request::get(base.clone())),
        get::<Vec<api::Reviewer>>(transport, Request::get(format!("{base}/reviewers"))),
        get::<api::ProjectSettings>(transport, Request::get(project.clone())),
        comments(transport, &base),
    )?;

    let mut facts = vec![
        fact("target", &request.target_branch),
        fact("source", &request.source_branch),
    ];
    if !request.changes_count.is_empty() {
        facts.push(fact("changes", &request.changes_count));
    }
    let mut sections = vec![Section::Description(request.description.clone()), Section::Facts(facts)];
    if request.state == "opened" {
        sections.push(Section::Merge(mergeability(&request, &settings)));
    }
    sections.push(Section::Reviews(reviewers.into_iter().filter_map(review).collect()));
    sections.push(Section::Checks(
        request.head_pipeline.into_iter().map(pipeline).collect(),
    ));
    sections.push(Section::Discussion(comments));
    Ok(sections)
}

/// The description and the latest comments of issue `iid` in `project`.
pub(crate) async fn issue(transport: &dyn Transport, project: &str, iid: u64) -> Result<Vec<Section>> {
    let base = format!("/projects/{}/issues/{iid}", project_id(project));
    let (issue, comments) = futures::try_join!(
        get::<api::Target>(transport, Request::get(base.clone())),
        comments(transport, &base),
    )?;
    Ok(vec![
        Section::Description(issue.description),
        Section::Discussion(comments),
    ])
}

async fn get<T: serde::de::DeserializeOwned>(transport: &dyn Transport, request: Request) -> Result<T> {
    transport.send(request).await?.json()
}

/// The latest [`COMMENTS`] comments, oldest first; GitLab's own events (pushes, label changes)
/// are left out.
async fn comments(transport: &dyn Transport, base: &str) -> Result<Vec<Comment>> {
    let notes: Vec<api::Note> = get(
        transport,
        Request::get(format!("{base}/notes"))
            .query("sort", "desc")
            .query("order_by", "created_at")
            .query("per_page", "100"),
    )
    .await?;
    let mut comments: Vec<Comment> = notes
        .into_iter()
        .filter(|note| !note.system)
        .take(COMMENTS)
        .map(|note| Comment {
            author_is_bot: note.author.bot,
            author: note.author.username,
            body: note.body,
            at: Timestamp::parse(&note.created_at).unwrap_or(Timestamp(0)),
        })
        .collect();
    comments.reverse();
    Ok(comments)
}

fn fact(label: &str, value: &str) -> Fact {
    Fact {
        label: label.to_owned(),
        value: value.to_owned(),
    }
}

/// GitLab's merge widget as a merge box: what blocks it, the methods the project's squash option
/// allows (a checkbox there, a method here), auto-merge.
fn mergeability(request: &api::MergeRequest, settings: &api::ProjectSettings) -> Mergeability {
    let blocked = |reason: &str| MergeStatus::Blocked(reason.to_owned());
    let status = match request.detailed_merge_status.as_str() {
        _ if request.draft => MergeStatus::Draft,
        "mergeable" => MergeStatus::Clean,
        "conflict" | "broken_status" => MergeStatus::Conflicts,
        "draft_status" => MergeStatus::Draft,
        "need_rebase" => MergeStatus::Behind,
        "checking" | "unchecked" | "preparing" | "approvals_syncing" | "" => MergeStatus::Checking,
        "not_approved" => blocked("it needs approval"),
        "requested_changes" => blocked("changes were requested"),
        "discussions_not_resolved" => blocked("threads are not resolved"),
        "ci_must_pass" => blocked("the pipeline must succeed"),
        "ci_still_running" => blocked("the pipeline is still running"),
        _ => blocked("the project's rules are not met"),
    };
    let methods = match settings.squash_option.as_str() {
        "never" => vec![MergeMethod::Merge],
        "always" => vec![MergeMethod::Squash],
        _ if request.squash => vec![MergeMethod::Squash, MergeMethod::Merge],
        _ => vec![MergeMethod::Merge, MergeMethod::Squash],
    };
    let can_merge = request.user.as_ref().is_some_and(|user| user.can_merge);
    Mergeability {
        can_merge: can_merge && status == MergeStatus::Clean,
        can_bypass: false,
        can_update_branch: can_merge && status == MergeStatus::Behind,
        status,
        methods,
        head_sha: request.sha.clone(),
        auto_merge: request.merge_when_pipeline_succeeds || request.auto_merge_enabled,
        queue: None,
    }
}

/// A reviewer's state; `None` for someone listed who is not a reviewer in any sense.
fn review(reviewer: api::Reviewer) -> Option<Review> {
    let state = match reviewer.state.as_str() {
        "approved" => ReviewState::Approved,
        "requested_changes" => ReviewState::ChangesRequested,
        "reviewed" => ReviewState::Commented,
        "unreviewed" | "review_started" | "" => ReviewState::Requested,
        _ => return None,
    };
    Some(Review {
        reviewer: reviewer.user.username,
        state,
        body: None,
        at: None,
    })
}

/// The head pipeline as a check.
fn pipeline(pipeline: api::Pipeline) -> Check {
    let (status, conclusion) = match pipeline.status.as_str() {
        "success" => (CheckStatus::Completed, Some(CheckConclusion::Success)),
        "failed" => (CheckStatus::Completed, Some(CheckConclusion::Failure)),
        "canceled" => (CheckStatus::Completed, Some(CheckConclusion::Cancelled)),
        "skipped" | "manual" => (CheckStatus::Completed, Some(CheckConclusion::Skipped)),
        "running" => (CheckStatus::InProgress, None),
        _ => (CheckStatus::Queued, None),
    };
    Check {
        name: "pipeline".to_owned(),
        status,
        conclusion,
        url: pipeline.web_url,
        run_id: Some(pipeline.id.to_string()),
        job_id: None,
        started_at: pipeline.created_at.as_deref().and_then(Timestamp::parse),
        completed_at: pipeline.finished_at.as_deref().and_then(Timestamp::parse),
    }
}
