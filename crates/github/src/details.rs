//! A pull request's or an issue's details, as sections.

use std::collections::HashMap;

use gargouille_model::{
    Check, CheckConclusion, CheckStatus, Comment, Fact, MergeMethod, MergeStatus, Mergeability, Review, ReviewState,
    Section, Timestamp,
};
use gargouille_source::Result;
use gargouille_source::http::{Request, Transport};

use crate::api;

/// The latest comments shown.
const COMMENTS: usize = 50;
/// Pages read at most for one list (reviews, check runs): 1 000 entries.
const MAX_PAGES: usize = 10;

/// Description, facts, merge box (while open), reviews, checks and the latest comments of pull
/// request `number` in `repository`.
pub(crate) async fn pull_request(transport: &dyn Transport, repository: &str, number: u64) -> Result<Vec<Section>> {
    let base = format!("/repos/{repository}");
    let (pull, reviews, settings, comments) = futures::try_join!(
        get::<api::Pull>(transport, Request::get(format!("{base}/pulls/{number}"))),
        pages::<api::Review, Vec<api::Review>>(
            transport,
            Request::get(format!("{base}/pulls/{number}/reviews")).query("per_page", "100"),
            |page| page,
        ),
        get::<api::RepositorySettings>(transport, Request::get(base.clone())),
        comments(transport, &base, number),
    )?;
    let commit = format!("{base}/commits/{}", pull.head.sha);
    let (runs, statuses) = futures::try_join!(
        pages::<api::CheckRun, api::CheckRuns>(
            transport,
            Request::get(format!("{commit}/check-runs")).query("per_page", "100"),
            |page| page.check_runs,
        ),
        get::<api::CombinedStatus>(
            transport,
            Request::get(format!("{commit}/status")).query("per_page", "100")
        ),
    )?;

    let mut sections = vec![
        Section::Description(pull.body.clone()),
        Section::Facts(vec![
            fact("base", &pull.base.name),
            fact("head", &pull.head.name),
            fact("changes", &format!("+{} −{}", pull.additions, pull.deletions)),
            fact("files", &pull.changed_files.to_string()),
        ]),
    ];
    if pull.state == "open" && !pull.merged {
        sections.push(Section::Merge(mergeability(&pull, &settings)));
    }
    sections.push(Section::Reviews(reviews_of(&pull, reviews)));
    let checks = runs
        .into_iter()
        .map(check)
        .chain(statuses.statuses.into_iter().map(status_check))
        .collect();
    sections.push(Section::Checks(checks));
    sections.push(Section::Discussion(comments));
    Ok(sections)
}

/// The description and the latest comments of issue `number` in `repository`.
pub(crate) async fn issue(transport: &dyn Transport, repository: &str, number: u64) -> Result<Vec<Section>> {
    let base = format!("/repos/{repository}");
    let (issue, comments) = futures::try_join!(
        get::<api::Issue>(transport, Request::get(format!("{base}/issues/{number}"))),
        comments(transport, &base, number),
    )?;
    Ok(vec![Section::Description(issue.body), Section::Discussion(comments)])
}

async fn get<T: serde::de::DeserializeOwned>(transport: &dyn Transport, request: Request) -> Result<T> {
    transport.send(request).await?.json()
}

/// Every page of a list, following `Link: rel="next"`, at most [`MAX_PAGES`].
async fn pages<T, P: serde::de::DeserializeOwned>(
    transport: &dyn Transport,
    first: Request,
    entries: impl Fn(P) -> Vec<T>,
) -> Result<Vec<T>> {
    let mut response = transport.send(first).await?;
    let mut all = entries(response.json()?);
    for _ in 1..MAX_PAGES {
        let Some(next) = response.next_page() else { break };
        response = transport.send(Request::get(next)).await?;
        all.extend(entries(response.json()?));
    }
    Ok(all)
}

/// The latest [`COMMENTS`] comments. GitHub lists them oldest first: read the last page, and the
/// one before when the last is short.
async fn comments(transport: &dyn Transport, base: &str, number: u64) -> Result<Vec<Comment>> {
    let first = transport
        .send(Request::get(format!("{base}/issues/{number}/comments")).query("per_page", COMMENTS.to_string()))
        .await?;
    let mut page: Vec<api::Comment> = match first.last_page() {
        Some(last) => {
            let last = transport.send(Request::get(last)).await?;
            let mut page: Vec<api::Comment> = last.json()?;
            if page.len() < COMMENTS
                && let Some(previous) = last.prev_page()
            {
                let mut before: Vec<api::Comment> = transport.send(Request::get(previous)).await?.json()?;
                before.append(&mut page);
                page = before;
            }
            page
        }
        None => first.json()?,
    };
    let skip = page.len().saturating_sub(COMMENTS);
    page.drain(..skip);
    Ok(page
        .into_iter()
        .map(|comment| Comment {
            author: comment
                .user
                .as_ref()
                .map_or_else(String::new, |user| user.login.clone()),
            author_is_bot: comment.user.as_ref().is_some_and(api::User::is_bot),
            body: comment.body,
            at: Timestamp::parse(&comment.created_at).unwrap_or(Timestamp(0)),
        })
        .collect())
}

fn fact(label: &str, value: &str) -> Fact {
    Fact {
        label: label.to_owned(),
        value: value.to_owned(),
    }
}

fn mergeability(pull: &api::Pull, settings: &api::RepositorySettings) -> Mergeability {
    let status = match pull.mergeable_state.as_deref() {
        _ if pull.draft => MergeStatus::Draft,
        Some("clean" | "has_hooks") => MergeStatus::Clean,
        Some("unstable") => MergeStatus::Unstable,
        Some("behind") => MergeStatus::Behind,
        Some("dirty") => MergeStatus::Conflicts,
        Some("blocked") => MergeStatus::Blocked("required reviews or checks are missing".to_owned()),
        _ => MergeStatus::Checking,
    };
    let methods = [
        (settings.allow_merge_commit, MergeMethod::Merge),
        (settings.allow_squash_merge, MergeMethod::Squash),
        (settings.allow_rebase_merge, MergeMethod::Rebase),
    ]
    .into_iter()
    .filter_map(|(allowed, method)| allowed.then_some(method))
    .collect();
    Mergeability {
        can_merge: matches!(status, MergeStatus::Clean | MergeStatus::Unstable),
        can_bypass: false,
        can_update_branch: status == MergeStatus::Behind,
        status,
        methods,
        head_sha: pull.head.sha.clone(),
        auto_merge: pull.auto_merge.is_some(),
        queue: None,
    }
}

/// Each reviewer's latest review, then who is still asked (users, then teams as `@team`).
fn reviews_of(pull: &api::Pull, reviews: Vec<api::Review>) -> Vec<Review> {
    let mut latest: Vec<Review> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for review in reviews {
        let Some(user) = review.user else { continue };
        let state = match review.state.as_str() {
            "APPROVED" => ReviewState::Approved,
            "CHANGES_REQUESTED" => ReviewState::ChangesRequested,
            "DISMISSED" => ReviewState::Dismissed,
            "COMMENTED" => ReviewState::Commented,
            _ => continue,
        };
        let review = Review {
            reviewer: user.login.clone(),
            state,
            body: review.body.filter(|body| !body.is_empty()),
            at: review.submitted_at.as_deref().and_then(Timestamp::parse),
        };
        match index.get(&user.login) {
            // A comment after an approval does not withdraw it.
            Some(&at) if state == ReviewState::Commented && latest[at].state != ReviewState::Commented => {}
            Some(&at) => latest[at] = review,
            None => {
                index.insert(user.login, latest.len());
                latest.push(review);
            }
        }
    }
    let requested = pull
        .requested_reviewers
        .iter()
        .map(|user| user.login.clone())
        .chain(pull.requested_teams.iter().map(|team| format!("@{}", team.slug)));
    for reviewer in requested {
        // Asked again: the new request replaces the old review.
        let review = Review {
            reviewer: reviewer.clone(),
            state: ReviewState::Requested,
            body: None,
            at: None,
        };
        match index.get(&reviewer) {
            Some(&at) => latest[at] = review,
            None => latest.push(review),
        }
    }
    latest
}

/// A commit status, as a check.
fn status_check(status: api::Status) -> Check {
    let (state, conclusion) = match status.state.as_str() {
        "success" => (CheckStatus::Completed, Some(CheckConclusion::Success)),
        "pending" => (CheckStatus::InProgress, None),
        _ => (CheckStatus::Completed, Some(CheckConclusion::Failure)),
    };
    Check {
        name: status.context,
        status: state,
        conclusion,
        url: status.target_url,
        run_id: None,
        job_id: None,
        started_at: status.created_at.as_deref().and_then(Timestamp::parse),
        completed_at: (state == CheckStatus::Completed)
            .then(|| status.updated_at.as_deref().and_then(Timestamp::parse))
            .flatten(),
    }
}

fn check(run: api::CheckRun) -> Check {
    let status = match run.status.as_str() {
        "completed" => CheckStatus::Completed,
        "in_progress" => CheckStatus::InProgress,
        _ => CheckStatus::Queued,
    };
    let conclusion = run.conclusion.as_deref().map(|conclusion| match conclusion {
        "success" => CheckConclusion::Success,
        "skipped" => CheckConclusion::Skipped,
        "cancelled" => CheckConclusion::Cancelled,
        "neutral" => CheckConclusion::Neutral,
        "timed_out" => CheckConclusion::TimedOut,
        _ => CheckConclusion::Failure,
    });
    // An Actions job links to …/actions/runs/<run>/job/<job>.
    let ids = run.html_url.as_deref().and_then(|url| {
        let (_, rest) = url.split_once("/actions/runs/")?;
        let mut parts = rest.split('/');
        let run = parts.next()?.to_owned();
        let job = (parts.next() == Some("job"))
            .then(|| parts.next())
            .flatten()
            .map(str::to_owned);
        Some((run, job))
    });
    Check {
        name: run.name,
        status,
        conclusion,
        url: run.html_url,
        run_id: ids.as_ref().map(|(run, _)| run.clone()),
        job_id: ids.and_then(|(_, job)| job),
        started_at: run.started_at.as_deref().and_then(Timestamp::parse),
        completed_at: run.completed_at.as_deref().and_then(Timestamp::parse),
    }
}
