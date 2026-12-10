//! The pictures kept on disk, against a fake connection and recorded answers: no network.

use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use gargouille_llm::Connect;
use gargouille_model::Timestamp;
use gargouille_source::http::{Authorization, Method, Response, Transport};
use gargouille_source::replay::{Replay, ok, status};
use gargouille_source::{Account, Connector, FeedConfig, FeedState, Poll, PollReport, Result as SourceResult};

use super::Avatars;

/// A PNG's first bytes: enough for a picture to be taken for one.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n-a-picture";

fn png(tag: &str, etag: Option<&str>) -> Response {
    let mut body = PNG.to_vec();
    body.extend_from_slice(tag.as_bytes());
    Response {
        status: 200,
        headers: etag
            .map(|etag| ("etag".to_owned(), etag.to_owned()))
            .into_iter()
            .collect(),
        body,
    }
}

/// A connection on `git.example.com`, reading its own host's pictures through `read` (its
/// token's transport).
struct Forge {
    read: Arc<Replay>,
}

impl Connector for Forge {
    fn account(&self) -> BoxFuture<'_, SourceResult<Account>> {
        Box::pin(async { Err(gargouille_source::Error::Unsupported) })
    }

    fn poll<'a>(
        &'a self,
        _feed: &'a FeedConfig,
        _state: &'a FeedState,
        _report: &'a dyn PollReport,
    ) -> BoxFuture<'a, SourceResult<Poll>> {
        Box::pin(async { Err(gargouille_source::Error::Unsupported) })
    }

    fn picture<'a>(&'a self, url: &'a str, etag: Option<&'a str>) -> Option<BoxFuture<'a, SourceResult<Response>>> {
        gargouille_source::http::picture(self.read.as_ref(), "git.example.com", url, etag)
    }
}

/// Reaches any other host through `replay`, keeping what each transport was made for: the
/// origin, and whether it was given credentials.
#[derive(Default)]
struct Anywhere {
    replay: Arc<Replay>,
    made: Mutex<Vec<(String, bool)>>,
}

struct Shared(Arc<Replay>);

impl Transport for Shared {
    fn send(&self, request: gargouille_source::http::Request) -> BoxFuture<'_, SourceResult<Response>> {
        self.0.send(request)
    }
}

impl Connect for Anywhere {
    fn connect(&self, url: &str, authorization: Option<Authorization>) -> SourceResult<Box<dyn Transport>> {
        self.made
            .lock()
            .unwrap()
            .push((url.to_owned(), authorization.is_some()));
        Ok(Box::new(Shared(Arc::clone(&self.replay))))
    }
}

struct Fixture {
    dir: std::path::PathBuf,
    forge: Forge,
    anywhere: Arc<Anywhere>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("gargouille-avatars-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self {
            dir,
            forge: Forge {
                read: Arc::new(Replay::default()),
            },
            anywhere: Arc::new(Anywhere::default()),
        }
    }

    fn avatars(&self, max_bytes: u64) -> Avatars {
        Avatars::new(self.dir.clone(), Arc::clone(&self.anywhere) as Arc<dyn Connect>).max_bytes(max_bytes)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const ON_HOST: &str = "https://git.example.com/uploads/user/avatar/2/avatar.png";
const ELSEWHERE: &str = "https://secure.gravatar.com/avatar/0c0ffee?s=80";

fn at(hours: i64) -> Timestamp {
    Timestamp(1_800_000_000_000 + hours * 3_600_000)
}

#[tokio::test]
async fn a_picture_is_read_once_and_kept_as_a_local_file() {
    let fixture = Fixture::new("once");
    fixture
        .forge
        .read
        .on(Method::Get, "/uploads/user/avatar/2/avatar.png", png("a", None));
    let avatars = fixture.avatars(super::MAX_BYTES);

    assert!(
        avatars.cached_at(&[ON_HOST.to_owned()], at(0)).await.is_empty(),
        "nothing yet"
    );
    assert!(avatars.fetch_at(&fixture.forge, vec![ON_HOST.to_owned()], at(0)).await);
    let kept = avatars.cached_at(&[ON_HOST.to_owned()], at(0)).await;
    let path = kept.get(ON_HOST).expect("kept");
    assert!(path.is_absolute() && path.starts_with(&fixture.dir));
    assert!(std::fs::read(path).unwrap().starts_with(PNG));

    // Asked again (an item opened again): not read again while fresh, nor by another start.
    assert!(!avatars.fetch_at(&fixture.forge, vec![ON_HOST.to_owned()], at(1)).await);
    let reopened = fixture.avatars(super::MAX_BYTES);
    assert!(!reopened.fetch_at(&fixture.forge, vec![ON_HOST.to_owned()], at(2)).await);
    assert_eq!(
        reopened.cached_at(&[ON_HOST.to_owned()], at(2)).await.get(ON_HOST),
        Some(path)
    );
    assert_eq!(fixture.forge.read.sent().len(), 1, "read once");
}

#[tokio::test]
async fn the_token_goes_only_to_the_connections_own_host() {
    let fixture = Fixture::new("token");
    fixture
        .forge
        .read
        .on(Method::Get, "/uploads/user/avatar/2/avatar.png", png("a", None));
    fixture
        .anywhere
        .replay
        .on(Method::Get, "/avatar/0c0ffee?s=80", png("b", None));
    let avatars = fixture.avatars(super::MAX_BYTES);

    assert!(
        avatars
            .fetch_at(&fixture.forge, vec![ON_HOST.to_owned(), ELSEWHERE.to_owned()], at(0))
            .await
    );

    assert_eq!(
        fixture.forge.read.sent().len(),
        1,
        "its own host: with the connection's token"
    );
    assert_eq!(fixture.anywhere.replay.sent().len(), 1);
    assert_eq!(
        *fixture.anywhere.made.lock().unwrap(),
        [("https://secure.gravatar.com".to_owned(), false)],
        "another host: without any credentials"
    );
    assert_eq!(
        avatars
            .cached_at(&[ON_HOST.to_owned(), ELSEWHERE.to_owned()], at(0))
            .await
            .len(),
        2
    );
}

#[tokio::test]
async fn what_is_no_picture_or_not_https_is_left_to_the_initials() {
    let fixture = Fixture::new("refused");
    fixture.anywhere.replay.on(
        Method::Get,
        "/avatar/0c0ffee?s=80",
        ok("<html>not a picture</html>", &[]),
    );
    let avatars = fixture.avatars(super::MAX_BYTES);
    let plain = "http://git.example.com/u.png".to_owned();

    assert!(
        !avatars
            .fetch_at(&fixture.forge, vec![ELSEWHERE.to_owned(), plain.clone()], at(0))
            .await
    );

    assert!(
        avatars
            .cached_at(&[ELSEWHERE.to_owned(), plain], at(0))
            .await
            .is_empty()
    );
    // A failure is not asked again at once.
    assert!(
        !avatars
            .fetch_at(&fixture.forge, vec![ELSEWHERE.to_owned()], at(0))
            .await
    );
    assert_eq!(fixture.anywhere.replay.sent().len(), 1);
}

#[tokio::test]
async fn a_stale_picture_is_asked_again_with_its_etag() {
    let fixture = Fixture::new("stale");
    let path = "/uploads/user/avatar/2/avatar.png";
    fixture.forge.read.on(Method::Get, path, png("a", Some("\"v1\"")));
    fixture.forge.read.on(Method::Get, path, status(304));
    fixture.forge.read.on(Method::Get, path, png("new", Some("\"v2\"")));
    let avatars = fixture.avatars(super::MAX_BYTES);

    assert!(avatars.fetch_at(&fixture.forge, vec![ON_HOST.to_owned()], at(0)).await);
    assert!(
        !avatars.fetch_at(&fixture.forge, vec![ON_HOST.to_owned()], at(25)).await,
        "unchanged"
    );
    assert!(
        !avatars.fetch_at(&fixture.forge, vec![ON_HOST.to_owned()], at(26)).await,
        "fresh again"
    );
    assert!(
        avatars.fetch_at(&fixture.forge, vec![ON_HOST.to_owned()], at(50)).await,
        "a new picture"
    );

    let sent: Vec<_> = fixture
        .forge
        .read
        .sent()
        .into_iter()
        .map(|request| request.etag)
        .collect();
    assert_eq!(sent, [None, Some("\"v1\"".to_owned()), Some("\"v1\"".to_owned())]);
    let kept = avatars.cached_at(&[ON_HOST.to_owned()], at(50)).await;
    assert!(std::fs::read(&kept[ON_HOST]).unwrap().ends_with(b"new"));
}

#[tokio::test]
async fn the_least_recently_shown_pictures_go_past_the_size_bound() {
    let fixture = Fixture::new("evict");
    let urls: Vec<String> = (1..=3).map(|n| format!("https://git.example.com/u/{n}.png")).collect();
    for n in 1..=3 {
        fixture
            .forge
            .read
            .on(Method::Get, &format!("/u/{n}.png"), png(&"x".repeat(100), None));
    }
    let size = u64::try_from(PNG.len() + 100).unwrap();
    // Room for two.
    let avatars = fixture.avatars(2 * size);

    assert!(avatars.fetch_at(&fixture.forge, urls[..2].to_vec(), at(0)).await);
    // The first is shown again: the second is now the least recently shown.
    assert_eq!(avatars.cached_at(&urls[..1], at(1)).await.len(), 1);
    let second = avatars.cached_at(&urls[1..2], at(0)).await[&urls[1]].clone();
    assert_eq!(avatars.cached_at(&urls[..1], at(2)).await.len(), 1);
    assert!(avatars.fetch_at(&fixture.forge, urls[2..].to_vec(), at(3)).await);

    let kept = avatars.cached_at(&urls, at(3)).await;
    assert!(kept.contains_key(&urls[0]) && kept.contains_key(&urls[2]));
    assert!(!kept.contains_key(&urls[1]), "evicted");
    assert!(!second.exists(), "its file removed");
}
