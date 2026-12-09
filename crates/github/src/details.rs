//! A pull request's or an issue's details, as sections.

use std::collections::HashMap;

use gargouille_model::{
    Check, CheckConclusion, CheckStatus, CheckStep, Comment, Fact, ItemKey, Link, MergeMethod, MergeStatus,
    Mergeability, Relation, Review, ReviewState, Section, Timestamp,
};
use gargouille_source::http::{Method, Request, Transport};
use gargouille_source::{Error, Fetched, Result, Validator};

use crate::me::Me;
use crate::{GitHubConnector, KIND, api};

/// The latest comments shown.
const COMMENTS: usize = 50;
/// Pages read at most for one list (reviews, check runs): 1 000 entries.
const MAX_PAGES: usize = 10;

/// What identifies a version of a pull request's details: the `ETag`s of the pull request and
/// of its head's check runs and status, and that head. A new review or comment changes the pull
/// request (its update time); CI changes the checks.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PullVersion {
    pull: String,
    head: String,
    runs: String,
    status: String,
}

impl PullVersion {
    fn validator(&self) -> Validator {
        Validator(format!(
            "pull {}\nhead {}\nruns {}\nstatus {}",
            self.pull, self.head, self.runs, self.status
        ))
    }

    fn parse(validator: &Validator) -> Option<Self> {
        let mut fields = HashMap::new();
        for line in validator.0.lines() {
            let (name, value) = line.split_once(' ')?;
            fields.insert(name, value.to_owned());
        }
        Some(Self {
            pull: fields.remove("pull")?,
            head: fields.remove("head")?,
            runs: fields.remove("runs")?,
            status: fields.remove("status")?,
        })
    }
}

/// Description, facts, merge box (while open), reviews, checks and the latest comments of pull
/// request `number` in `repository`. With `cached`, the pull request and its head's checks are
/// asked for conditionally first: three 304s (which cost no quota) are [`Fetched::Unchanged`].
pub(crate) async fn pull_request(
    connector: &GitHubConnector,
    repository: &str,
    number: u64,
    cached: Option<&Validator>,
) -> Result<Fetched<Vec<Section>>> {
    let transport = connector.read.as_ref();
    let base = format!("/repos/{repository}");
    let path = format!("{base}/pulls/{number}");
    let cached = cached.and_then(PullVersion::parse);
    let mut response = transport
        .send(Request::get(path.clone()).etag(cached.as_ref().map(|cached| cached.pull.clone())))
        .await?;
    if let Some(cached) = &cached
        && response.not_modified()
    {
        let commit = format!("{base}/commits/{}", cached.head);
        let (runs, status) = futures::try_join!(
            transport.send(runs_request(&commit).etag(Some(cached.runs.clone()))),
            transport.send(status_request(&commit).etag(Some(cached.status.clone()))),
        )?;
        if runs.not_modified() && status.not_modified() {
            return Ok(Fetched::Unchanged);
        }
        // The checks changed: read the whole again.
        response = transport.send(Request::get(path)).await?;
    }
    let pull: api::Pull = response.json()?;
    let pull_etag = response.etag().map(str::to_owned);
    // Which reviews are the user's; without an account (public data), none.
    let me = match connector.me().await {
        Ok(me) => Some(me),
        Err(Error::Unauthorized(_)) => None,
        Err(error) => return Err(error),
    };
    let (reviews, settings, comments) = futures::try_join!(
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
        pages_with_etag::<api::CheckRun, api::CheckRuns>(transport, runs_request(&commit), |page| page.check_runs),
        transport.send(status_request(&commit)),
    )?;
    let ((runs, runs_etag), status_etag) = (runs, statuses.etag().map(str::to_owned));
    let statuses: api::CombinedStatus = statuses.json()?;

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
    let owner = repository.split('/').next().unwrap_or_default();
    sections.push(Section::Reviews(reviews_of(&pull, reviews, me.as_deref(), owner)));
    let checks = runs
        .into_iter()
        .map(check)
        .chain(statuses.statuses.into_iter().map(status_check))
        .collect();
    sections.push(Section::Checks(checks));
    sections.push(Section::Discussion(comments));
    let validator = match (pull_etag, runs_etag, status_etag) {
        (Some(pull_etag), Some(runs), Some(status)) => Some(
            PullVersion {
                pull: pull_etag,
                head: pull.head.sha.clone(),
                runs,
                status,
            }
            .validator(),
        ),
        _ => None,
    };
    Ok(Fetched::Fresh {
        value: sections,
        validator,
    })
}

/// The first page of a commit's check runs.
fn runs_request(commit: &str) -> Request {
    Request::get(format!("{commit}/check-runs")).query("per_page", "100")
}

/// A commit's combined status.
fn status_request(commit: &str) -> Request {
    Request::get(format!("{commit}/status")).query("per_page", "100")
}

/// The description, the changes that close it, and the latest comments of issue `number` in
/// `repository`. With `cached` (the issue's `ETag`: a comment changes it too), a 304 is
/// [`Fetched::Unchanged`].
pub(crate) async fn issue(
    connector: &GitHubConnector,
    repository: &str,
    number: u64,
    cached: Option<&Validator>,
) -> Result<Fetched<Vec<Section>>> {
    let transport = connector.read.as_ref();
    let base = format!("/repos/{repository}");
    let response = transport
        .send(Request::get(format!("{base}/issues/{number}")).etag(cached.map(|cached| cached.0.clone())))
        .await?;
    if cached.is_some() && response.not_modified() {
        return Ok(Fetched::Unchanged);
    }
    let issue: api::Issue = response.json()?;
    let (comments, closing) = futures::try_join!(
        comments(transport, &base, number),
        closing_changes(connector, repository, number),
    )?;
    let mut sections = vec![Section::Description(issue.body)];
    if !closing.is_empty() {
        sections.push(Section::Links(closing));
    }
    sections.push(Section::Discussion(comments));
    Ok(Fetched::Fresh {
        value: sections,
        validator: response.etag().map(|etag| Validator(etag.to_owned())),
    })
}

/// The open pull requests that close issue `number` of `repository` once merged (GraphQL only
/// says it); none when GitHub cannot say (an older Enterprise Server).
async fn closing_changes(connector: &GitHubConnector, repository: &str, number: u64) -> Result<Vec<Link>> {
    const QUERY: &str = "query($owner: String!, $name: String!, $number: Int!) { repository(owner: $owner, name: $name) { issue(number: $number) { closedByPullRequestsReferences(first: 10) { nodes { number repository { nameWithOwner } } } } } }";
    let Some((owner, name)) = repository.split_once('/') else {
        return Ok(Vec::new());
    };
    let answer = connector
        .read
        .send(Request::new(Method::Post, connector.graphql()).json(serde_json::json!({
            "query": QUERY,
            "variables": { "owner": owner, "name": name, "number": number },
        })))
        .await
        .and_then(|response| response.json::<api::Closing>());
    // The issue reads without them: they only add a way to close it.
    let answer = match answer {
        Ok(answer) if answer.errors.is_empty() => answer,
        Ok(_) => {
            tracing::debug!("the changes closing an issue are not read: GitHub refused the query");
            return Ok(Vec::new());
        }
        Err(error) => {
            tracing::debug!("the changes closing an issue are not read: {error}");
            return Ok(Vec::new());
        }
    };
    Ok(answer
        .data
        .and_then(|data| data.repository)
        .and_then(|repository| repository.issue)
        .map_or_default(|issue| issue.closed_by_pull_requests_references.nodes)
        .into_iter()
        .map(|change| Link {
            relation: Relation::ClosedBy,
            key: ItemKey::change(KIND, &connector.host, &change.repository.name_with_owner, change.number),
        })
        .collect())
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
    Ok(pages_with_etag(transport, first, entries).await?.0)
}

/// Every page of a list, as [`pages`], and the first page's `ETag` when it is the only page: a
/// change on a later page leaves the first page's `ETag` as it was.
async fn pages_with_etag<T, P: serde::de::DeserializeOwned>(
    transport: &dyn Transport,
    first: Request,
    entries: impl Fn(P) -> Vec<T>,
) -> Result<(Vec<T>, Option<String>)> {
    let mut response = transport.send(first).await?;
    let etag = response
        .next_page()
        .is_none()
        .then(|| response.etag().map(str::to_owned))
        .flatten();
    let mut all = entries(response.json()?);
    for _ in 1..MAX_PAGES {
        let Some(next) = response.next_page() else { break };
        response = transport.send(Request::get(next)).await?;
        all.extend(entries(response.json()?));
    }
    Ok((all, etag))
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
        auto_merge_allowed: settings.allow_auto_merge,
    }
}

/// Each reviewer's latest review, then who is still asked (users, then teams of `owner` as
/// `@team`). With `me`, the user's are marked: their reviews, a request to them, a request to a
/// team they may be in that they did not review for yet. A review given on an earlier head
/// commit, or asked again since, is out of date.
fn reviews_of(pull: &api::Pull, reviews: Vec<api::Review>, me: Option<&Me>, owner: &str) -> Vec<Review> {
    let is_me = |login: &str| me.is_some_and(|me| me.is(login));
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
            mine: is_me(&user.login),
            outdated: review.commit_id.is_some_and(|commit| commit != pull.head.sha),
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
    for user in &pull.requested_reviewers {
        ask(&mut latest, &index, user.login.clone(), is_me(&user.login));
    }
    // Reviewed already, on the head and standing (not asked again, dismissed or pushed past): the
    // user did their part for any team of theirs. On their own change, a team of theirs is not
    // asking them.
    let reviewed = latest.iter().any(|review| {
        review.mine && !review.outdated && !matches!(review.state, ReviewState::Requested | ReviewState::Dismissed)
    });
    let author = pull.user.as_ref().is_some_and(|user| is_me(&user.login));
    for team in &pull.requested_teams {
        let mine = !reviewed && !author && me.is_some_and(|me| me.may_be_in(owner, &team.slug));
        ask(&mut latest, &index, format!("@{}", team.slug), mine);
    }
    latest
}

/// `reviewer` is asked: the request replaces their earlier review, which it makes out of date.
fn ask(latest: &mut Vec<Review>, index: &HashMap<String, usize>, reviewer: String, mine: bool) {
    let review = Review {
        outdated: index.contains_key(&reviewer),
        reviewer,
        state: ReviewState::Requested,
        body: None,
        at: None,
        mine,
    };
    match index.get(&review.reviewer) {
        Some(&at) => latest[at] = review,
        None => latest.push(review),
    }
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
        steps: Vec::new(),
    }
}

/// The running Actions jobs among `checks` of `repository` read again, each conditionally on
/// its `ETag` in `cached` (`<job> <etag>` lines): where each stands and its steps; the other
/// checks as they were. All unchanged (304s, which cost no quota) is [`Fetched::Unchanged`].
pub(crate) async fn live_checks(
    transport: &dyn Transport,
    repository: &str,
    checks: &[Check],
    cached: Option<&Validator>,
) -> Result<Fetched<Vec<Check>>> {
    let etags: HashMap<&str, &str> = cached.map_or_else(HashMap::new, |cached| {
        cached.0.lines().filter_map(|line| line.split_once(' ')).collect()
    });
    let running: Vec<(usize, &str)> = checks
        .iter()
        .enumerate()
        .filter(|(_, check)| check.status != CheckStatus::Completed)
        .filter_map(|(at, check)| check.job_id.as_deref().map(|job| (at, job)))
        .filter(|(_, job)| !job.is_empty() && job.chars().all(|c| c.is_ascii_digit()))
        .collect();
    let answers = futures::future::try_join_all(running.iter().map(|(_, job)| {
        let request = Request::get(format!("/repos/{repository}/actions/jobs/{job}"))
            .etag(etags.get(job).map(|etag| (*etag).to_owned()));
        transport.send(request)
    }))
    .await?;
    let mut checks = checks.to_vec();
    let mut validator = Vec::new();
    let mut changed = false;
    for ((at, job), response) in running.into_iter().zip(answers) {
        let etag = response
            .etag()
            .map(str::to_owned)
            .or_else(|| etags.get(job).map(|etag| (*etag).to_owned()));
        if let Some(etag) = etag {
            validator.push(format!("{job} {etag}"));
        }
        if response.not_modified() {
            continue;
        }
        let read: api::Job = response.json()?;
        let check = &mut checks[at];
        check.status = check_status(&read.status);
        check.conclusion = read.conclusion.as_deref().map(conclusion_of);
        check.started_at = read
            .started_at
            .as_deref()
            .and_then(Timestamp::parse)
            .or(check.started_at);
        check.completed_at = read.completed_at.as_deref().and_then(Timestamp::parse);
        check.steps = read
            .steps
            .into_iter()
            .map(|step| CheckStep {
                name: step.name,
                status: check_status(&step.status),
                conclusion: step.conclusion.as_deref().map(conclusion_of),
            })
            .collect();
        changed = true;
    }
    if !changed {
        return Ok(Fetched::Unchanged);
    }
    Ok(Fetched::Fresh {
        value: checks,
        validator: (!validator.is_empty()).then(|| Validator(validator.join("\n"))),
    })
}

/// A check run's or a job's status.
fn check_status(status: &str) -> CheckStatus {
    match status {
        "completed" => CheckStatus::Completed,
        "in_progress" => CheckStatus::InProgress,
        _ => CheckStatus::Queued,
    }
}

/// A check run's or a job's conclusion.
fn conclusion_of(conclusion: &str) -> CheckConclusion {
    match conclusion {
        "success" => CheckConclusion::Success,
        "skipped" => CheckConclusion::Skipped,
        "cancelled" => CheckConclusion::Cancelled,
        "neutral" => CheckConclusion::Neutral,
        "timed_out" => CheckConclusion::TimedOut,
        _ => CheckConclusion::Failure,
    }
}

fn check(run: api::CheckRun) -> Check {
    let status = check_status(&run.status);
    let conclusion = run.conclusion.as_deref().map(conclusion_of);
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
        steps: Vec::new(),
    }
}
