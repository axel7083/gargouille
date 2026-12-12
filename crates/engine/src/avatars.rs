//! People's pictures (#521): the avatars the sources name (a reviewer's, a comment author's, an
//! item's author's), read in the background and kept on disk, in the cache directory, for the
//! app to draw from a local file. Nothing is read on the UI thread: an item's people's once it is
//! opened, the authors of a feed's entries once the feed is read (#600), so that the lists' rows
//! draw them too.
//!
//! A picture on a connection's own host (a self-hosted instance's) is read through the
//! connection, with its token ([`Connector::picture`]); any other (the source's avatar host, a
//! CDN) without credentials ([`Fetch`]). HTTPS only, [`MAX_PICTURE`] at most, refused while it is
//! read. What is kept is bounded ([`MAX_BYTES`]: the least recently shown go first); a picture is
//! read again after a day, conditionally on its `ETag`. Whatever fails (offline, not a picture,
//! too large) is left to the initials, and not asked again for a while.
//!
//! Each file is named after its content: the app draws a file once per session, by its path, so a
//! changed picture is given under a new one.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::future::BoxFuture;
use futures::{FutureExt as _, StreamExt as _};
use gargouille_model::{Item, ItemKey, ReviewThread, Section, Timestamp};
use gargouille_source::http::{Fetch, MAX_PICTURE, Request, Response};
use gargouille_source::{Connector, FeedConfig};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};

/// What the pictures kept may weigh together, at most.
pub(crate) const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// How long a picture is shown before it is asked again (conditionally).
const FRESH_FOR: i64 = 24 * 60 * 60 * 1000;

/// How long a picture that could not be read waits before it is asked again.
const RETRY_AFTER: i64 = 60 * 60 * 1000;

/// How long reading one picture may take.
const TIMEOUT: Duration = Duration::from_secs(20);

/// How many pictures one read reads at the same time, at most (a feed's authors may be many).
const AT_ONCE: usize = 4;

/// How long after a picture is shown the index is written down: the pictures shown meanwhile
/// (an item's, a page's) are written at once.
const SHOWN_SAVED_AFTER: Duration = Duration::from_secs(30);

/// The index of the pictures kept, in the directory.
const INDEX: &str = "index.json";

/// The index's format: another one is a cache to start again.
const INDEX_VERSION: u32 = 1;

/// A picture's file's extension, after the hex SHA-256 of its content.
const EXTENSION: &str = ".picture";

/// The pictures kept on disk, and what is being read.
pub(crate) struct Avatars {
    dir: PathBuf,
    /// How a picture off every connection's host is reached: without credentials.
    fetch: Arc<dyn Fetch>,
    max_bytes: u64,
    /// The index, read on first use; held while it changes, never while a picture is read.
    index: Arc<tokio::sync::Mutex<Option<Index>>>,
    /// The pictures being read, and when the ones that failed did.
    reads: Mutex<Reads>,
    /// Whether the index is to be written down, [`SHOWN_SAVED_AFTER`] after a picture was shown.
    saving: Arc<AtomicBool>,
}

impl std::fmt::Debug for Avatars {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Avatars")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
struct Reads {
    /// Each picture being read, with the items waiting for it (who asked first, and who asked
    /// while it was read).
    reading: HashMap<String, Vec<ItemKey>>,
    failed: HashMap<String, Timestamp>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Index {
    version: u32,
    /// Each picture kept, by the URL its source names.
    pictures: BTreeMap<String, Kept>,
    /// Whether it changed since it was written (a picture shown).
    #[serde(skip)]
    dirty: bool,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            version: INDEX_VERSION,
            pictures: BTreeMap::new(),
            dirty: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    /// Its file, in the directory: named after its content ([`file_name`]).
    file: String,
    /// Its `ETag`, to ask whether it changed.
    etag: Option<String>,
    /// When it was read, or confirmed unchanged.
    read_at: Timestamp,
    /// When it was last shown (or read).
    used_at: Timestamp,
    /// What it weighs.
    size: u64,
}

impl Avatars {
    /// The pictures kept in `dir`, read through `fetch` when off every connection's host.
    pub(crate) fn new(dir: PathBuf, fetch: Arc<dyn Fetch>) -> Self {
        Self {
            dir,
            fetch,
            max_bytes: MAX_BYTES,
            index: Arc::new(tokio::sync::Mutex::new(None)),
            reads: Mutex::default(),
            saving: Arc::new(AtomicBool::new(false)),
        }
    }

    /// The same, keeping at most `max_bytes`.
    #[cfg(test)]
    pub(crate) fn max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }

    /// The local files of the pictures of `urls` kept, by URL; the others are not there yet.
    pub(crate) async fn cached(&self, urls: &[String]) -> HashMap<String, PathBuf> {
        self.cached_at(urls, Timestamp::now()).await
    }

    pub(crate) async fn cached_at(&self, urls: &[String], now: Timestamp) -> HashMap<String, PathBuf> {
        let mut index = self.index.lock().await;
        let index = self.loaded(&mut index).await;
        let mut shown = HashMap::new();
        for url in urls {
            if let Some(kept) = index.pictures.get_mut(url) {
                if kept.used_at != now {
                    kept.used_at = now;
                    index.dirty = true;
                }
                shown.insert(url.clone(), self.dir.join(&kept.file));
            }
        }
        if index.dirty {
            self.save_later();
        }
        shown
    }

    /// Writes the index down [`SHOWN_SAVED_AFTER`] from now, unless that is already planned:
    /// when the pictures were shown outlives a restart without a write each time.
    fn save_later(&self) {
        if self.saving.swap(true, Ordering::AcqRel) {
            return;
        }
        let (index, dir, saving) = (Arc::clone(&self.index), self.dir.clone(), Arc::clone(&self.saving));
        tokio::spawn(async move {
            tokio::time::sleep(SHOWN_SAVED_AFTER).await;
            let mut index = index.lock().await;
            saving.store(false, Ordering::Release);
            if let Some(index) = index.as_mut().filter(|index| index.dirty)
                && let Err(error) = save(&dir, index).await
            {
                tracing::warn!("cannot write the pictures' index: {error}");
            }
        });
    }

    /// Reads the pictures of `urls`, named by item `key`, not kept yet or kept for longer than a
    /// day, through `connector` (their source's connection) on its host, without credentials
    /// elsewhere. The items whose pictures are new or changed: `key`, and the items that asked
    /// for one of them while it was read for `key`. A picture another item is reading is not read
    /// again: `key` is told with that item.
    pub(crate) async fn fetch(&self, connector: &dyn Connector, key: &ItemKey, urls: Vec<String>) -> Vec<ItemKey> {
        self.fetch_at(connector, key, urls, Timestamp::now()).await
    }

    pub(crate) async fn fetch_at(
        &self,
        connector: &dyn Connector,
        key: &ItemKey,
        urls: Vec<String>,
        now: Timestamp,
    ) -> Vec<ItemKey> {
        let wanted = urls.into_iter().map(|url| (key.clone(), url)).collect();
        self.fetch_for_at(connector, wanted, now).await
    }

    /// Reads the pictures `wanted` names, each by an item that shows it (a feed's entries, their
    /// authors'), as [`fetch`](Self::fetch) does: each URL once, however many items show it. The
    /// items whose pictures are new or changed.
    pub(crate) async fn fetch_for(&self, connector: &dyn Connector, wanted: Vec<(ItemKey, String)>) -> Vec<ItemKey> {
        self.fetch_for_at(connector, wanted, Timestamp::now()).await
    }

    pub(crate) async fn fetch_for_at(
        &self,
        connector: &dyn Connector,
        wanted: Vec<(ItemKey, String)>,
        now: Timestamp,
    ) -> Vec<ItemKey> {
        let due: Vec<(String, Option<String>)> = {
            let mut index = self.index.lock().await;
            let index = self.loaded(&mut index).await;
            let mut reads = self.reads.lock().unwrap_or_else(PoisonError::into_inner);
            reads.failed.retain(|_, at| now.0.saturating_sub(at.0) < RETRY_AFTER);
            let mut due = Vec::new();
            for (key, url) in wanted {
                // Being read (here for another item, or by another read): told with it.
                if let Some(waiting) = reads.reading.get_mut(&url) {
                    if !waiting.contains(&key) {
                        waiting.push(key);
                    }
                    continue;
                }
                let kept = index.pictures.get(&url);
                if !is_https(&url)
                    || reads.failed.contains_key(&url)
                    || kept.is_some_and(|kept| now.0.saturating_sub(kept.read_at.0) < FRESH_FOR)
                {
                    continue;
                }
                reads.reading.insert(url.clone(), vec![key]);
                due.push((url, kept.and_then(|kept| kept.etag.clone())));
            }
            due
        };
        if due.is_empty() {
            return Vec::new();
        }
        let reads: Vec<BoxFuture<'_, gargouille_source::Result<Response>>> = due
            .iter()
            .map(|(url, etag)| self.read(connector, url, etag.as_deref()).boxed())
            .collect();
        let read: Vec<_> = futures::stream::iter(reads).buffered(AT_ONCE).collect().await;

        let mut index = self.index.lock().await;
        let index = self.loaded(&mut index).await;
        let mut told: Vec<ItemKey> = Vec::new();
        let mut replaced = Vec::new();
        for ((url, _), read) in due.into_iter().zip(read) {
            let waiting = self
                .reads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .reading
                .remove(&url)
                .unwrap_or_default();
            match read {
                Ok(response) if response.not_modified() => {
                    if let Some(kept) = index.pictures.get_mut(&url) {
                        kept.read_at = now;
                    }
                }
                Ok(response) if is_picture(&response.body) => match self.keep(index, &url, &response, now).await {
                    Ok(previous) => {
                        replaced.extend(previous);
                        for waiting in waiting {
                            if !told.contains(&waiting) {
                                told.push(waiting);
                            }
                        }
                    }
                    Err(error) => tracing::warn!("cannot keep a picture: {error}"),
                },
                Ok(_) => self.failed(&url, now, "not a picture"),
                Err(error) => self.failed(&url, now, &error.to_string()),
            }
        }
        let evicted = evict(index, self.max_bytes);
        if let Err(error) = save(&self.dir, index).await {
            tracing::warn!("cannot write the pictures' index: {error}");
        }
        // Once the index no longer names them: the files no picture kept uses.
        for file in replaced.into_iter().chain(evicted) {
            if !index.pictures.values().any(|kept| kept.file == file) {
                let _ = tokio::fs::remove_file(self.dir.join(&file)).await;
            }
        }
        told
    }

    /// Reads `url`: through `connector` on its host, without credentials elsewhere.
    async fn read(
        &self,
        connector: &dyn Connector,
        url: &str,
        etag: Option<&str>,
    ) -> gargouille_source::Result<Response> {
        if let Some(read) = connector.picture(url, etag) {
            return tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(|_| gargouille_source::Error::Unreachable("timed out".to_owned()))?;
        }
        self.fetch
            .fetch(
                Request::get(url)
                    .etag(etag.map(str::to_owned))
                    .timeout(TIMEOUT)
                    .max_body(MAX_PICTURE),
            )
            .await
    }

    fn failed(&self, url: &str, now: Timestamp, why: &str) {
        // The URL may name its owner: it is left out.
        tracing::debug!("a picture could not be read: {why}");
        self.reads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .failed
            .insert(url.to_owned(), now);
    }

    /// Writes `response`'s picture of `url` to the file named after its content; the file it
    /// had before, when another.
    async fn keep(
        &self,
        index: &mut Index,
        url: &str,
        response: &Response,
        now: Timestamp,
    ) -> std::io::Result<Option<String>> {
        let file = file_name(&response.body);
        if !tokio::fs::try_exists(self.dir.join(&file)).await.unwrap_or(false) {
            write_atomically(&self.dir, &file, &response.body).await?;
        }
        let previous = index.pictures.insert(
            url.to_owned(),
            Kept {
                file: file.clone(),
                etag: response.etag().map(str::to_owned),
                read_at: now,
                used_at: now,
                size: u64::try_from(response.body.len()).unwrap_or(u64::MAX),
            },
        );
        Ok(previous
            .map(|previous| previous.file)
            .filter(|previous| *previous != file))
    }

    /// The index, read from the directory on first use. One that cannot be read, or of another
    /// format, starts the cache again: the pictures are read again when shown.
    async fn loaded<'a>(&self, index: &'a mut Option<Index>) -> &'a mut Index {
        if index.is_none() {
            *index = Some(self.load().await);
        }
        index.get_or_insert_default()
    }

    async fn load(&self) -> Index {
        let text = match tokio::fs::read(self.dir.join(INDEX)).await {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Index::default(),
            Err(error) => {
                tracing::warn!("cannot read the pictures' index: {error}");
                return self.start_again().await;
            }
        };
        match serde_json::from_slice::<Index>(&text) {
            // Every file a picture's name: nothing outside the directory is shown or removed.
            Ok(mut index)
                if index.version == INDEX_VERSION && index.pictures.values().all(|kept| is_file_name(&kept.file)) =>
            {
                let mut gone = Vec::new();
                for (url, kept) in &index.pictures {
                    if !tokio::fs::try_exists(self.dir.join(&kept.file)).await.unwrap_or(false) {
                        gone.push(url.clone());
                    }
                }
                for url in gone {
                    index.pictures.remove(&url);
                }
                index
            }
            _ => self.start_again().await,
        }
    }

    /// Empties the directory: what is in it is not known.
    async fn start_again(&self) -> Index {
        if let Err(error) = tokio::fs::remove_dir_all(&self.dir).await
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!("cannot empty the pictures' directory: {error}");
        }
        Index::default()
    }
}

/// Forgets the least recently shown pictures until the files kept fit `max_bytes` (a file two
/// URLs share counted once); the files no picture left uses, to remove once the index is written.
fn evict(index: &mut Index, max_bytes: u64) -> Vec<String> {
    let mut files: HashMap<String, (usize, u64)> = HashMap::new();
    for kept in index.pictures.values() {
        files.entry(kept.file.clone()).or_insert((0, kept.size)).0 += 1;
    }
    let mut total: u64 = files.values().map(|(_, size)| size).sum();
    let mut order: Vec<(Timestamp, String)> = index
        .pictures
        .iter()
        .map(|(url, kept)| (kept.used_at, url.clone()))
        .collect();
    order.sort();
    let mut unused = Vec::new();
    for (_, url) in order {
        if total <= max_bytes {
            break;
        }
        let Some(kept) = index.pictures.remove(&url) else {
            continue;
        };
        if let Some((users, size)) = files.get_mut(&kept.file) {
            *users -= 1;
            if *users == 0 {
                total = total.saturating_sub(*size);
                unused.push(kept.file);
            }
        }
    }
    unused
}

async fn save(dir: &Path, index: &mut Index) -> std::io::Result<()> {
    let text = serde_json::to_vec(index).map_err(std::io::Error::other)?;
    write_atomically(dir, INDEX, &text).await?;
    index.dirty = false;
    Ok(())
}

/// The file `picture` is kept in: the hex SHA-256 of its content, and [`EXTENSION`].
fn file_name(picture: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut name = String::with_capacity(64 + EXTENSION.len());
    for byte in Sha256::digest(picture) {
        let _ = write!(name, "{byte:02x}");
    }
    name.push_str(EXTENSION);
    name
}

/// Whether `file` is a name [`file_name`] gives: one file in the directory, never a path
/// elsewhere.
fn is_file_name(file: &str) -> bool {
    file.strip_suffix(EXTENSION)
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')))
}

/// Writes `bytes` to `name` in `dir` (made when missing) through a temporary file renamed: a
/// reader never sees half of it.
async fn write_atomically(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    tokio::fs::create_dir_all(dir).await?;
    let partial = dir.join(format!("{name}.partial"));
    tokio::fs::write(&partial, bytes).await?;
    tokio::fs::rename(&partial, dir.join(name)).await
}

fn is_https(url: &str) -> bool {
    url.starts_with("https://")
}

/// Whether `bytes` are a picture the app draws: PNG, JPEG, GIF or WebP.
fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF87a")
        || bytes.starts_with(b"GIF89a")
        || (bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP")
}

/// Reads the pictures of item `key`'s people (its author, reviewers and comment authors, as
/// stored) not kept yet, through its connection; publishes [`Changed::Avatars`] for it when one
/// is new or changed. Failures are left to the initials.
///
/// [`Changed::Avatars`]: crate::Changed::Avatars
pub(crate) async fn opened(shared: Arc<crate::Shared>, key: ItemKey) {
    let lookup = key.clone();
    let stored = shared
        .store(move |store| {
            store.read(|r| {
                let Some(item) = r.item(&lookup)? else {
                    return Ok(None);
                };
                let sections = r.details(&lookup)?.map_or_default(|details| details.sections);
                Ok(Some((item, sections)))
            })
        })
        .await;
    let (item, sections) = match stored {
        Ok(Some(stored)) => stored,
        Ok(None) => return,
        Err(error) => {
            tracing::warn!("cannot read an item's people: {error}");
            return;
        }
    };
    let urls = of(&item, &sections);
    read(&shared, &item.connection, &key, urls).await;
}

/// Reads the pictures of the authors of `feed`'s entries (as stored, once it was read) not kept
/// yet, through its connection: the inbox's and the views' rows draw them without their items
/// being opened (#600). Publishes [`Changed::Avatars`] for each item whose author's is new or
/// changed. Failures are left to the initials.
///
/// [`Changed::Avatars`]: crate::Changed::Avatars
pub(crate) async fn listed(shared: Arc<crate::Shared>, feed: FeedConfig) {
    let id = feed.id.clone();
    let rows = match shared.store(move |store| store.read(|r| r.feed(&id))).await {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!(feed = feed.id, "cannot read a feed's authors: {error}");
            return;
        }
    };
    let wanted: Vec<(ItemKey, String)> = rows
        .into_iter()
        .filter_map(|row| Some((row.item.key, row.item.author_avatar?)))
        .collect();
    if wanted.is_empty() {
        return;
    }
    let Ok(connector) = shared.connector(&feed.connection) else {
        return;
    };
    let told = shared.avatars.fetch_for(connector.as_ref(), wanted).await;
    tell(&shared, told).await;
}

/// Reads the pictures of `urls`, named by item `key` (of `connection`), not kept yet, through
/// its connection; publishes [`Changed::Avatars`] for `key` when one is new or changed, and for
/// the items that asked for one while it was read.
///
/// [`Changed::Avatars`]: crate::Changed::Avatars
pub(crate) async fn read(shared: &crate::Shared, connection: &str, key: &ItemKey, urls: Vec<String>) {
    if urls.is_empty() {
        return;
    }
    let Ok(connector) = shared.connector(connection) else {
        return;
    };
    let told = shared.avatars.fetch(connector.as_ref(), key, urls).await;
    tell(shared, told).await;
}

/// Publishes [`Changed::Avatars`] for each of `told`, in one commit.
///
/// [`Changed::Avatars`]: crate::Changed::Avatars
async fn tell(shared: &crate::Shared, told: Vec<ItemKey>) {
    let keys = told.iter().map(ItemKey::to_string).collect();
    shared.publish_unrecorded_all(crate::Changed::Avatars, keys).await;
}

/// The pictures the comments of `threads` name, each once.
pub(crate) fn of_threads(threads: &[ReviewThread]) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    for url in threads
        .iter()
        .flat_map(|thread| &thread.comments)
        .filter_map(|comment| comment.avatar.as_ref())
    {
        if !urls.contains(url) {
            urls.push(url.clone());
        }
    }
    urls
}

/// The pictures `item` and its `sections` name: its author's, its reviewers', its comment
/// authors', each once.
pub(crate) fn of(item: &Item, sections: &[Section]) -> Vec<String> {
    let mut urls: Vec<String> = Vec::new();
    let mut add = |url: &Option<String>| {
        if let Some(url) = url
            && !urls.contains(url)
        {
            urls.push(url.clone());
        }
    };
    add(&item.author_avatar);
    for section in sections {
        match section {
            Section::Reviews(reviews) => reviews.reviewers.iter().for_each(|review| add(&review.avatar)),
            Section::Discussion(discussion) => discussion.comments.iter().for_each(|comment| add(&comment.avatar)),
            _ => {}
        }
    }
    urls
}

#[cfg(test)]
mod tests;
