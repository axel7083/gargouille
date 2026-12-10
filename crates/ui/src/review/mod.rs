//! Reviewing a change: its diff with threads under their lines, the files it touches, the
//! commits the review covers, the review's menu, and the review sent at the end.

mod commits;
mod diff;
mod file_tree;
mod finish;
mod options;
mod reactions;
mod thread;

use std::sync::Arc;

use gpui_kit::{ElementId, SharedString};

pub use commits::{Commit, CommitPicker, CommitSelection, PointPicker};
pub use diff::{ReviewDiff, ReviewDiffState, ReviewFile, ReviewLine, ReviewLines};
pub use file_tree::{ChangedFile, FileTree, FileTreeEvent, FileTreeMode, FileTreeState};
pub use finish::{FinishReview, PendingComment, Verdict};
pub use gargouille_model::Reaction;
pub use options::{ReviewOptions, ThreadVisibility};
pub use reactions::{ReactionCount, Reactions};
pub use thread::ReviewThread;

/// The part `part` of the element `id`: "files-tokio/src/lib.rs" for a test to find.
pub(crate) fn child(id: &ElementId, part: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(Arc::new(id.clone()), part.into())
}
