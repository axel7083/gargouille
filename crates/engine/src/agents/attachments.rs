//! A prompt's attachments as content blocks ([`send`]): each goes as the block its
//! [`Attachment::delivery`] chooses from what the session's agent takes, a file read here, on the
//! blocking pool, within [`MAX_ATTACHMENT_BYTES`] when it goes whole. One that cannot go, cannot
//! be read or is too large refuses the whole prompt ([`Error::Attachment`]) before anything is
//! sent or stored.

use std::io::Read as _;
use std::path::Path;
use std::sync::Arc;

use gargouille_model::agent::{
    Attachment, AttachmentError, Delivery, MAX_ATTACHMENT_BYTES, PromptContent, PromptSupport, ResourceBody,
    SessionKey, StopReason, file_mime_type, file_uri,
};

use crate::{Error, Result, Shared};

/// Sends `text` (left out when blank) then `attachments`, in order, to session `key`'s agent, as
/// [`super::prompt`] does once each is a block.
pub(crate) async fn send(
    shared: &Arc<Shared>,
    key: SessionKey,
    text: String,
    attachments: Vec<Attachment>,
) -> Result<StopReason> {
    let support = super::prompt_support(shared, key).await?;
    let blocks = tokio::task::spawn_blocking(move || {
        attachments
            .into_iter()
            .enumerate()
            .map(|(index, attachment)| content(support, index, attachment))
            .collect::<std::result::Result<Vec<_>, _>>()
    })
    .await
    .map_err(|_| Error::Stopped)??;
    let mut prompt = Vec::with_capacity(blocks.len() + 1);
    if !text.trim().is_empty() {
        prompt.push(PromptContent::Text(text));
    }
    prompt.extend(blocks);
    super::prompt(shared, key, prompt).await
}

/// Attachment `index` as the block an agent taking `support` gets.
fn content(
    support: PromptSupport,
    index: usize,
    attachment: Attachment,
) -> std::result::Result<PromptContent, AttachmentError> {
    let delivery = attachment
        .delivery(support)
        .ok_or(AttachmentError::Unsupported { index })?;
    let content = match attachment {
        Attachment::Image { data, mime_type } => PromptContent::Image {
            data,
            mime_type,
            uri: None,
        },
        Attachment::File { path } => file(index, &path, delivery)?,
    };
    // A link is not read: only what goes whole counts.
    let bytes = content.counted_bytes();
    if delivery != Delivery::Link && bytes > MAX_ATTACHMENT_BYTES {
        return Err(AttachmentError::TooLarge {
            index,
            bytes: bytes as u64,
            limit: MAX_ATTACHMENT_BYTES,
        });
    }
    Ok(content)
}

/// The file at `path` as `delivery` says: its link, its bytes as an image, or embedded.
fn file(index: usize, path: &Path, delivery: Delivery) -> std::result::Result<PromptContent, AttachmentError> {
    if !path.is_absolute() {
        return Err(AttachmentError::NotAbsolute {
            index,
            path: path.to_owned(),
        });
    }
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let unreadable = |reason: String| AttachmentError::Unreadable {
        index,
        name: name.clone(),
        reason,
    };
    let uri = file_uri(path).ok_or_else(|| unreadable("its path is not UTF-8".into()))?;
    let mime_type = file_mime_type(path).map(str::to_owned);
    Ok(match delivery {
        Delivery::Link => {
            let metadata = std::fs::metadata(path).map_err(|error| unreadable(error.to_string()))?;
            if !metadata.is_file() {
                return Err(unreadable("it is not a file".into()));
            }
            PromptContent::ResourceLink {
                uri,
                name,
                mime_type,
                title: None,
                description: None,
                size: Some(metadata.len()),
            }
        }
        Delivery::Image => PromptContent::Image {
            data: read(index, path, unreadable)?.into(),
            // An image file has a known image type: that is why it goes as one.
            mime_type: mime_type.ok_or_else(|| unreadable("its image type is unknown".into()))?,
            uri: Some(uri),
        },
        Delivery::Embedded => PromptContent::Resource {
            uri,
            mime_type,
            body: match String::from_utf8(read(index, path, unreadable)?) {
                Ok(text) => ResourceBody::Text(text),
                Err(binary) => ResourceBody::Blob(binary.into_bytes().into()),
            },
        },
    })
}

/// The bytes of the file at `path`, at most [`MAX_ATTACHMENT_BYTES`]: a larger file is refused
/// before it is read, one growing meanwhile once the limit is passed.
fn read(
    index: usize,
    path: &Path,
    unreadable: impl Fn(String) -> AttachmentError,
) -> std::result::Result<Vec<u8>, AttachmentError> {
    let too_large = |bytes: u64| AttachmentError::TooLarge {
        index,
        bytes,
        limit: MAX_ATTACHMENT_BYTES,
    };
    let file = std::fs::File::open(path).map_err(|error| unreadable(error.to_string()))?;
    let metadata = file.metadata().map_err(|error| unreadable(error.to_string()))?;
    if !metadata.is_file() {
        return Err(unreadable("it is not a file".into()));
    }
    if metadata.len() > MAX_ATTACHMENT_BYTES as u64 {
        return Err(too_large(metadata.len()));
    }
    let mut data = Vec::with_capacity(usize::try_from(metadata.len()).unwrap_or_default());
    file.take(MAX_ATTACHMENT_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|error| unreadable(error.to_string()))?;
    if data.len() > MAX_ATTACHMENT_BYTES {
        return Err(too_large(data.len() as u64));
    }
    Ok(data)
}
