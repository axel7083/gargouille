//! What the user attaches to a prompt besides its text: an image pasted, a file attached or
//! dropped. Each goes to the agent as one of ACP's content blocks, chosen from what the agent
//! advertised (`promptCapabilities`, [`PromptSupport`]) before anything is sent
//! ([`Attachment::delivery`]):
//!
//! - an image pasted goes as an `image` block; to an agent not taking images it is refused,
//!   never dropped ([`Undeliverable::ImagesNotTaken`]): it has no file the agent could read. Only
//!   the image types models commonly take go (PNG, JPEG, GIF, WebP): another is refused
//!   ([`Undeliverable::ImageType`]), for the app to convert it first;
//! - an image file (named `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp`) goes as an `image` block, its
//!   MIME type told by its bytes ([`image_type`]); to an agent not taking images, as a
//!   `resource_link` to the file, which every agent takes and may read itself. One whose bytes are
//!   none of those types goes as any other file;
//! - any other file goes embedded whole, a `resource` block (its text, else its bytes), to an
//!   agent taking embedded context; to any other, as a `resource_link` to it.
//!
//! What is embedded or sent as an image is bounded by [`MAX_ATTACHMENT_BYTES`] each, and the
//! prompt by [`MAX_PROMPT_BYTES`](super::MAX_PROMPT_BYTES), checked before each file is read:
//! more is refused, never cut. Each block is checked as ACP requires it
//! ([`PromptContent::problem`](super::PromptContent::problem)), as the attachment it is.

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

    /// How it goes to an agent taking `support` (see the module's rules), or why it cannot go at
    /// all. The app says so before sending. An image file whose bytes turn out to be no image
    /// when it is read goes as [`Delivery::file`] says of any other file.
    ///
    /// # Errors
    ///
    /// An image pasted, to an agent not taking images or of a type models do not commonly take.
    pub fn delivery(&self, support: PromptSupport) -> Result<Delivery, Undeliverable> {
        match self {
            Self::Image { mime_type, .. } => {
                if !support.image {
                    Err(Undeliverable::ImagesNotTaken)
                } else if !is_image_type(mime_type) {
                    Err(Undeliverable::ImageType(mime_type.clone()))
                } else {
                    Ok(Delivery::Image)
                }
            }
            Self::File { path } => Ok(Delivery::file(support, is_image_file(path))),
        }
    }
}

impl Delivery {
    /// How a file goes to an agent taking `support`: an image (`image`: one of the types models
    /// commonly take) as an image, else as a link; any other file embedded, else as a link.
    #[must_use]
    pub fn file(support: PromptSupport, image: bool) -> Self {
        match (image, support.image, support.embedded_context) {
            (true, true, _) => Self::Image,
            (false, _, true) => Self::Embedded,
            _ => Self::Link,
        }
    }
}

/// Why an attachment cannot go to an agent at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Undeliverable {
    /// An image pasted, to an agent not taking images: there is no file it could read instead.
    #[error("the agent does not take images")]
    ImagesNotTaken,
    /// An image pasted of a type models do not commonly take (SVG, TIFF, BMP…): converted to one
    /// they do (PNG) first.
    #[error("{0} is not an image type models take (PNG, JPEG, GIF or WebP)")]
    ImageType(String),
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

/// The image type `data` holds, told by its first bytes, when it is one of those models commonly
/// take: PNG, JPEG, GIF, WebP.
#[must_use]
pub fn image_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Whether `mime` (parameters aside, any case) is one of the image types models commonly take.
fn is_image_type(mime: &str) -> bool {
    let essence = mime.split(';').next().unwrap_or_default().trim();
    IMAGE_TYPES.iter().any(|(_, known)| known.eq_ignore_ascii_case(essence))
}

/// Whether the file at `path` is named as an image of a type models commonly take (`.png`,
/// `.jpg`, `.jpeg`, `.gif`, `.webp`, any case): it goes as an image when its bytes are one.
#[must_use]
pub fn is_image_file(path: &Path) -> bool {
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
    /// It cannot go to this agent at all ([`Attachment::delivery`]).
    #[error("attachment {}: {why}", .index + 1)]
    Undeliverable {
        /// Its place among the attachments, from 0.
        index: usize,
        /// Why.
        why: Undeliverable,
    },
    /// Its block is not what ACP requires (an empty image, a MIME type that is none).
    #[error("attachment {}: {reason}", .index + 1)]
    Invalid {
        /// Its place among the attachments, from 0.
        index: usize,
        /// What is wrong.
        reason: String,
    },
    /// The file's path is not absolute.
    #[error("attachment {}: {path:?} is not an absolute path", .index + 1)]
    NotAbsolute {
        /// Its place among the attachments, from 0.
        index: usize,
        /// The path given.
        path: PathBuf,
    },
    /// The file cannot be read: gone, a directory, a named pipe or a device, not allowed.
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
    /// With it, the prompt (its text and the attachments before it) holds more than
    /// [`MAX_PROMPT_BYTES`](super::MAX_PROMPT_BYTES): refused before it is read.
    #[error("attachment {}: the prompt would hold {bytes} bytes, more than the {limit} a prompt may hold", .index + 1)]
    PromptTooLarge {
        /// Its place among the attachments, from 0.
        index: usize,
        /// What the prompt would hold with it (at least).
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
        assert_eq!(pasted.delivery(ALL), Ok(Delivery::Image));
        assert_eq!(
            pasted.delivery(PromptSupport { image: false, ..ALL }),
            Err(Undeliverable::ImagesNotTaken)
        );
        // Parameters and case aside.
        let jpeg = Attachment::Image {
            data: b"jpg".as_slice().into(),
            mime_type: "IMAGE/JPEG; q=1".into(),
        };
        assert_eq!(jpeg.delivery(ALL), Ok(Delivery::Image));
        for mime in ["image/svg+xml", "image/tiff", "image/bmp"] {
            let other = Attachment::Image {
                data: b"x".as_slice().into(),
                mime_type: mime.into(),
            };
            assert_eq!(
                other.delivery(ALL),
                Err(Undeliverable::ImageType(mime.into())),
                "{mime}"
            );
        }
        assert_eq!(pasted.mime_type(), Some("image/png"));
    }

    #[test]
    fn an_image_file_goes_as_an_image_else_as_a_link() {
        let picture = file("Screenshot.PNG");
        assert_eq!(picture.mime_type(), Some("image/png"));
        assert_eq!(picture.delivery(ALL), Ok(Delivery::Image));
        // Never embedded as bytes the agent said it cannot look at.
        assert_eq!(
            picture.delivery(PromptSupport { image: false, ..ALL }),
            Ok(Delivery::Link)
        );
        assert_eq!(picture.delivery(NONE), Ok(Delivery::Link));
    }

    #[test]
    fn any_other_file_is_embedded_else_linked() {
        for name in ["notes.md", "main.rs", "drawing.svg", "Makefile"] {
            assert_eq!(file(name).delivery(ALL), Ok(Delivery::Embedded), "{name}");
            assert_eq!(
                file(name).delivery(PromptSupport {
                    embedded_context: false,
                    ..ALL
                }),
                Ok(Delivery::Link),
                "{name}"
            );
        }
        assert_eq!(file("main.rs").mime_type(), None);
        assert_eq!(file("drawing.svg").mime_type(), Some("image/svg+xml"));
    }

    #[test]
    fn an_images_type_is_told_by_its_first_bytes() {
        assert_eq!(image_type(b"\x89PNG\r\n\x1a\nrest"), Some("image/png"));
        assert_eq!(image_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(image_type(b"GIF89a..."), Some("image/gif"));
        assert_eq!(image_type(b"RIFF\x10\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(image_type(b"RIFF\x10\0\0\0WAVE"), None);
        assert_eq!(image_type(b"<svg/>"), None);
        assert_eq!(image_type(b""), None);
    }

    #[test]
    fn a_file_whose_bytes_are_no_image_goes_as_any_other() {
        assert_eq!(Delivery::file(ALL, false), Delivery::Embedded);
        assert_eq!(
            Delivery::file(
                PromptSupport {
                    embedded_context: false,
                    ..ALL
                },
                false
            ),
            Delivery::Link
        );
        assert_eq!(
            Delivery::file(PromptSupport { image: false, ..ALL }, true),
            Delivery::Link
        );
    }
}
