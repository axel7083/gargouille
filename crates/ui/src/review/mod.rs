//! Reviewing a change: the files it touches.

mod file_tree;

use std::sync::Arc;

use gpui_kit::{ElementId, SharedString};

pub use file_tree::{ChangedFile, FileTree, FileTreeEvent, FileTreeMode, FileTreeState};

/// The part `part` of the element `id`: "files-tokio/src/lib.rs" for a test to find.
pub(crate) fn child(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), part.into())
}
