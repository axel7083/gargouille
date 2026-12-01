//! The GitHub source against recorded responses: no network.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use futures::future::BoxFuture;
use gargouille_model::{
    Action, CheckStatus, ItemKey, ItemState, MergeMethod, MergeStatus, Reason, ReviewState, Section,
};
use gargouille_source::http::{Method, Request, Response, Transport, check};
use gargouille_source::{
    Auth, ConnectionConfig, Connector as _, Error, FeedConfig, FeedState, Fetched, Secrets, SourceKind as _, TokenUse,
};

use crate::{GitHub, GitHubConnector, api_base};

/// Answers each request with the next response queued for its method and path, and keeps the
/// requests.
#[derive(Default)]
struct Replay {
    routes: Mutex<HashMap<(Method, String), VecDeque<Response>>>,
    sent: Mutex<Vec<Request>>,
}

impl Replay {
    fn on(&self, method: Method, path: &str, response: Response) -> &Self {
        self.routes
            .lock()
            .unwrap()
            .entry((method, path.to_owned()))
            .or_default()
            .push_back(response);
        self
    }

    fn sent(&self) -> Vec<Request> {
        self.sent.lock().unwrap().clone()
    }
}

impl Transport for Replay {
    fn send(&self, request: Request) -> BoxFuture<'_, gargouille_source::Result<Response>> {
        let path = request.path.trim_start_matches("https://api.github.com").to_owned();
        let response = self
            .routes
            .lock()
            .unwrap()
            .get_mut(&(request.method, path.clone()))
            .and_then(VecDeque::pop_front)
            .unwrap_or_else(|| panic!("no recorded response for {:?} {path}", request.method));
        self.sent.lock().unwrap().push(request);
        Box::pin(async move { check(response) })
    }
}

fn ok(body: &str, headers: &[(&str, &str)]) -> Response {
    Response {
        status: 200,
        headers: headers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect(),
        body: body.as_bytes().to_vec(),
    }
}

fn status(status: u16) -> Response {
    Response {
        status,
        ..Response::default()
    }
}

macro_rules! fixture {
    ($name:literal) => {
        include_str!(concat!("../tests/fixtures/", $name))
    };
}

const NEXT: &str = r#"<https://api.github.com/notifications?page=2>; rel="next""#;
const QUOTA: [(&str, &str); 3] = [
    ("x-ratelimit-remaining", "4000"),
    ("x-ratelimit-limit", "5000"),
    ("x-ratelimit-reset", "1800000000"),
];

/// Two pages of notifications, and the subjects behind them.
fn first_round(read: &Replay) {
    read.on(
        Method::Get,
        "/notifications",
        ok(
            fixture!("notifications-1.json"),
            &[
                ("etag", "\"e1\""),
                ("x-poll-interval", "60"),
                ("link", NEXT),
                QUOTA[0],
                QUOTA[1],
                QUOTA[2],
            ],
        ),
    )
    .on(
        Method::Get,
        "/notifications?page=2",
        ok(fixture!("notifications-2.json"), &[]),
    )
    .on(
        Method::Get,
        "/repos/acme/widget/pulls/12",
        ok(fixture!("pull-12.json"), &[]),
    )
    .on(
        Method::Get,
        "/repos/acme/widget/issues/7",
        ok(fixture!("issue-7.json"), &[]),
    )
    .on(Method::Get, "/repos/acme/widget/issues/3", status(404));
}

fn connector() -> (GitHubConnector, Arc<Replay>, Arc<Replay>) {
    let (read, write) = (Arc::new(Replay::default()), Arc::new(Replay::default()));
    let connector = GitHubConnector::new(
        "github",
        "github.com",
        Arc::clone(&read) as Arc<dyn Transport>,
        Arc::clone(&write) as Arc<dyn Transport>,
    );
    (connector, read, write)
}

fn feed() -> FeedConfig {
    serde_json::from_value(serde_json::json!({"id": "inbox", "connection": "github", "kind": "notifications"})).unwrap()
}

fn pull(number: u64) -> ItemKey {
    ItemKey::change("github", "github.com", "acme/widget", number)
}

#[test]
fn a_first_poll_reads_every_page_and_each_subject() {
    let (connector, read, _) = connector();
    first_round(&read);

    let poll = block_on(connector.poll(&feed(), &FeedState::default())).unwrap();

    assert!(poll.complete && !poll.unchanged);
    assert_eq!(poll.state.etag.as_deref(), Some("\"e1\""));
    assert_eq!(poll.next_poll_after, Some(std::time::Duration::from_secs(60)));
    assert_eq!(poll.quota.map(|quota| quota.remaining), Some(4000));
    // The release is left out until releases are items.
    let summary: Vec<_> = poll
        .entries
        .iter()
        .map(|entry| (entry.item.key.to_string(), entry.item.state, entry.reason, entry.unread))
        .collect();
    assert_eq!(
        summary,
        [
            (
                "github:github.com/acme/widget!12".to_owned(),
                ItemState::Open,
                Some(Reason::ReviewRequested),
                true
            ),
            (
                "github:github.com/acme/widget#7".to_owned(),
                ItemState::Closed,
                Some(Reason::TeamMention),
                false
            ),
            (
                "github:github.com/acme/widget#3".to_owned(),
                ItemState::Unknown,
                Some(Reason::Mention),
                true
            ),
        ]
    );
    let change = &poll.entries[0].item;
    assert_eq!(change.author.as_deref(), Some("octocat"));
    assert_eq!(change.labels[0].name, "perf");
    assert_eq!(
        change.updated_at,
        gargouille_model::Timestamp::parse("2026-11-30T11:00:00Z").unwrap()
    );
    assert!(poll.entries[1].item.author_is_bot);
    // Gone or hidden: still listed, with what the notification says.
    assert_eq!(poll.entries[2].item.url, "https://github.com/acme/widget/issues/3");

    let first = &read.sent()[0];
    assert_eq!(first.etag, None);
    let since = first.query.iter().find(|(name, _)| name == "since").unwrap();
    assert!(since.1.ends_with("T00:00:00Z"), "a stable URL all day: {}", since.1);
}

#[test]
fn an_unchanged_inbox_costs_one_conditional_request() {
    let (connector, read, _) = connector();
    read.on(Method::Get, "/notifications", status(304));
    let state = FeedState {
        etag: Some("\"e1\"".into()),
        ..FeedState::default()
    };

    let poll = block_on(connector.poll(&feed(), &state)).unwrap();

    assert!(poll.unchanged && poll.entries.is_empty());
    assert_eq!(poll.state.etag.as_deref(), Some("\"e1\""));
    assert_eq!(read.sent().len(), 1);
    assert_eq!(read.sent()[0].etag.as_deref(), Some("\"e1\""));
}

#[test]
fn an_unchanged_thread_is_not_read_again() {
    let (connector, read, _) = connector();
    first_round(&read);
    block_on(connector.poll(&feed(), &FeedState::default())).unwrap();
    let before = read.sent().len();

    // Something else changed (a new ETag), but not these threads.
    read.on(
        Method::Get,
        "/notifications",
        ok(fixture!("notifications-1.json"), &[("etag", "\"e2\"")]),
    );
    let poll = block_on(connector.poll(&feed(), &FeedState::default())).unwrap();

    assert_eq!(read.sent().len(), before + 1, "only the list");
    assert_eq!(poll.entries[0].item.state, ItemState::Open);
}

#[test]
fn a_failed_subject_read_leaves_the_poll_incomplete() {
    let (connector, read, _) = connector();
    read.on(
        Method::Get,
        "/notifications",
        ok(fixture!("notifications-1.json"), &[("etag", "\"e1\"")]),
    )
    .on(Method::Get, "/repos/acme/widget/pulls/12", status(502))
    .on(
        Method::Get,
        "/repos/acme/widget/issues/7",
        ok(fixture!("issue-7.json"), &[]),
    );

    let poll = block_on(connector.poll(&feed(), &FeedState::default())).unwrap();

    assert!(
        !poll.complete,
        "the engine keeps the old ETag and reads everything next time"
    );
    assert_eq!(poll.entries.len(), 2, "every notification is still listed");
    assert_eq!(poll.entries[0].item.state, ItemState::Unknown);
}

#[test]
fn a_spent_quota_stops_the_poll() {
    let (connector, read, _) = connector();
    read.on(
        Method::Get,
        "/notifications",
        Response {
            status: 403,
            headers: vec![
                ("x-ratelimit-remaining".into(), "0".into()),
                ("x-ratelimit-limit".into(), "5000".into()),
                ("x-ratelimit-reset".into(), "1800000000".into()),
            ],
            body: Vec::new(),
        },
    );
    let outcome = block_on(connector.poll(&feed(), &FeedState::default()));
    assert!(matches!(outcome, Err(Error::RateLimited { reset_at: Some(_) })));
}

#[test]
fn a_pull_request_has_facts_merge_box_reviews_checks_and_comments() {
    let (connector, read, _) = connector();
    let last = r#"<https://api.github.com/repositories/1/issues/12/comments?page=3>; rel="last""#;
    read.on(
        Method::Get,
        "/repos/acme/widget/pulls/12",
        ok(fixture!("pull-12.json"), &[]),
    )
    .on(
        Method::Get,
        "/repos/acme/widget/pulls/12/reviews",
        ok(fixture!("reviews-12.json"), &[]),
    )
    .on(Method::Get, "/repos/acme/widget", ok(fixture!("repo.json"), &[]))
    .on(
        Method::Get,
        "/repos/acme/widget/issues/12/comments",
        ok("[]", &[("link", last)]),
    )
    .on(
        Method::Get,
        "/repositories/1/issues/12/comments?page=3",
        ok(fixture!("comments-last.json"), &[]),
    )
    .on(
        Method::Get,
        "/repos/acme/widget/commits/abc123/check-runs",
        ok(fixture!("check-runs.json"), &[]),
    );

    let Fetched::Fresh { value: sections, .. } = block_on(connector.details(&pull(12), None)).unwrap() else {
        panic!("details are always read");
    };

    let [
        Section::Facts(facts),
        Section::Merge(merge),
        Section::Reviews(reviews),
        Section::Checks(checks),
        Section::Discussion(comments),
    ] = sections.as_slice()
    else {
        panic!("unexpected sections: {sections:#?}");
    };
    assert_eq!((facts[0].value.as_str(), facts[2].value.as_str()), ("main", "+120 −4"));
    assert!(matches!(merge.status, MergeStatus::Blocked(_)));
    assert!(!merge.can_merge);
    assert_eq!(merge.methods, [MergeMethod::Squash, MergeMethod::Rebase]);
    assert_eq!(merge.head_sha, "abc123");
    let reviews: Vec<_> = reviews
        .iter()
        .map(|review| (review.reviewer.as_str(), review.state))
        .collect();
    assert_eq!(
        reviews,
        [
            ("alice", ReviewState::Approved),
            ("bob", ReviewState::ChangesRequested),
            ("me", ReviewState::Requested),
            ("@core", ReviewState::Requested),
        ]
    );
    assert_eq!(checks[1].status, CheckStatus::InProgress);
    assert_eq!(
        (checks[1].run_id.as_deref(), checks[1].job_id.as_deref()),
        (Some("900"), Some("902"))
    );
    assert_eq!(comments.len(), 1, "the latest page");
    assert!(comments[0].author_is_bot);

    assert!(connector.live(&pull(12), &sections).is_some(), "a check is running");
}

#[test]
fn done_deletes_the_notification_thread_with_the_write_token() {
    let (connector, read, write) = connector();
    first_round(&read);
    let poll = block_on(connector.poll(&feed(), &FeedState::default())).unwrap();
    assert_eq!(connector.actions(&poll.entries[0].item, &[]), [Action::MarkDone]);
    write.on(Method::Delete, "/notifications/threads/101", status(205));

    block_on(connector.perform(&pull(12), &Action::MarkDone)).unwrap();

    assert_eq!(write.sent().len(), 1);
    assert!(matches!(
        block_on(connector.perform(&pull(99), &Action::MarkDone)),
        Err(Error::NotFound)
    ));
}

#[test]
fn the_account_reports_the_token_scopes() {
    let (connector, read, _) = connector();
    read.on(
        Method::Get,
        "/user",
        ok(
            r#"{"login": "me", "type": "User"}"#,
            &[("x-oauth-scopes", "notifications, read:org")],
        ),
    );
    let account = block_on(connector.account()).unwrap();
    assert_eq!(account.login, "me");
    assert_eq!(account.scopes, ["notifications", "read:org"]);
    assert!(!account.can_write);
}

#[test]
fn links_to_pull_requests_and_issues_parse() {
    assert_eq!(
        GitHub.parse_link("https://github.com/acme/widget/pull/12/files#diff"),
        Some(pull(12))
    );
    assert_eq!(
        GitHub.parse_link("https://ghe.acme.com/acme/widget/issues/7"),
        Some(ItemKey::issue("github", "ghe.acme.com", "acme/widget", 7))
    );
    assert_eq!(GitHub.parse_link("https://github.com/acme/widget/tree/main"), None);
}

#[test]
fn enterprise_servers_have_their_api_under_v3() {
    assert_eq!(api_base("https://github.com", "github.com"), "https://api.github.com");
    assert_eq!(
        api_base("https://ghe.acme.com/", "ghe.acme.com"),
        "https://ghe.acme.com/api/v3"
    );
}

struct NoTokens;

impl Secrets for NoTokens {
    fn token(&self, _connection: &str, _usage: TokenUse) -> Option<String> {
        None
    }
}

#[test]
fn a_token_connection_without_a_token_does_not_connect() {
    let mut connection: ConnectionConfig =
        serde_json::from_value(serde_json::json!({"id": "github", "kind": "github", "url": "https://github.com"}))
            .unwrap();
    assert!(matches!(
        GitHub.connect(&connection, &NoTokens),
        Err(Error::Unauthorized(_))
    ));
    connection.auth = Auth::None;
    assert!(GitHub.connect(&connection, &NoTokens).is_ok());
}
