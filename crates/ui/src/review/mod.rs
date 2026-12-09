//! Reviewing a change: the files it touches, the commits the review covers, and the review
//! sent at the end.

mod commits;
mod file_tree;
mod finish;

use std::sync::Arc;

use gpui_kit::{ElementId, SharedString};

pub use commits::{Commit, CommitPicker, CommitSelection, PointPicker};
pub use file_tree::{ChangedFile, FileTree, FileTreeEvent, FileTreeMode, FileTreeState};
pub use finish::{FinishReview, PendingComment, Verdict};

/// The part `part` of the element `id`: "files-tokio/src/lib.rs" for a test to find.
pub(crate) fn child(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), part.into())
}
