//! People's pictures (#521): the avatars the sources name (a reviewer's, a comment author's, an
//! item's author's), read in the background and kept on disk, in the cache directory, for the
//! app to draw from a local file. Nothing is read on the UI thread, nor until an item is opened.
//!
//! A picture on a connection's own host (a self-hosted GitLab's, a Jira site's) is read through
//! the connection, with its token ([`Connector::picture`]); any other (github.com's avatar host,
//! Gravatar, a CDN) without credentials. HTTPS only. What is kept is bounded
//! ([`MAX_BYTES`]: the least recently shown go first); a picture is read again after a day,
//! conditionally on its `ETag`. Whatever fails (offline, not a picture, too large) is left to the
//! initials, and not asked again for a while.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use gargouille_llm::Connect;
use gargouille_model::{Item, ItemKey, ReviewThread, Section, Timestamp};
use gargouille_source::Connector;
use gargouille_source::http::{Request, Response, Transport};
use serde::{Deserialize, Serialize};

/// What the pictures kept may weigh together, at most.
pub(crate) const MAX_BYTES: u64 = 32 * 1024 * 1024;

/// What one picture may weigh, at most: an avatar is a few kilobytes.
const MAX_PICTURE: usize = 1024 * 1024;

/// How long a picture is shown before it is asked again (conditionally).
const FRESH_FOR: i64 = 24 * 60 * 60 * 1000;

/// How long a picture that could not be read waits before it is asked again.
const RETRY_AFTER: i64 = 60 * 60 * 1000;

/// How long reading one picture may take.
const TIMEOUT: Duration = Duration::from_secs(20);

/// The index of the pictures kept, in the directory.
const INDEX: &str = "index.json";

/// The index's format: another one is a cache to start again.
const INDEX_VERSION: u32 = 1;

/// The pictures kept on disk, and what is being read.
pub(crate) struct Avatars {
    dir: PathBuf,
    /// How a picture off every connection's host is reached: without credentials.
    connect: Arc<dyn Connect>,
    max_bytes: u64,
    /// The index, read on first use; held while it changes, never while a picture is read.
    index: tokio::sync::Mutex<Option<Index>>,
    /// The pictures being read, and when the ones that failed did.
    reads: Mutex<Reads>,
    /// A transport per origin, for the pictures read without credentials.
    anonymous: Mutex<HashMap<String, Arc<dyn Transport>>>,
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
    reading: HashSet<String>,
    failed: HashMap<String, Timestamp>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Index {
    version: u32,
    /// The next file's number.
    next: u64,
    /// Each picture kept, by the URL its source names.
    pictures: BTreeMap<String, Kept>,
}

impl Default for Index {
    fn default() -> Self {
        Self {
            version: INDEX_VERSION,
            next: 0,
            pictures: BTreeMap::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Kept {
    /// Its file, in the directory.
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
    /// The pictures kept in `dir`, read through `connect` when off every connection's host.
    pub(crate) fn new(dir: PathBuf, connect: Arc<dyn Connect>) -> Self {
        Self {
            dir,
            connect,
            max_bytes: MAX_BYTES,
            index: tokio::sync::Mutex::new(None),
            reads: Mutex::default(),
            anonymous: Mutex::default(),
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
        urls.iter()
            .filter_map(|url| {
                let kept = index.pictures.get_mut(url)?;
                kept.used_at = now;
                Some((url.clone(), self.dir.join(&kept.file)))
            })
            .collect()
    }

    /// Reads the pictures of `urls` not kept yet, or kept for longer than a day, through
    /// `connector` (their source's connection) on its host, without credentials elsewhere;
    /// whether any is new or changed.
    pub(crate) async fn fetch(&self, connector: &dyn Connector, urls: Vec<String>) -> bool {
        self.fetch_at(connector, urls, Timestamp::now()).await
    }

    pub(crate) async fn fetch_at(&self, connector: &dyn Connector, urls: Vec<String>, now: Timestamp) -> bool {
        let due: Vec<(String, Option<String>)> = {
            let mut index = self.index.lock().await;
            let index = self.loaded(&mut index).await;
            let mut reads = self.reads.lock().unwrap_or_else(PoisonError::into_inner);
            reads.failed.retain(|_, at| now.0.saturating_sub(at.0) < RETRY_AFTER);
            let mut due = Vec::new();
            for url in urls {
                let kept = index.pictures.get(&url);
                if !is_https(&url)
                    || reads.reading.contains(&url)
                    || reads.failed.contains_key(&url)
                    || kept.is_some_and(|kept| now.0.saturating_sub(kept.read_at.0) < FRESH_FOR)
                    || due.iter().any(|(known, _)| *known == url)
                {
                    continue;
                }
                reads.reading.insert(url.clone());
                due.push((url, kept.and_then(|kept| kept.etag.clone())));
            }
            due
        };
        if due.is_empty() {
            return false;
        }
        let read =
            futures::future::join_all(due.iter().map(|(url, etag)| self.read(connector, url, etag.as_deref()))).await;

        let mut index = self.index.lock().await;
        let index = self.loaded(&mut index).await;
        let mut changed = false;
        for ((url, _), read) in due.into_iter().zip(read) {
            self.reads
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .reading
                .remove(&url);
            match read {
                Ok(response) if response.not_modified() => {
                    if let Some(kept) = index.pictures.get_mut(&url) {
                        kept.read_at = now;
                    }
                }
                Ok(response) if is_picture(&response.body) && response.body.len() <= MAX_PICTURE => {
                    match self.keep(index, &url, &response, now).await {
                        Ok(()) => changed = true,
                        Err(error) => tracing::warn!("cannot keep a picture: {error}"),
                    }
                }
                Ok(_) => self.failed(&url, now, "not a picture, or too large"),
                Err(error) => self.failed(&url, now, &error.to_string()),
            }
        }
        self.evict(index).await;
        if let Err(error) = self.save(index).await {
            tracing::warn!("cannot write the pictures' index: {error}");
        }
        changed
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
        let transport = self.anonymous(url)?;
        transport
            .send(Request::get(url).etag(etag.map(str::to_owned)).timeout(TIMEOUT))
            .await
    }

    /// A transport to `url`'s origin, without credentials.
    fn anonymous(&self, url: &str) -> gargouille_source::Result<Arc<dyn Transport>> {
        let origin = origin(url).ok_or_else(|| gargouille_source::Error::Other("not a URL".to_owned()))?;
        let mut transports = self.anonymous.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(transport) = transports.get(&origin) {
            return Ok(Arc::clone(transport));
        }
        let transport: Arc<dyn Transport> = Arc::from(self.connect.connect(&origin, None)?);
        transports.insert(origin, Arc::clone(&transport));
        Ok(transport)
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

    /// Writes `response`'s picture of `url` to its file (a new one, or the one it had).
    async fn keep(&self, index: &mut Index, url: &str, response: &Response, now: Timestamp) -> std::io::Result<()> {
        let file = if let Some(kept) = index.pictures.get(url) {
            kept.file.clone()
        } else {
            index.next += 1;
            format!("{}.picture", index.next)
        };
        write_atomically(&self.dir, &file, &response.body).await?;
        index.pictures.insert(
            url.to_owned(),
            Kept {
                file,
                etag: response.etag().map(str::to_owned),
                read_at: now,
                used_at: now,
                size: u64::try_from(response.body.len()).unwrap_or(u64::MAX),
            },
        );
        Ok(())
    }

    /// Removes the least recently shown pictures until what is kept fits [`Self::max_bytes`].
    async fn evict(&self, index: &mut Index) {
        let mut total: u64 = index.pictures.values().map(|kept| kept.size).sum();
        while total > self.max_bytes {
            let Some(oldest) = index
                .pictures
                .iter()
                .min_by_key(|(_, kept)| kept.used_at)
                .map(|(url, _)| url.clone())
            else {
                break;
            };
            if let Some(kept) = index.pictures.remove(&oldest) {
                total = total.saturating_sub(kept.size);
                let _ = tokio::fs::remove_file(self.dir.join(&kept.file)).await;
            }
        }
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
            Ok(mut index) if index.version == INDEX_VERSION => {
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

    async fn save(&self, index: &Index) -> std::io::Result<()> {
        let text = serde_json::to_vec(index).map_err(std::io::Error::other)?;
        write_atomically(&self.dir, INDEX, &text).await
    }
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

/// `url`'s origin: `https://host[:port]`.
fn origin(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let authority = rest.split(['/', '?', '#']).next()?;
    (!authority.is_empty() && !authority.contains('@')).then(|| format!("https://{authority}"))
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

/// Reads the pictures of `urls`, named by item `key` (of `connection`), not kept yet, through
/// its connection; publishes [`Changed::Avatars`] for `key` when one is new or changed.
///
/// [`Changed::Avatars`]: crate::Changed::Avatars
pub(crate) async fn read(shared: &crate::Shared, connection: &str, key: &ItemKey, urls: Vec<String>) {
    if urls.is_empty() {
        return;
    }
    let Ok(connector) = shared.connector(connection) else {
        return;
    };
    if shared.avatars.fetch(connector.as_ref(), urls).await {
        shared
            .publish_unrecorded(crate::Changed::Avatars, key.to_string())
            .await;
    }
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
            Section::Discussion(comments) => comments.iter().for_each(|comment| add(&comment.avatar)),
            _ => {}
        }
    }
    urls
}

#[cfg(test)]
mod tests;
