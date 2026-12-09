//! A merge request's or an issue's details, as sections.

use gargouille_model::{
    Check, CheckConclusion, CheckStatus, CheckStep, Comment, Fact, ItemKey, Link, MergeMethod, MergeStatus,
    Mergeability, Relation, Review, ReviewState, Section, Timestamp,
};
use gargouille_source::http::{Request, Transport};
use gargouille_source::{Error, Fetched, Result};

use crate::{KIND, api, project_id};

/// The latest comments shown.
const COMMENTS: usize = 50;

/// Description, facts, merge box (while open), reviewers and the approval rules still to meet,
/// the head pipeline and the latest comments of merge request `iid` in `project`. With `me` (the
/// user's username), the user's reviews are marked: theirs, or asked of them as a reviewer or an
/// approver.
pub(crate) async fn merge_request(
    transport: &dyn Transport,
    project: &str,
    iid: u64,
    me: Option<&str>,
) -> Result<Vec<Section>> {
    let project = format!("/projects/{}", project_id(project));
    let base = format!("{project}/merge_requests/{iid}");
    let (request, reviewers, rules, settings, notes) = futures::try_join!(
        get::<api::MergeRequest>(transport, Request::get(base.clone())),
        get::<Vec<api::Reviewer>>(transport, Request::get(format!("{base}/reviewers"))),
        approval_rules(transport, &base),
        get::<api::ProjectSettings>(transport, Request::get(project.clone())),
        notes(transport, &base),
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
    let by_me = request
        .author
        .as_ref()
        .is_some_and(|author| me.is_some_and(|me| me.eq_ignore_ascii_case(&author.username)));
    sections.push(Section::Reviews(reviews(reviewers, rules, &notes, me, by_me)));
    sections.push(Section::Checks(
        request.head_pipeline.into_iter().map(pipeline).collect(),
    ));
    sections.push(Section::Discussion(comments(notes)));
    Ok(sections)
}

/// The approval rules of a merge request; none where GitLab has none to say (an edition
/// without them, a token that may not see them).
async fn approval_rules(transport: &dyn Transport, base: &str) -> Result<Vec<api::ApprovalRule>> {
    match get::<api::ApprovalState>(transport, Request::get(format!("{base}/approval_state"))).await {
        Ok(state) => Ok(state.rules),
        Err(Error::NotFound | Error::Unauthorized(_)) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

/// The reviewers, then each approval rule still to meet as `@rule`. With `me` (and `by_me` when
/// the change is the user's), the user's are marked: their own review, or asked of them as a reviewer or an approver of a rule they did not
/// approve yet. A request for changes followed by a push (GitLab's "added a commit" event) is out
/// of date.
fn reviews(
    reviewers: Vec<api::Reviewer>,
    rules: Vec<api::ApprovalRule>,
    notes: &[api::Note],
    me: Option<&str>,
    by_me: bool,
) -> Vec<Review> {
    let is_me = |username: &str| me.is_some_and(|me| me.eq_ignore_ascii_case(username));
    let mut reviews: Vec<Review> = reviewers
        .into_iter()
        .filter_map(review)
        .map(|mut review| {
            review.mine = is_me(&review.reviewer);
            review.outdated =
                review.state == ReviewState::ChangesRequested && pushed_since_changes(notes, &review.reviewer);
            review
        })
        .collect();
    for rule in rules.into_iter().filter(|rule| !rule.approved) {
        let eligible = rule.eligible_approvers.iter().any(|user| is_me(&user.username));
        let approved = rule.approved_by.iter().any(|user| is_me(&user.username));
        reviews.push(Review {
            reviewer: format!("@{}", rule.name),
            state: ReviewState::Requested,
            body: None,
            at: None,
            // The author may be eligible: never asked to approve their own change.
            mine: eligible && !approved && !by_me,
            outdated: false,
        });
    }
    reviews
}

/// Whether a commit was added after `reviewer` last asked for changes, by GitLab's own events
/// among the latest `notes` (newest first).
fn pushed_since_changes(notes: &[api::Note], reviewer: &str) -> bool {
    let event = |note: &&api::Note, starts: &str| note.system && note.body.starts_with(starts);
    let Some(asked) = notes
        .iter()
        .find(|note| event(note, "requested changes") && note.author.username.eq_ignore_ascii_case(reviewer))
        .and_then(|note| Timestamp::parse(&note.created_at))
    else {
        return false;
    };
    notes.iter().any(|note| {
        event(&note, "added ")
            && note.body.contains(" commit")
            && Timestamp::parse(&note.created_at).is_some_and(|at| at > asked)
    })
}

/// The description, the merge requests closing it, and the latest comments of issue `iid` in
/// `project` on `host`.
pub(crate) async fn issue(transport: &dyn Transport, host: &str, project: &str, iid: u64) -> Result<Vec<Section>> {
    let base = format!("/projects/{}/issues/{iid}", project_id(project));
    let (issue, notes, closing) = futures::try_join!(
        get::<api::Target>(transport, Request::get(base.clone())),
        notes(transport, &base),
        async {
            // The issue reads without them (merge requests turned off, a Guest): they only add a
            // way to close it.
            let closing = get::<Vec<api::Closing>>(transport, Request::get(format!("{base}/closed_by"))).await;
            Ok(closing.unwrap_or_else(|error| {
                tracing::debug!("the merge requests closing an issue are not read: {error}");
                Vec::new()
            }))
        },
    )?;
    let closing: Vec<Link> = closing
        .into_iter()
        .filter_map(|change| {
            // `acme/tools/cli!12`: the project is before the last `!`.
            let (path, _) = change.references.full.rsplit_once('!')?;
            Some(Link {
                relation: Relation::ClosedBy,
                key: ItemKey::change(KIND, host, path, change.iid),
            })
        })
        .collect();
    let mut sections = vec![Section::Description(issue.description)];
    if !closing.is_empty() {
        sections.push(Section::Links(closing));
    }
    sections.push(Section::Discussion(comments(notes)));
    Ok(sections)
}

async fn get<T: serde::de::DeserializeOwned>(transport: &dyn Transport, request: Request) -> Result<T> {
    transport.send(request).await?.json()
}

/// The latest notes, newest first: comments and GitLab's own events.
async fn notes(transport: &dyn Transport, base: &str) -> Result<Vec<api::Note>> {
    get(
        transport,
        Request::get(format!("{base}/notes"))
            .query("sort", "desc")
            .query("order_by", "created_at")
            .query("per_page", "100"),
    )
    .await
}

/// The latest [`COMMENTS`] comments of `notes`, oldest first; GitLab's own events (pushes,
/// label changes) are left out.
fn comments(notes: Vec<api::Note>) -> Vec<Comment> {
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
    comments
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
        auto_merge_allowed: true,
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
        mine: false,
        outdated: false,
    })
}

/// The head pipeline as a check.
/// The running pipelines among `checks` of `project`, their jobs read again as their steps (in
/// the order they run); a pipeline whose jobs all ended ends with them (failed when one did).
/// The other checks as they were; nothing running is [`Fetched::Unchanged`], nothing read.
pub(crate) async fn live_checks(
    transport: &dyn Transport,
    project: &str,
    checks: &[Check],
) -> Result<Fetched<Vec<Check>>> {
    let project = format!("/projects/{}", project_id(project));
    let mut checks = checks.to_vec();
    let mut read = false;
    for check in &mut checks {
        let Some(id) = check
            .run_id
            .as_deref()
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_digit()))
        else {
            continue;
        };
        if check.status == CheckStatus::Completed {
            continue;
        }
        let mut jobs: Vec<api::Job> = get(
            transport,
            Request::get(format!("{project}/pipelines/{id}/jobs")).query("per_page", "100"),
        )
        .await?;
        jobs.sort_by_key(|job| job.id);
        check.steps = jobs.iter().map(job_step).collect();
        if !jobs.is_empty() && check.steps.iter().all(|step| step.status == CheckStatus::Completed) {
            check.status = CheckStatus::Completed;
            let failed = check
                .steps
                .iter()
                .any(|step| step.conclusion == Some(CheckConclusion::Failure));
            check.conclusion = Some(if failed {
                CheckConclusion::Failure
            } else {
                CheckConclusion::Success
            });
        } else if check.steps.iter().any(|step| step.status == CheckStatus::InProgress) {
            check.status = CheckStatus::InProgress;
        }
        read = true;
    }
    Ok(if read {
        Fetched::Fresh {
            value: checks,
            validator: None,
        }
    } else {
        Fetched::Unchanged
    })
}

/// A pipeline's job, as a step of its check.
fn job_step(job: &api::Job) -> CheckStep {
    let (status, conclusion) = match job.status.as_str() {
        "success" => (CheckStatus::Completed, Some(CheckConclusion::Success)),
        "failed" => (CheckStatus::Completed, Some(CheckConclusion::Failure)),
        "canceled" => (CheckStatus::Completed, Some(CheckConclusion::Cancelled)),
        "skipped" | "manual" => (CheckStatus::Completed, Some(CheckConclusion::Skipped)),
        "running" => (CheckStatus::InProgress, None),
        _ => (CheckStatus::Queued, None),
    };
    CheckStep {
        name: job.name.clone(),
        status,
        conclusion,
    }
}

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
        steps: Vec::new(),
    }
}
