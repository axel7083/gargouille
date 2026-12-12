//! What the user attaches to a prompt besides its text: an image pasted, a file attached or
//! dropped. Each goes to the agent as one of ACP's content blocks, chosen from what the agent
//! advertised (`promptCapabilities`, [`PromptSupport`]) before anything is sent
//! ([`Attachment::delivery`]):
//!
//! - an image pasted goes as an `image` block; to an agent not taking images it is refused,
//!   never dropped ([`AttachmentError::Unsupported`]): it has no file the agent could read;
//! - an image file (PNG, JPEG, GIF, WebP) goes as an `image` block; to an agent not taking images,
//!   as a `resource_link` to the file, which every agent takes and may read itself;
//! - any other file goes embedded whole, a `resource` block (its text, else its bytes), to an
//!   agent taking embedded context; to any other, as a `resource_link` to it.
//!
//! What is embedded or sent as an image is bounded by [`MAX_ATTACHMENT_BYTES`] each, and the
//! prompt by [`MAX_PROMPT_BYTES`](super::MAX_PROMPT_BYTES): more is refused, never cut.

use std::path::{Path, PathBuf};

use super::{Data, MAX_BLOCK_BYTES, PromptSupport};

/// The most an attachment sent whole (an image, an embedded file) may hold, in bytes: a block's
/// limit ([`MAX_BLOCK_BYTES`]), its URI included. A file sent as a link is not read: its size
/// does not count.
pub const MAX_ATTACHMENT_BYTES: usize = MAX_BLOCK_BYTES;

/// Something the user attaches to a prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Attachment {
    /// An image pasted (from the clipboard): its bytes, no file behind them.
    Image {
        /// Its bytes, never empty.
        data: Data,
        /// Its MIME type: `image/png`, `image/jpeg`…
        mime_type: String,
    },
    /// A file on this machine, attached or dropped, by its absolute path: read when the prompt
    /// is sent.
    File {
        /// Its absolute path.
        path: PathBuf,
    },
}

/// How an attachment goes to the agent: which ACP content block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Delivery {
    /// An `image` block: its bytes, its MIME type.
    Image,
    /// A `resource` block: the file embedded whole, its text or its bytes.
    Embedded,
    /// A `resource_link` block: the file's URI, its name, MIME type and size; the agent reads it
    /// itself.
    Link,
}

impl Attachment {
    /// Its MIME type: a pasted image's as given; a file's from its extension
    /// ([`file_mime_type`]), `None` when unknown.
    #[must_use]
    pub fn mime_type(&self) -> Option<&str> {
        match self {
            Self::Image { mime_type, .. } => Some(mime_type),
            Self::File { path } => file_mime_type(path),
        }
    }

    /// How it goes to an agent taking `support` (see the module's rules); `None` when it cannot
    /// go at all (an image pasted, to an agent not taking images). The app says so before
    /// sending.
    #[must_use]
    pub fn delivery(&self, support: PromptSupport) -> Option<Delivery> {
        match self {
            Self::Image { .. } => support.image.then_some(Delivery::Image),
            Self::File { path } if is_image_file(path) => {
                Some(if support.image { Delivery::Image } else { Delivery::Link })
            }
            Self::File { .. } => Some(if support.embedded_context {
                Delivery::Embedded
            } else {
                Delivery::Link
            }),
        }
    }
}

/// The image types a file goes as an `image` block in: those models commonly take.
const IMAGE_TYPES: &[(&str, &str)] = &[
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
];

/// Other types told from a file's extension; any other file goes without a MIME type, which ACP
/// allows of a resource and a link.
const OTHER_TYPES: &[(&str, &str)] = &[
    ("svg", "image/svg+xml"),
    ("pdf", "application/pdf"),
    ("json", "application/json"),
    ("md", "text/markdown"),
    ("txt", "text/plain"),
];

/// The MIME type of the file at `path`, from its extension (any case), when it is one of the
/// types known here.
#[must_use]
pub fn file_mime_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?;
    IMAGE_TYPES
        .iter()
        .chain(OTHER_TYPES)
        .find(|(known, _)| known.eq_ignore_ascii_case(extension))
        .map(|(_, mime)| *mime)
}

fn is_image_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            IMAGE_TYPES
                .iter()
                .any(|(known, _)| known.eq_ignore_ascii_case(extension))
        })
}

/// Why a prompt's attachment is not sent. Nothing of the prompt went to the agent, nor into the
/// transcript.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AttachmentError {
    /// The agent takes nothing it could go as (an image pasted, to an agent not taking images).
    #[error("attachment {}: the agent does not take images", .index + 1)]
    Unsupported {
        /// Its place among the attachments, from 0.
        index: usize,
    },
    /// The file's path is not absolute.
    #[error("attachment {}: {path:?} is not an absolute path", .index + 1)]
    NotAbsolute {
        /// Its place among the attachments, from 0.
        index: usize,
        /// The path given.
        path: PathBuf,
    },
    /// The file cannot be read: gone, a directory, not allowed.
    #[error("attachment {}: cannot read {name}: {reason}", .index + 1)]
    Unreadable {
        /// Its place among the attachments, from 0.
        index: usize,
        /// The file's name.
        name: String,
        /// Why.
        reason: String,
    },
    /// It holds more than [`MAX_ATTACHMENT_BYTES`] to send whole.
    #[error("attachment {}: {bytes} bytes, more than the {limit} an attachment may hold", .index + 1)]
    TooLarge {
        /// Its place among the attachments, from 0.
        index: usize,
        /// Its size (at least).
        bytes: u64,
        /// The limit.
        limit: usize,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: PromptSupport = PromptSupport {
        image: false,
        audio: false,
        embedded_context: false,
    };
    const ALL: PromptSupport = PromptSupport {
        image: true,
        audio: true,
        embedded_context: true,
    };

    fn file(name: &str) -> Attachment {
        Attachment::File {
            path: std::env::temp_dir().join(name),
        }
    }

    #[test]
    fn a_pasted_image_goes_as_an_image_or_not_at_all() {
        let pasted = Attachment::Image {
            data: b"png".as_slice().into(),
            mime_type: "image/png".into(),
        };
        assert_eq!(pasted.delivery(ALL), Some(Delivery::Image));
        assert_eq!(pasted.delivery(PromptSupport { image: false, ..ALL }), None);
        assert_eq!(pasted.mime_type(), Some("image/png"));
    }

    #[test]
    fn an_image_file_goes_as_an_image_else_as_a_link() {
        let picture = file("Screenshot.PNG");
        assert_eq!(picture.mime_type(), Some("image/png"));
        assert_eq!(picture.delivery(ALL), Some(Delivery::Image));
        // Never embedded as bytes the agent said it cannot look at.
        assert_eq!(
            picture.delivery(PromptSupport { image: false, ..ALL }),
            Some(Delivery::Link)
        );
        assert_eq!(picture.delivery(NONE), Some(Delivery::Link));
    }

    #[test]
    fn any_other_file_is_embedded_else_linked() {
        for name in ["notes.md", "main.rs", "drawing.svg", "Makefile"] {
            assert_eq!(file(name).delivery(ALL), Some(Delivery::Embedded), "{name}");
            assert_eq!(
                file(name).delivery(PromptSupport {
                    embedded_context: false,
                    ..ALL
                }),
                Some(Delivery::Link),
                "{name}"
            );
        }
        assert_eq!(file("main.rs").mime_type(), None);
        assert_eq!(file("drawing.svg").mime_type(), Some("image/svg+xml"));
    }
}
