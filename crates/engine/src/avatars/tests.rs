//! The pictures kept on disk, against a fake connection and recorded answers: no network.

use std::sync::Arc;

use futures::future::BoxFuture;
use gargouille_model::{ItemKey, Timestamp};
use gargouille_source::http::{Fetch, MAX_PICTURE, Method, Request, Response, Transport};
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

/// Reaches any other host through `replay`; with `gate`, each read waits for it to open (and
/// says it was asked first).
#[derive(Default)]
struct Anywhere {
    replay: Arc<Replay>,
    gate: Option<Gate>,
}

#[derive(Default)]
struct Gate {
    asked: tokio::sync::Notify,
    open: tokio::sync::Notify,
}

impl Fetch for Anywhere {
    fn fetch(&self, request: Request) -> BoxFuture<'_, SourceResult<Response>> {
        Box::pin(async move {
            if let Some(gate) = &self.gate {
                gate.asked.notify_one();
                gate.open.notified().await;
            }
            self.replay.send(request).await
        })
    }
}

struct Fixture {
    dir: std::path::PathBuf,
    forge: Forge,
    anywhere: Arc<Anywhere>,
}

impl Fixture {
    fn new(name: &str) -> Self {
        Self::reaching(name, Anywhere::default())
    }

    fn reaching(name: &str, anywhere: Anywhere) -> Self {
        let dir = std::env::temp_dir().join(format!("gargouille-avatars-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self {
            dir,
            forge: Forge {
                read: Arc::new(Replay::default()),
            },
            anywhere: Arc::new(anywhere),
        }
    }

    /// Reads `urls` for item 1 at `now`: whether any is new or changed.
    async fn fetch(&self, avatars: &Avatars, urls: &[&str], now: Timestamp) -> bool {
        let urls = urls.iter().map(|url| (*url).to_owned()).collect();
        told(&avatars.fetch_at(&self.forge, &key(1), urls, now).await)
    }

    fn avatars(&self, max_bytes: u64) -> Avatars {
        Avatars::new(self.dir.clone(), Arc::clone(&self.anywhere) as Arc<dyn Fetch>).max_bytes(max_bytes)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

const ON_HOST: &str = "https://git.example.com/uploads/user/avatar/2/avatar.png";
const ELSEWHERE: &str = "https://avatars.example.net/avatar/0c0ffee?s=80";

fn at(hours: i64) -> Timestamp {
    Timestamp(1_800_000_000_000 + hours * 3_600_000)
}

fn key(number: u64) -> ItemKey {
    ItemKey::change("fake", "git.example.com", "acme/widget", number)
}

/// Whether item 1's pictures are new or changed: the items told, none or item 1.
fn told(items: &[ItemKey]) -> bool {
    match items {
        [] => false,
        [one] if *one == key(1) => true,
        other => panic!("only item 1 asked: {} told", other.len()),
    }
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
    assert!(fixture.fetch(&avatars, &[ON_HOST], at(0)).await);
    let kept = avatars.cached_at(&[ON_HOST.to_owned()], at(0)).await;
    let path = kept.get(ON_HOST).expect("kept");
    assert!(path.is_absolute() && path.starts_with(&fixture.dir));
    assert!(std::fs::read(path).unwrap().starts_with(PNG));

    // Asked again (an item opened again): not read again while fresh, nor by another start.
    assert!(!fixture.fetch(&avatars, &[ON_HOST], at(1)).await);
    let reopened = fixture.avatars(super::MAX_BYTES);
    assert!(!fixture.fetch(&reopened, &[ON_HOST], at(2)).await);
    assert_eq!(
        reopened.cached_at(&[ON_HOST.to_owned()], at(2)).await.get(ON_HOST),
        Some(path)
    );
    assert_eq!(fixture.forge.read.sent().len(), 1, "read once");
    assert_eq!(fixture.forge.read.sent()[0].max_body, Some(MAX_PICTURE), "bounded");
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

    assert!(fixture.fetch(&avatars, &[ON_HOST, ELSEWHERE], at(0)).await);

    assert_eq!(
        fixture.forge.read.sent().len(),
        1,
        "its own host: with the connection's token"
    );
    let elsewhere = fixture.anywhere.replay.sent();
    assert_eq!(elsewhere.len(), 1, "another host: without any credentials");
    assert_eq!(elsewhere[0].path, ELSEWHERE);
    assert_eq!(elsewhere[0].max_body, Some(MAX_PICTURE), "bounded");
    assert_eq!(
        avatars
            .cached_at(&[ON_HOST.to_owned(), ELSEWHERE.to_owned()], at(0))
            .await
            .len(),
        2
    );
}

#[tokio::test]
async fn what_is_no_picture_too_large_or_not_https_is_left_to_the_initials() {
    let fixture = Fixture::new("refused");
    fixture.anywhere.replay.on(
        Method::Get,
        "/avatar/0c0ffee?s=80",
        ok("<html>not a picture</html>", &[]),
    );
    let mut large = png("", None);
    large.body.resize(MAX_PICTURE + 1, 0);
    fixture.anywhere.replay.on(Method::Get, "/large.png", large);
    let avatars = fixture.avatars(super::MAX_BYTES);
    let plain = "http://git.example.com/u.png";
    let too_large = "https://avatars.example.net/large.png";

    assert!(!fixture.fetch(&avatars, &[ELSEWHERE, plain, too_large], at(0)).await);

    assert!(
        avatars
            .cached_at(&[ELSEWHERE.to_owned(), plain.to_owned(), too_large.to_owned()], at(0))
            .await
            .is_empty()
    );
    // A failure is not asked again at once.
    assert!(!fixture.fetch(&avatars, &[ELSEWHERE, too_large], at(0)).await);
    assert_eq!(fixture.anywhere.replay.sent().len(), 2);
}

#[tokio::test]
async fn a_stale_picture_is_asked_again_with_its_etag() {
    let fixture = Fixture::new("stale");
    let path = "/uploads/user/avatar/2/avatar.png";
    fixture.forge.read.on(Method::Get, path, png("a", Some("\"v1\"")));
    fixture.forge.read.on(Method::Get, path, status(304));
    fixture.forge.read.on(Method::Get, path, png("new", Some("\"v2\"")));
    let avatars = fixture.avatars(super::MAX_BYTES);

    assert!(fixture.fetch(&avatars, &[ON_HOST], at(0)).await);
    assert!(!fixture.fetch(&avatars, &[ON_HOST], at(25)).await, "unchanged");
    assert!(!fixture.fetch(&avatars, &[ON_HOST], at(26)).await, "fresh again");
    assert!(fixture.fetch(&avatars, &[ON_HOST], at(50)).await, "a new picture");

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

/// The app draws a file once per session, by its path: a changed picture is given under a new
/// path, and the old file goes (#529).
#[tokio::test]
async fn a_changed_picture_is_given_under_a_new_path() {
    let fixture = Fixture::new("changed");
    let path = "/uploads/user/avatar/2/avatar.png";
    fixture.forge.read.on(Method::Get, path, png("a", Some("\"v1\"")));
    fixture.forge.read.on(Method::Get, path, png("new", Some("\"v2\"")));
    let avatars = fixture.avatars(super::MAX_BYTES);
    assert!(fixture.fetch(&avatars, &[ON_HOST], at(0)).await);
    let before = avatars.cached_at(&[ON_HOST.to_owned()], at(0)).await[ON_HOST].clone();

    assert!(fixture.fetch(&avatars, &[ON_HOST], at(25)).await, "changed");

    let after = avatars.cached_at(&[ON_HOST.to_owned()], at(25)).await[ON_HOST].clone();
    assert_ne!(after, before, "a new path");
    assert!(std::fs::read(&after).unwrap().ends_with(b"new"));
    assert!(!before.exists(), "the old file removed");
    let reopened = fixture.avatars(super::MAX_BYTES);
    assert_eq!(
        reopened.cached_at(&[ON_HOST.to_owned()], at(26)).await.get(ON_HOST),
        Some(&after),
        "and by another start"
    );
}

/// Two URLs naming the same picture share its file: it stays while either is kept.
#[tokio::test]
async fn a_picture_named_by_two_urls_is_one_file_kept_while_either_needs_it() {
    let fixture = Fixture::new("shared");
    let path = "/uploads/user/avatar/2/avatar.png";
    fixture.forge.read.on(Method::Get, path, png("same", None));
    fixture.forge.read.on(Method::Get, path, png("new", None));
    fixture
        .anywhere
        .replay
        .on(Method::Get, "/avatar/0c0ffee?s=80", png("same", None));
    let avatars = fixture.avatars(super::MAX_BYTES);
    assert!(fixture.fetch(&avatars, &[ON_HOST, ELSEWHERE], at(0)).await);
    let kept = avatars
        .cached_at(&[ON_HOST.to_owned(), ELSEWHERE.to_owned()], at(0))
        .await;
    assert_eq!(kept[ON_HOST], kept[ELSEWHERE], "one file");

    // One URL's picture changes: the other's file stays.
    assert!(fixture.fetch(&avatars, &[ON_HOST], at(25)).await);
    assert!(kept[ELSEWHERE].exists());
    assert_eq!(
        avatars.cached_at(&[ELSEWHERE.to_owned()], at(25)).await[ELSEWHERE],
        kept[ELSEWHERE]
    );
}

#[tokio::test]
async fn the_least_recently_shown_pictures_go_past_the_size_bound() {
    let fixture = Fixture::new("evict");
    let urls: Vec<String> = (1..=3).map(|n| format!("https://git.example.com/u/{n}.png")).collect();
    for n in 1..=3 {
        fixture.forge.read.on(
            Method::Get,
            &format!("/u/{n}.png"),
            png(&n.to_string().repeat(100), None),
        );
    }
    let size = u64::try_from(PNG.len() + 100).unwrap();
    // Room for two.
    let avatars = fixture.avatars(2 * size);
    let url = |n: usize| urls[n].as_str();

    assert!(fixture.fetch(&avatars, &[url(0), url(1)], at(0)).await);
    // The first is shown again: the second is now the least recently shown.
    assert_eq!(avatars.cached_at(&urls[..1], at(1)).await.len(), 1);
    let second = avatars.cached_at(&urls[1..2], at(0)).await[&urls[1]].clone();
    assert_eq!(avatars.cached_at(&urls[..1], at(2)).await.len(), 1);
    assert!(fixture.fetch(&avatars, &[url(2)], at(3)).await);

    let kept = avatars.cached_at(&urls, at(3)).await;
    assert!(kept.contains_key(&urls[0]) && kept.contains_key(&urls[2]));
    assert!(!kept.contains_key(&urls[1]), "evicted");
    assert!(!second.exists(), "its file removed");
}

/// When each picture was last shown is written down, a while after (once for many): the order
/// of eviction holds across a restart even when nothing is read in between.
#[tokio::test(start_paused = true)]
async fn when_pictures_were_last_shown_is_kept_across_a_restart() {
    let fixture = Fixture::new("shown");
    let urls: Vec<String> = (1..=3).map(|n| format!("https://git.example.com/u/{n}.png")).collect();
    for n in 1..=3 {
        fixture.forge.read.on(
            Method::Get,
            &format!("/u/{n}.png"),
            png(&n.to_string().repeat(100), None),
        );
    }
    let size = u64::try_from(PNG.len() + 100).unwrap();
    let avatars = fixture.avatars(2 * size);
    assert!(fixture.fetch(&avatars, &[&urls[0], &urls[1]], at(0)).await);

    // The first is shown later than the second; nothing is read after.
    assert_eq!(avatars.cached_at(&urls[..1], at(1)).await.len(), 1);
    tokio::time::sleep(super::SHOWN_SAVED_AFTER * 2).await;
    // The write, woken first, holds the index until it is done.
    let _ = avatars.cached_at(&[], at(1)).await;
    drop(avatars);

    let reopened = fixture.avatars(2 * size);
    assert!(fixture.fetch(&reopened, &[&urls[2]], at(2)).await);
    let kept = reopened.cached_at(&urls, at(2)).await;
    assert!(kept.contains_key(&urls[0]), "shown last: kept");
    assert!(!kept.contains_key(&urls[1]), "shown first: evicted");
}

/// Two items naming one picture: the second, asked while the first reads it, is told too once it
/// is there.
#[tokio::test]
async fn an_item_asking_for_a_picture_being_read_is_told_when_it_is_there() {
    let fixture = Fixture::reaching(
        "waiting",
        Anywhere {
            gate: Some(Gate::default()),
            ..Anywhere::default()
        },
    );
    fixture
        .anywhere
        .replay
        .on(Method::Get, "/avatar/0c0ffee?s=80", png("b", None));
    let avatars = fixture.avatars(super::MAX_BYTES);
    let gate = fixture.anywhere.gate.as_ref().unwrap();
    let (one, two) = (key(1), key(2));

    let (first, second) = tokio::join!(
        avatars.fetch_at(&fixture.forge, &one, vec![ELSEWHERE.to_owned()], at(0)),
        async {
            gate.asked.notified().await;
            let second = avatars
                .fetch_at(&fixture.forge, &two, vec![ELSEWHERE.to_owned()], at(0))
                .await;
            gate.open.notify_one();
            second
        }
    );

    assert!(second.is_empty(), "not read twice");
    assert_eq!(first, [key(1), key(2)], "both told");
    assert_eq!(fixture.anywhere.replay.sent().len(), 1);
}

/// The index is the cache's own file, but what it names is checked: a file elsewhere (another
/// directory, an absolute path) starts the cache again, and is neither shown nor removed.
#[tokio::test]
async fn an_index_naming_a_file_outside_the_directory_starts_again() {
    let fixture = Fixture::new("escape");
    let outside = fixture.dir.with_extension("outside.png");
    std::fs::write(&outside, PNG).unwrap();
    for file in [
        format!("../{}", outside.file_name().unwrap().to_string_lossy()),
        outside.display().to_string(),
        "sub/0.picture".to_owned(),
    ] {
        std::fs::create_dir_all(&fixture.dir).unwrap();
        let index = serde_json::json!({
            "version": super::INDEX_VERSION,
            "pictures": {
                ON_HOST: {"file": file, "etag": null, "read_at": at(0).0, "used_at": at(0).0, "size": 1},
            },
        });
        std::fs::write(fixture.dir.join(super::INDEX), index.to_string()).unwrap();
        // Room for nothing: whatever is kept would be evicted, its file removed.
        let avatars = fixture.avatars(0);

        assert!(
            avatars.cached_at(&[ON_HOST.to_owned()], at(1)).await.is_empty(),
            "{file:?} not shown"
        );
        fixture
            .forge
            .read
            .on(Method::Get, "/uploads/user/avatar/2/avatar.png", png("a", None));
        let _ = fixture.fetch(&avatars, &[ON_HOST], at(1)).await;
        assert!(outside.exists(), "{file:?} not removed");
    }
    std::fs::remove_file(outside).unwrap();
}

/// Counts the reads in flight, and the most at once; each answers a picture after a few turns
/// of the runtime (so that reads started together overlap).
#[derive(Default)]
struct Counting {
    now: std::sync::atomic::AtomicUsize,
    most: std::sync::atomic::AtomicUsize,
    sent: std::sync::Mutex<Vec<String>>,
}

impl Fetch for Counting {
    fn fetch(&self, request: Request) -> BoxFuture<'_, SourceResult<Response>> {
        use std::sync::atomic::Ordering;
        Box::pin(async move {
            let now = self.now.fetch_add(1, Ordering::SeqCst) + 1;
            self.most.fetch_max(now, Ordering::SeqCst);
            self.sent.lock().unwrap().push(request.path.clone());
            for _ in 0..10 {
                tokio::task::yield_now().await;
            }
            self.now.fetch_sub(1, Ordering::SeqCst);
            Ok(png(&request.path, None))
        })
    }
}

/// A feed's authors (#600): each picture read once however many items show it, a bounded
/// number at once, every item that shows a new one told.
#[tokio::test]
async fn a_feeds_authors_pictures_are_read_once_each_a_few_at_once() {
    let dir = std::env::temp_dir().join(format!("gargouille-avatars-feed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let counting = Arc::new(Counting::default());
    let avatars = Avatars::new(dir.clone(), Arc::clone(&counting) as Arc<dyn Fetch>);
    let forge = Forge {
        read: Arc::new(Replay::default()),
    };
    let url = |person: u64| format!("https://avatars.example.net/u/{person}");
    // Twenty items by ten people: two items each.
    let wanted: Vec<(ItemKey, String)> = (1..=20).map(|number| (key(number), url(number % 10))).collect();

    let mut told = avatars.fetch_for_at(&forge, wanted.clone(), at(0)).await;

    assert_eq!(counting.sent.lock().unwrap().len(), 10, "each person's once");
    let most = counting.most.load(std::sync::atomic::Ordering::SeqCst);
    assert!(most <= super::AT_ONCE, "at most {} at once, not {most}", super::AT_ONCE);
    told.sort_by_key(ToString::to_string);
    let mut every: Vec<ItemKey> = (1..=20).map(key).collect();
    every.sort_by_key(ToString::to_string);
    assert_eq!(told, every, "every item told");

    assert!(
        avatars.fetch_for_at(&forge, wanted, at(1)).await.is_empty(),
        "kept: nothing new"
    );
    assert_eq!(counting.sent.lock().unwrap().len(), 10, "nor read again");
    let _ = std::fs::remove_dir_all(&dir);
}
