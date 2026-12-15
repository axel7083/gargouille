//! The images in the text the app shows (a description's, a comment's, an agent's message), read
//! in the background for the app's Markdown (#908), never on the UI thread.
//!
//! **Whose credentials.** A file a user attached on a forge (an image dropped in a GitHub issue,
//! a GitLab upload) is read through the connection whose attachment it is, with its token: each
//! source kind knows its attachments' URLs ([`Connector::attachment`]) and sends its token to its
//! own host only. Any other image is read through the shared client ([`Fetch`]) without
//! credentials, cookies or a referrer. A redirect away from a host (a signed URL on a storage
//! host) is followed without credentials too, [`MAX_REDIRECTS`] at most. HTTPS only.
//!
//! **What is taken.** [`MAX_IMAGE`] at most (refused while it is read), an answer whose
//! `Content-Type` says an image (or says nothing more than bytes), and whose content is a PNG,
//! JPEG, GIF or WebP: the format comes from the bytes, never from the header. SVG is refused,
//! whatever it is served as: it is a document (scripts, external references, fonts, unbounded
//! drawing work), not pixels, and a badge drawn as SVG shows as its alt text.
//!
//! **What is kept.** In memory, [`MEMORY_BYTES`] at most (the least recently asked go first), and
//! on disk in the cache directory, [`MAX_BYTES`] at most (the least recently used go first), one
//! file per URL: an image at a URL is taken as unchanging. What failed is not asked again for
//! [`IMAGE_RETRY`]. Decoding is the app's, off its UI thread.
//!
//! **Privacy.** Every image in the text shown is read when shown, as a browser does: its host
//! learns the address and the time. Nothing identifies the user beyond that: no cookie, no
//! referrer, no token off the connection's own host.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use gargouille_model::Timestamp;
use gargouille_source::Connector;
use gargouille_source::http::{Fetch, Request, Response};
use sha2::{Digest as _, Sha256};

/// What one image may weigh, at most (bytes): GitHub's own limit for an attached image.
pub const MAX_IMAGE: usize = 10 * 1024 * 1024;

/// What the images kept on disk may weigh together, at most.
pub(crate) const MAX_BYTES: u64 = 256 * 1024 * 1024;

/// What the images kept in memory may weigh together, at most.
pub(crate) const MEMORY_BYTES: usize = 64 * 1024 * 1024;

/// How long an image that could not be had waits before it is asked again: the app's own
/// loader waits as long before asking again.
pub const IMAGE_RETRY: Duration = Duration::from_mins(5);

/// [`IMAGE_RETRY`], in milliseconds.
pub(crate) fn retry_after() -> i64 {
    i64::try_from(IMAGE_RETRY.as_millis()).unwrap_or(i64::MAX)
}

/// How long reading one image (each hop) may take.
const TIMEOUT: Duration = Duration::from_secs(30);

/// Redirects followed off a host, at most.
pub(crate) const MAX_REDIRECTS: usize = 5;

/// How many images are read at the same time, at most.
const AT_ONCE: usize = 4;

/// An image file's extension, after the hex SHA-256 of its URL.
const EXTENSION: &str = ".image";

/// What an image is, by its bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    /// PNG.
    Png,
    /// JPEG.
    Jpeg,
    /// GIF, maybe animated.
    Gif,
    /// WebP, maybe animated.
    Webp,
}

impl ImageFormat {
    /// The format of `bytes`, by their first bytes; `None` when they are none the app draws.
    #[must_use]
    pub fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }
}

/// An image read: its format and its bytes, undecoded.
#[derive(Clone, PartialEq, Eq)]
pub struct Image {
    /// What it is.
    pub format: ImageFormat,
    /// Its bytes, as served.
    pub bytes: Arc<[u8]>,
}

impl std::fmt::Debug for Image {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Image")
            .field("format", &self.format)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// Why an image can't be had, in words that name neither its URL nor a credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused(pub(crate) String);

impl Refused {
    fn new(why: impl Into<String>) -> Self {
        Self(why.into())
    }
}

/// Who waits for an image another read reads.
type Waiter = futures::channel::oneshot::Sender<Result<Image, Refused>>;

/// The images kept, in memory and on disk, and what is being read.
pub(crate) struct Images {
    dir: PathBuf,
    /// How an image no connection serves as its attachment is reached: without credentials.
    fetch: Arc<dyn Fetch>,
    max_bytes: u64,
    memory_bytes: usize,
    memory: Mutex<Memory>,
    /// When each image that could not be had failed.
    failed: Mutex<HashMap<String, Timestamp>>,
    /// The images being read, with who waits for each besides its reader.
    reading: Mutex<HashMap<String, Vec<Waiter>>>,
    permits: tokio::sync::Semaphore,
}

impl std::fmt::Debug for Images {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Images").field("dir", &self.dir).finish_non_exhaustive()
    }
}

/// The images kept in memory, each with when it was last asked for.
#[derive(Debug, Default)]
struct Memory {
    images: HashMap<String, (Image, u64)>,
    weight: usize,
    clock: u64,
}

impl Memory {
    fn get(&mut self, url: &str) -> Option<Image> {
        self.clock += 1;
        let clock = self.clock;
        self.images.get_mut(url).map(|(image, used)| {
            *used = clock;
            image.clone()
        })
    }

    /// Keeps `image`, then forgets the least recently asked for until all fit `bound`.
    fn put(&mut self, url: &str, image: Image, bound: usize) {
        self.clock += 1;
        self.weight += image.bytes.len();
        if let Some((previous, _)) = self.images.insert(url.to_owned(), (image, self.clock)) {
            self.weight -= previous.bytes.len();
        }
        while self.weight > bound {
            let Some(oldest) = self
                .images
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(url, _)| url.clone())
            else {
                break;
            };
            if let Some((image, _)) = self.images.remove(&oldest) {
                self.weight -= image.bytes.len();
            }
        }
    }
}

impl Images {
    /// The images kept in `dir`, read through `fetch` when no connection's attachments.
    pub(crate) fn new(dir: PathBuf, fetch: Arc<dyn Fetch>) -> Self {
        Self {
            dir,
            fetch,
            max_bytes: MAX_BYTES,
            memory_bytes: MEMORY_BYTES,
            memory: Mutex::default(),
            failed: Mutex::default(),
            reading: Mutex::default(),
            permits: tokio::sync::Semaphore::new(AT_ONCE),
        }
    }

    /// The same, keeping `max_bytes` on disk and `memory_bytes` in memory at most.
    #[cfg(test)]
    pub(crate) fn bounded(mut self, max_bytes: u64, memory_bytes: usize) -> Self {
        self.max_bytes = max_bytes;
        self.memory_bytes = memory_bytes;
        self
    }

    /// The image at `url`, at `now`: kept, or read (through the first of `connectors` whose
    /// attachment it is, with its credentials; else without any), checked and kept. Read once
    /// however many ask for it meanwhile; not asked again for [`IMAGE_RETRY`] once it failed.
    pub(crate) async fn get(
        &self,
        url: &str,
        connectors: &[Arc<dyn Connector>],
        now: Timestamp,
    ) -> Result<Image, Refused> {
        if !is_https(url) {
            return Err(Refused::new("not an https:// image"));
        }
        if let Some(image) = self.memory.lock().unwrap_or_else(PoisonError::into_inner).get(url) {
            return Ok(image);
        }
        {
            let mut failed = self.failed.lock().unwrap_or_else(PoisonError::into_inner);
            failed.retain(|_, at| now.0.saturating_sub(at.0) < retry_after());
            if failed.contains_key(url) {
                return Err(Refused::new("failed a moment ago"));
            }
        }
        let waiting = {
            let mut reading = self.reading.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(waiters) = reading.get_mut(url) {
                let (sender, receiver) = futures::channel::oneshot::channel();
                waiters.push(sender);
                Some(receiver)
            } else {
                reading.insert(url.to_owned(), Vec::new());
                None
            }
        };
        if let Some(waiting) = waiting {
            return waiting.await.unwrap_or_else(|_| Err(Refused::new("its read stopped")));
        }
        let outcome = self.load(url, connectors).await;
        match &outcome {
            Ok(image) => {
                self.memory
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .put(url, image.clone(), self.memory_bytes);
            }
            Err(why) => {
                // The URL may name its owner: it is left out.
                tracing::debug!("an image could not be had: {}", why.0);
                self.failed
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(url.to_owned(), now);
            }
        }
        let waiters = self
            .reading
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(url)
            .unwrap_or_default();
        for waiter in waiters {
            let _ = waiter.send(outcome.clone());
        }
        outcome
    }

    /// The image at `url`: from the disk when kept there, else read and kept.
    async fn load(&self, url: &str, connectors: &[Arc<dyn Connector>]) -> Result<Image, Refused> {
        let file = self.dir.join(file_name(url));
        if let Some(image) = kept(file.clone()).await {
            return Ok(image);
        }
        let permit = self.permits.acquire().await.map_err(|_| Refused::new("stopping"))?;
        let response = self.read(url, connectors).await?;
        drop(permit);
        let format = checked(&response)?;
        let image = Image {
            format,
            bytes: response.body.into(),
        };
        let (dir, bytes, max_bytes) = (self.dir.clone(), Arc::clone(&image.bytes), self.max_bytes);
        let written = tokio::task::spawn_blocking(move || {
            write_atomically(&dir, &file, &bytes)?;
            evict(&dir, max_bytes);
            std::io::Result::Ok(())
        })
        .await;
        if let Ok(Err(error)) = written {
            tracing::warn!("cannot keep an image: {error}");
        }
        Ok(image)
    }

    /// Reads `url`: through the first of `connectors` whose attachment it is, else without
    /// credentials; a redirect handed back followed without credentials.
    async fn read(&self, url: &str, connectors: &[Arc<dyn Connector>]) -> Result<Response, Refused> {
        let attachment = connectors
            .iter()
            .find_map(|connector| connector.attachment(url, MAX_IMAGE));
        let mut response = match attachment {
            Some(read) => tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(|_| Refused::new("timed out"))?
                .map_err(|error| refused(&error))?,
            None => self.fetch(url).await?,
        };
        for _ in 0..MAX_REDIRECTS {
            let Some(next) = response.redirect().map(str::to_owned) else {
                return Ok(response);
            };
            if !is_https(&next) {
                return Err(Refused::new("redirected off HTTPS"));
            }
            response = self.fetch(&next).await?;
        }
        Err(Refused::new("too many redirects"))
    }

    /// Reads `url` without any credentials.
    async fn fetch(&self, url: &str) -> Result<Response, Refused> {
        self.fetch
            .fetch(Request::get(url).timeout(TIMEOUT).max_body(MAX_IMAGE).redirect_back())
            .await
            .map_err(|error| refused(&error))
    }
}

fn refused(error: &gargouille_source::Error) -> Refused {
    Refused(error.to_string())
}

/// The format of `response`'s image, or why it is none the app takes: its `Content-Type` (when
/// it says one) an image's, or bytes; never SVG; its content a PNG, JPEG, GIF or WebP.
pub(crate) fn checked(response: &Response) -> Result<ImageFormat, Refused> {
    if let Some(content_type) = response.header("content-type") {
        let mime = content_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        if mime.starts_with("image/svg") {
            return Err(Refused::new("SVG is not taken"));
        }
        let bytes = matches!(mime.as_str(), "application/octet-stream" | "binary/octet-stream");
        if !mime.starts_with("image/") && !bytes {
            return Err(Refused::new("not an image"));
        }
    }
    ImageFormat::of(&response.body).ok_or_else(|| Refused::new("not an image the app draws"))
}

/// The image kept in `file`, used now; `None` when there is none, or it is no image.
async fn kept(file: PathBuf) -> Option<Image> {
    tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&file).ok()?;
        let Some(format) = ImageFormat::of(&bytes) else {
            let _ = std::fs::remove_file(&file);
            return None;
        };
        // When it was used: the least recently used go first.
        if let Ok(opened) = std::fs::File::options().write(true).open(&file) {
            let _ = opened.set_modified(SystemTime::now());
        }
        Some(Image {
            format,
            bytes: bytes.into(),
        })
    })
    .await
    .ok()
    .flatten()
}

/// The file the image at `url` is kept in: the hex SHA-256 of its URL, and [`EXTENSION`].
fn file_name(url: &str) -> String {
    use std::fmt::Write as _;
    let mut name = String::with_capacity(64 + EXTENSION.len());
    for byte in Sha256::digest(url.as_bytes()) {
        let _ = write!(name, "{byte:02x}");
    }
    name.push_str(EXTENSION);
    name
}

/// Writes `bytes` to `file` in `dir` (made when missing) through a temporary file renamed: a
/// reader never sees half of it.
fn write_atomically(dir: &Path, file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let partial = file.with_extension("partial");
    std::fs::write(&partial, bytes)?;
    std::fs::rename(&partial, file)
}

/// Removes the least recently used images of `dir` until those left weigh `max_bytes` at most.
fn evict(dir: &Path, max_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(EXTENSION))
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            Some((metadata.modified().ok()?, metadata.len(), entry.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, size, _)| size).sum();
    files.sort();
    for (_, size, path) in files {
        if total <= max_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
}

fn is_https(url: &str) -> bool {
    url.get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"))
}

#[cfg(test)]
mod tests;
