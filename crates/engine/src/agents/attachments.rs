//! A prompt's attachments as content blocks ([`send`]): each goes as the block its
//! [`Attachment::delivery`] chooses from what the session's agent takes, a file read here, on the
//! blocking pool, within [`MAX_ATTACHMENT_BYTES`] when it goes whole, and only while the prompt so
//! far leaves room for it ([`MAX_PROMPT_BYTES`]): its size is checked before it is read. Only a
//! regular file is read, opened without waiting (a named pipe never blocks the send). Each block
//! is checked as ACP requires ([`PromptContent::problem`]), as the attachment it is. One that
//! cannot go, cannot be read, is not fit or is too large refuses the whole prompt
//! ([`Error::Attachment`], naming its place among the attachments) before anything is sent or
//! stored.

use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;

use gargouille_model::agent::{
    Attachment, AttachmentError, Delivery, MAX_ATTACHMENT_BYTES, MAX_PROMPT_BYTES, PromptContent, PromptProblem,
    PromptSupport, ResourceBody, SessionKey, StopReason, file_mime_type, file_uri, image_type, is_image_file,
};

use crate::{Error, Result, Shared};

type Refused<T> = std::result::Result<T, AttachmentError>;

/// Sends `text` (left out when blank), then `context` (blocks given with it: what a first message
/// gives about its items), then `attachments`, in order, to session `key`'s agent, as
/// [`super::prompt`] does once each is a block. The blocks given take room in the prompt before
/// the attachments.
pub(crate) async fn send(
    shared: &Arc<Shared>,
    key: SessionKey,
    text: String,
    context: Vec<PromptContent>,
    attachments: Vec<Attachment>,
) -> Result<StopReason> {
    let prompt = prompt(shared, key, text, context, attachments).await?;
    super::prompt(shared, key, prompt).await
}

/// `text` (left out when blank), then `context`, then `attachments`, in order, as the blocks
/// session `key`'s agent takes: the blocks given take room in the prompt before the attachments.
pub(crate) async fn prompt(
    shared: &Arc<Shared>,
    key: SessionKey,
    text: String,
    context: Vec<PromptContent>,
    attachments: Vec<Attachment>,
) -> Result<Vec<PromptContent>> {
    let support = super::prompt_support(shared, key).await?;
    let given: Vec<PromptContent> = (!text.trim().is_empty())
        .then_some(PromptContent::Text(text))
        .into_iter()
        .chain(context)
        .collect();
    let used = given.iter().map(PromptContent::counted_bytes).sum();
    let blocks = tokio::task::spawn_blocking(move || blocks(support, used, attachments))
        .await
        .map_err(|error| {
            // A bug is not a shutdown: its panic goes on.
            if error.is_panic() {
                std::panic::resume_unwind(error.into_panic());
            }
            Error::Stopped
        })??;
    Ok(given.into_iter().chain(blocks).collect())
}

/// What can be told of `attachments` before any agent: each file's path absolute, and a regular
/// file there. Its size and how it goes are the agent's to say ([`prompt`]).
pub(crate) async fn checked(attachments: Vec<Attachment>) -> Result<()> {
    tokio::task::spawn_blocking(move || {
        for (index, attachment) in attachments.iter().enumerate() {
            if let Attachment::File { path } = attachment {
                let name = named(index, path)?;
                regular_file(path, &|reason| AttachmentError::Unreadable {
                    index,
                    name: name.clone(),
                    reason,
                })?;
            }
        }
        Ok::<_, AttachmentError>(())
    })
    .await
    .map_err(|error| {
        // A bug is not a shutdown: its panic goes on.
        if error.is_panic() {
            std::panic::resume_unwind(error.into_panic());
        }
        Error::Stopped
    })??;
    Ok(())
}

/// The name of the file at `path`, attachment `index`, which must be absolute.
fn named(index: usize, path: &Path) -> Refused<String> {
    if !path.is_absolute() {
        return Err(AttachmentError::NotAbsolute {
            index,
            path: path.to_owned(),
        });
    }
    Ok(path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    ))
}

/// `attachments` as blocks, the prompt's text holding `used` bytes before them.
fn blocks(support: PromptSupport, mut used: usize, attachments: Vec<Attachment>) -> Refused<Vec<PromptContent>> {
    let mut blocks = Vec::with_capacity(attachments.len());
    for (index, attachment) in attachments.into_iter().enumerate() {
        let block = content(support, index, attachment, used)?;
        used += block.counted_bytes();
        blocks.push(block);
    }
    Ok(blocks)
}

/// Attachment `index` as the block an agent taking `support` gets, after `used` bytes of prompt.
fn content(support: PromptSupport, index: usize, attachment: Attachment, used: usize) -> Refused<PromptContent> {
    let delivery = attachment
        .delivery(support)
        .map_err(|why| AttachmentError::Undeliverable { index, why })?;
    let content = match attachment {
        Attachment::Image { data, mime_type } => PromptContent::Image {
            data,
            mime_type,
            uri: None,
        },
        Attachment::File { path } => file(index, &path, support, delivery, used)?,
    };
    match content.problem() {
        Some(PromptProblem::Invalid(reason)) => return Err(AttachmentError::Invalid { index, reason }),
        Some(PromptProblem::TooLarge(bytes)) => {
            return Err(AttachmentError::TooLarge {
                index,
                bytes: bytes as u64,
                limit: MAX_ATTACHMENT_BYTES,
            });
        }
        None => {}
    }
    let total = used + content.counted_bytes();
    if total > MAX_PROMPT_BYTES {
        return Err(AttachmentError::PromptTooLarge {
            index,
            bytes: total as u64,
            limit: MAX_PROMPT_BYTES,
        });
    }
    Ok(content)
}

/// The file at `path` as `delivery` says: its link, its bytes as an image (as any other file when
/// they are none of the image types models take), or embedded.
fn file(index: usize, path: &Path, support: PromptSupport, delivery: Delivery, used: usize) -> Refused<PromptContent> {
    let name = named(index, path)?;
    let unreadable = |reason: String| AttachmentError::Unreadable {
        index,
        name: name.clone(),
        reason,
    };
    let uri = file_uri(path).ok_or_else(|| unreadable("its path is not UTF-8".into()))?;
    let mime_type = file_mime_type(path).map(str::to_owned);
    let link = |size: u64| PromptContent::ResourceLink {
        uri: uri.clone(),
        name: name.clone(),
        mime_type: mime_type.clone(),
        title: None,
        description: None,
        size: Some(size),
    };
    if delivery == Delivery::Link {
        // Not read: its size alone.
        return Ok(link(regular_file(path, &unreadable)?.len()));
    }
    let data = read(index, path, used, &unreadable)?;
    if delivery == Delivery::Image {
        if let Some(image) = image_type(&data) {
            return Ok(PromptContent::Image {
                data: data.into(),
                mime_type: image.to_owned(),
                uri: Some(uri),
            });
        }
        if Delivery::file(support, false) == Delivery::Link {
            return Ok(link(data.len() as u64));
        }
    }
    Ok(PromptContent::Resource {
        uri,
        mime_type,
        body: match String::from_utf8(data) {
            Ok(text) => ResourceBody::Text(text),
            Err(binary) => ResourceBody::Blob(binary.into_bytes().into()),
        },
    })
}

/// What a file attached is, as far as it can be told before it is sent: its size, and the image
/// type its first bytes hold when it is named as an image ([`is_image_file`]) and small enough to
/// go whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LookedAt {
    /// Its size, in bytes.
    pub bytes: u64,
    /// The image type its bytes hold ([`image_type`]); `None` for any other file.
    pub image: Option<&'static str>,
}

/// Looks at the file at `path` as [`Engine::send`](crate::Engine::send) will read it, without reading it whole: a regular
/// file only (never a folder, a named pipe or a device), opened without waiting; its size, and for
/// a file named as an image of at most [`MAX_ATTACHMENT_BYTES`], whether its first bytes are one.
/// Blocking: call it off the UI thread.
///
/// # Errors
///
/// Why it cannot be read, in words.
pub fn look_at_file(path: &Path) -> std::result::Result<LookedAt, String> {
    let unreadable = |reason: String| reason;
    let bytes = regular_file(path, &unreadable)?.len();
    let image = if is_image_file(path) && bytes <= MAX_ATTACHMENT_BYTES as u64 {
        let file = open(path).map_err(|error| error.to_string())?;
        if !file.metadata().map_err(|error| error.to_string())?.is_file() {
            return Err("it is not a file".into());
        }
        let mut head = Vec::with_capacity(12);
        file.take(12)
            .read_to_end(&mut head)
            .map_err(|error| error.to_string())?;
        image_type(&head)
    } else {
        None
    };
    Ok(LookedAt { bytes, image })
}

/// The metadata of `path`, a regular file (not a directory, a named pipe, a device).
fn regular_file<E>(path: &Path, unreadable: &impl Fn(String) -> E) -> std::result::Result<std::fs::Metadata, E> {
    let metadata = std::fs::metadata(path).map_err(|error| unreadable(error.to_string()))?;
    if metadata.is_file() {
        Ok(metadata)
    } else {
        Err(unreadable("it is not a file".into()))
    }
}

/// The bytes of the regular file at `path`, at most [`MAX_ATTACHMENT_BYTES`], `used` bytes of the
/// prompt before them: refused before it is read when its size passes either limit, and once
/// [`MAX_ATTACHMENT_BYTES`] is passed when it grows meanwhile.
fn read(index: usize, path: &Path, used: usize, unreadable: &impl Fn(String) -> AttachmentError) -> Refused<Vec<u8>> {
    let too_large = |bytes: u64| AttachmentError::TooLarge {
        index,
        bytes,
        limit: MAX_ATTACHMENT_BYTES,
    };
    let size = regular_file(path, unreadable)?.len();
    if size > MAX_ATTACHMENT_BYTES as u64 {
        return Err(too_large(size));
    }
    let total = used as u64 + size;
    if total > MAX_PROMPT_BYTES as u64 {
        return Err(AttachmentError::PromptTooLarge {
            index,
            bytes: total,
            limit: MAX_PROMPT_BYTES,
        });
    }
    let file = open(path).map_err(|error| unreadable(error.to_string()))?;
    // What was opened, in case the path changed since.
    let opened = file.metadata().map_err(|error| unreadable(error.to_string()))?;
    if !opened.is_file() {
        return Err(unreadable("it is not a file".into()));
    }
    let mut data = Vec::with_capacity(usize::try_from(opened.len().min(size)).unwrap_or_default());
    file.take(MAX_ATTACHMENT_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|error| unreadable(error.to_string()))?;
    if data.len() > MAX_ATTACHMENT_BYTES {
        return Err(too_large(data.len() as u64));
    }
    Ok(data)
}

/// `path` opened to read, never waiting: on Unix, without blocking (`O_NONBLOCK`), so that a named
/// pipe put in a regular file's place meanwhile opens at once, to be refused.
fn open(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed());
    }
    options.open(path)
}
