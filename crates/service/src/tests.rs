//! The service through its socket, with a real engine on a fake source.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use gargouille_api::sse::Decoder;
use gargouille_api::{Event, Version};
use gargouille_engine::{Engine, EngineOptions, SourcesConfig, TokenStore};
use gargouille_model::{FeedEntry, Item, ItemKey, ItemState, ItemType, Reason, Timestamp};
use gargouille_source::{
    Account, ConnectionConfig, Connector, FeedConfig, FeedKind, FeedState, Poll, Secrets, SourceKind,
};
use http_body_util::{BodyExt as _, Full};
use hyper::body::{Bytes, Incoming};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;

use crate::{ServeError, Service, Socket};

// ----- a fake source with two items -----

struct FakeKind(Arc<Mutex<Vec<FeedEntry>>>);
struct FakeConnector(Arc<Mutex<Vec<FeedEntry>>>);

impl SourceKind for FakeKind {
    fn id(&self) -> &'static str {
        "fake"
    }

    fn feed_kinds(&self) -> &'static [FeedKind] {
        &[FeedKind {
            id: "notifications",
            label: "Notifications",
        }]
    }

    fn connect(&self, _: &ConnectionConfig, _: &dyn Secrets) -> gargouille_source::Result<Arc<dyn Connector>> {
        Ok(Arc::new(FakeConnector(Arc::clone(&self.0))))
    }
}

impl Connector for FakeConnector {
    fn account(&self) -> BoxFuture<'_, gargouille_source::Result<Account>> {
        Box::pin(async {
            Ok(Account {
                login: "me".into(),
                scopes: Vec::new(),
                can_write: true,
            })
        })
    }

    fn poll<'a>(&'a self, _: &'a FeedConfig, state: &'a FeedState) -> BoxFuture<'a, gargouille_source::Result<Poll>> {
        let entries = self.0.lock().unwrap().clone();
        let state = state.clone();
        Box::pin(async move {
            Ok(Poll {
                entries,
                unchanged: false,
                complete: true,
                state,
                next_poll_after: None,
                quota: None,
            })
        })
    }
}

struct NoTokens;

impl TokenStore for NoTokens {
    fn get<'a>(&'a self, _: &'a str) -> BoxFuture<'a, gargouille_engine::Result<Option<String>>> {
        Box::pin(async { Ok(None) })
    }
}

fn key(number: u64) -> ItemKey {
    ItemKey::change("fake", "example.com", "acme/widget", number)
}

fn entry(number: u64) -> FeedEntry {
    FeedEntry {
        item: Item {
            key: key(number),
            connection: "fake".into(),
            item_type: ItemType::PullRequest,
            title: format!("Change {number}"),
            state: ItemState::Open,
            url: format!("https://example.com/acme/widget/pull/{number}"),
            author: None,
            author_is_bot: false,
            created_at: None,
            updated_at: Timestamp(1000),
            labels: Vec::new(),
            ext: None,
        },
        thread: None,
        reason: Some(Reason::ReviewRequested),
        unread: true,
        position: None,
        board_status: None,
        board_color: None,
        keep_stored_item: false,
    }
}

const SOURCES: &str = r#"
version = 1

[[connection]]
id = "fake"
kind = "fake"
url = "https://example.com"
auth = "none"

[[feed]]
id = "inbox"
connection = "fake"
kind = "notifications"
"#;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Short: a unix socket path has a length limit.
        let path = std::env::temp_dir().join(format!(
            "gg-svc-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A running service with two items, synced; its socket's path.
async fn running(dir: &TempDir) -> (Arc<Engine>, PathBuf) {
    let engine = Arc::new(
        Engine::start(EngineOptions {
            database: dir.0.join("gargouille.db"),
            sources: SourcesConfig::parse(SOURCES).unwrap(),
            kinds: vec![Arc::new(FakeKind(Arc::new(Mutex::new(vec![entry(1), entry(2)]))))],
            tokens: Arc::new(NoTokens),
            poll_interval: Duration::from_secs(3600),
            background_sync: false,
        })
        .unwrap(),
    );
    engine.sync_once().await.unwrap();
    let path = dir.0.join("run").join("service.sock");
    let socket = Socket::bind(&path).unwrap();
    let service = Service::new(Arc::clone(&engine), "0.2.0");
    tokio::spawn(service.run(socket, std::future::pending()));
    (engine, path)
}

// ----- a client -----

async fn send(path: &Path, request: Request<Full<Bytes>>) -> Response<Incoming> {
    let stream = tokio::net::UnixStream::connect(path).await.unwrap();
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
        .await
        .unwrap();
    tokio::spawn(connection);
    sender.send_request(request).await.unwrap()
}

async fn call(path: &Path, method: &str, uri: &str, body: &str) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "gargouille")
        .body(Full::new(Bytes::from(body.to_owned())))
        .unwrap();
    let response = send(path, request).await;
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

/// Opens `GET /events` (resuming from `last`) and returns a reader of its events.
async fn events(path: &Path, last: Option<i64>) -> (Incoming, Decoder) {
    let mut request = Request::builder().uri("/events").header("host", "gargouille");
    if let Some(last) = last {
        request = request.header("last-event-id", last.to_string());
    }
    let response = send(path, request.body(Full::new(Bytes::new())).unwrap()).await;
    assert_eq!(response.status(), StatusCode::OK);
    (response.into_body(), Decoder::default())
}

/// The next event of the stream, within five seconds.
async fn next(body: &mut Incoming, decoder: &mut Decoder, pending: &mut Vec<Event>) -> Event {
    loop {
        if !pending.is_empty() {
            return pending.remove(0);
        }
        let frame = tokio::time::timeout(Duration::from_secs(5), body.frame())
            .await
            .expect("an event within five seconds")
            .unwrap()
            .unwrap();
        if let Ok(data) = frame.into_data() {
            pending.extend(
                decoder
                    .feed(std::str::from_utf8(&data).unwrap())
                    .into_iter()
                    .map(Result::unwrap),
            );
        }
    }
}

const KEY_1: &str = "fake%3Aexample.com%2Facme%2Fwidget%211";

// ----- tests -----

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn requests_are_answered_with_the_contract() {
    let dir = TempDir::new();
    let (_engine, path) = running(&dir).await;

    let (status, version) = call(&path, "GET", "/version", "").await;
    assert_eq!(status, StatusCode::OK);
    let version: Version = serde_json::from_value(version).unwrap();
    assert_eq!(version, Version::current("0.2.0"));

    let (_, inbox) = call(&path, "GET", "/inbox?care=needs_me", "").await;
    assert_eq!(inbox.as_array().unwrap().len(), 2);
    let (_, item) = call(&path, "GET", &format!("/items/{KEY_1}"), "").await;
    assert_eq!(item["row"]["item"]["title"], "Change 1");

    let (status, _) = call(&path, "POST", &format!("/items/{KEY_1}/done"), r#"{"origin": "cli"}"#).await;
    assert_eq!(status, StatusCode::OK);
    let (_, inbox) = call(&path, "GET", "/inbox", "").await;
    assert_eq!(inbox.as_array().unwrap().len(), 1, "done leaves the inbox");

    let (_, account) = call(&path, "GET", "/connections/fake/account", "").await;
    assert_eq!(account["login"], "me");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mistakes_are_answered_with_a_status_and_a_message() {
    let dir = TempDir::new();
    let (_engine, path) = running(&dir).await;

    let (status, problem) = call(&path, "GET", "/nowhere", "").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(problem["message"], "no GET /nowhere");
    let (status, _) = call(&path, "GET", "/items/not-a-key", "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _) = call(&path, "POST", &format!("/items/{KEY_1}/done"), "{").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let unknown = "fake%3Aexample.com%2Facme%2Fwidget%219";
    let (status, _) = call(&path, "POST", &format!("/items/{unknown}/done"), r#"{"origin": "cli"}"#).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&path, "GET", "/inbox?care=urgent", "").await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_reaches_the_event_stream_with_its_rows() {
    let dir = TempDir::new();
    let (_engine, path) = running(&dir).await;
    let (mut body, mut decoder) = events(&path, None).await;
    let mut pending = Vec::new();
    assert!(
        matches!(next(&mut body, &mut decoder, &mut pending).await, Event::Status(_)),
        "the status first"
    );

    call(&path, "POST", &format!("/items/{KEY_1}/care"), r#"{"care": "later"}"#).await;

    let Event::Changes { rows, changes, .. } = next(&mut body, &mut decoder, &mut pending).await else {
        panic!("a commit");
    };
    assert_eq!(changes[0].key, key(1).to_string());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].care, gargouille_model::Care::Later);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_client_that_reconnects_gets_what_it_missed_or_a_reset() {
    let dir = TempDir::new();
    let (engine, path) = running(&dir).await;
    let before = engine.revision().await.unwrap();
    // Missed while disconnected.
    call(&path, "POST", &format!("/items/{KEY_1}/care"), r#"{"care": "later"}"#).await;
    call(
        &path,
        "POST",
        &format!("/items/{KEY_1}/care"),
        r#"{"care": "dismissed"}"#,
    )
    .await;

    let (mut body, mut decoder) = events(&path, Some(before.0)).await;
    let mut pending = Vec::new();
    next(&mut body, &mut decoder, &mut pending).await;
    for expected in [before.0 + 1, before.0 + 2] {
        let Event::Changes { revision, .. } = next(&mut body, &mut decoder, &mut pending).await else {
            panic!("a replayed commit");
        };
        assert_eq!(revision.0, expected);
    }
    assert_eq!(decoder.last_id(), Some((before.0 + 2).to_string().as_str()));

    engine.prune_history(0).await.unwrap();
    let (mut body, mut decoder) = events(&path, Some(before.0)).await;
    let mut pending = Vec::new();
    next(&mut body, &mut decoder, &mut pending).await;
    assert!(
        matches!(next(&mut body, &mut decoder, &mut pending).await, Event::Reset { revision } if revision.0 == before.0 + 2),
        "pruned: read everything again"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn one_service_per_user_on_a_socket_only_they_can_reach() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = TempDir::new();
    let (_engine, path) = running(&dir).await;
    assert!(matches!(Socket::bind(&path), Err(ServeError::AlreadyRunning(_))));
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(
        std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777,
        0o700
    );

    // A socket left by a crash, which nobody answers on, is replaced.
    let stale = dir.0.join("stale").join("service.sock");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    drop(std::os::unix::net::UnixListener::bind(&stale).unwrap());
    assert!(stale.exists());
    let socket = Socket::bind(&stale).unwrap();
    drop(socket);
    assert!(!stale.exists(), "removed when the service stops");
}
