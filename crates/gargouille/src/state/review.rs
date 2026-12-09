//! A pull or merge request's review, as its tab reads it: its changes over the range picked,
//! read from the source when asked (each file's patch made ready off the main thread), and the
//! user's drafts and viewed files, read again when the engine says they changed.

use std::collections::HashMap;
use std::hash::{Hash as _, Hasher as _};
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::{ChangeRange, Changes, ItemKey, ReviewDraft};
use gpui_kit::{AppContext as _, Context, SharedString, Task};

/// A change's changes, with what each file shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFiles {
    /// As the source said.
    pub changes: Changes,
    /// Each file's patch, as `git diff` writes it (what a diff shows); `None` when not shown.
    pub patches: Vec<Option<SharedString>>,
    /// What identifies each file's change: viewed in this version, it stays viewed until it
    /// changes.
    pub versions: Vec<String>,
}

impl ReviewFiles {
    /// `changes`, each file's patch and version made ready: off the main thread, it may be large.
    #[must_use]
    pub fn new(changes: Changes) -> Self {
        let patches: Vec<Option<SharedString>> = changes
            .files
            .iter()
            .map(|file| file.git_patch().map(SharedString::from))
            .collect();
        let versions = changes
            .files
            .iter()
            .map(|file| {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                file.path.hash(&mut hasher);
                file.patch.hash(&mut hasher);
                (file.added, file.removed).hash(&mut hasher);
                format!("{:016x}", hasher.finish())
            })
            .collect();
        Self {
            changes,
            patches,
            versions,
        }
    }
}

/// The changes of a review, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangesRead {
    /// On their way.
    Reading,
    /// Read.
    Read(Arc<ReviewFiles>),
    /// Why they could not be read.
    Failed(SharedString),
}

/// A pull or merge request's review: shared by every view of it, kept current by the bridge.
pub struct ReviewModel {
    engine: Arc<Engine>,
    key: ItemKey,
    range: ChangeRange,
    changes: ChangesRead,
    drafts: Vec<ReviewDraft>,
    /// Viewed files, by path: the version seen.
    viewed: HashMap<String, String>,
    reading: Option<Task<()>>,
    /// Drafts and viewed files being read; read again after when asked meanwhile.
    reading_own: Option<Task<()>>,
    again: bool,
}

impl std::fmt::Debug for ReviewModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewModel")
            .field("key", &self.key)
            .field("range", &self.range)
            .finish_non_exhaustive()
    }
}

impl ReviewModel {
    /// The review of `key`, its changes over all its commits read now, with the drafts.
    pub(super) fn new(engine: Arc<Engine>, key: ItemKey, cx: &mut Context<Self>) -> Self {
        let mut model = Self {
            engine,
            key,
            range: ChangeRange::All,
            changes: ChangesRead::Reading,
            drafts: Vec::new(),
            viewed: HashMap::new(),
            reading: None,
            reading_own: None,
            again: false,
        };
        model.read_changes(cx);
        model.refresh_own(cx);
        model
    }

    /// The pull or merge request.
    #[must_use]
    pub fn key(&self) -> &ItemKey {
        &self.key
    }

    /// The commits its changes cover.
    #[must_use]
    pub fn range(&self) -> &ChangeRange {
        &self.range
    }

    /// Its changes, as read.
    #[must_use]
    pub fn changes(&self) -> &ChangesRead {
        &self.changes
    }

    /// The line comments the user is writing, in the order written.
    #[must_use]
    pub fn drafts(&self) -> &[ReviewDraft] {
        &self.drafts
    }

    /// Whether file `path` was marked viewed in `version`.
    #[must_use]
    pub fn is_viewed(&self, path: &str, version: &str) -> bool {
        self.viewed.get(path).is_some_and(|seen| seen == version)
    }

    /// Covers `range` now: its changes are read.
    pub fn set_range(&mut self, range: ChangeRange, cx: &mut Context<Self>) {
        if self.range != range {
            self.range = range;
            self.read_changes(cx);
        }
    }

    /// Reads the changes again, over the same range.
    pub fn read_changes(&mut self, cx: &mut Context<Self>) {
        self.changes = ChangesRead::Reading;
        cx.notify();
        let (engine, key, range) = (Arc::clone(&self.engine), self.key.clone(), self.range.clone());
        // Replaced by a later read: the earlier one is dropped with its task.
        self.reading = Some(cx.spawn(async move |model, cx| {
            let read = match engine.review_changes(key, range).await {
                Ok(changes) => {
                    let files = cx.background_spawn(async move { ReviewFiles::new(changes) }).await;
                    ChangesRead::Read(Arc::new(files))
                }
                Err(error) => ChangesRead::Failed(error.to_string().into()),
            };
            let _ = model.update(cx, |model, cx| {
                model.changes = read;
                model.reading = None;
                cx.notify();
            });
        }));
    }

    /// Reads the drafts and the viewed files again (the engine said they changed).
    pub(super) fn refresh_own(&mut self, cx: &mut Context<Self>) {
        if self.reading_own.is_some() {
            self.again = true;
            return;
        }
        let (engine, key) = (Arc::clone(&self.engine), self.key.clone());
        self.reading_own = Some(cx.spawn(async move |model, cx| {
            let drafts = engine.review_drafts(key.clone()).await;
            let viewed = engine.viewed_files(key).await;
            let _ = model.update(cx, |model, cx| {
                model.reading_own = None;
                match drafts {
                    Ok(drafts) if drafts != model.drafts => {
                        model.drafts = drafts;
                        cx.notify();
                    }
                    Ok(_) => {}
                    Err(error) => tracing::warn!("cannot read the review's drafts: {error}"),
                }
                match viewed {
                    Ok(viewed) => {
                        let viewed: HashMap<String, String> = viewed.into_iter().collect();
                        if viewed != model.viewed {
                            model.viewed = viewed;
                            cx.notify();
                        }
                    }
                    Err(error) => tracing::warn!("cannot read the files viewed: {error}"),
                }
                if std::mem::take(&mut model.again) {
                    model.refresh_own(cx);
                }
            });
        }));
    }
}

#[cfg(test)]
mod tests {
    use gargouille_model::{ChangedFile, FileStatus};

    use super::*;

    fn file(patch: Option<&str>) -> ChangedFile {
        ChangedFile {
            path: "src/lib.rs".into(),
            old_path: None,
            status: FileStatus::Modified,
            added: 1,
            removed: 0,
            patch: patch.map(str::to_owned),
        }
    }

    #[test]
    fn a_files_version_changes_with_its_patch() {
        let read = |patch| {
            ReviewFiles::new(Changes {
                files: vec![file(patch)],
                ..Changes::default()
            })
        };
        let first = read(Some("@@ -1 +1,2 @@\n a\n+b\n"));
        assert!(
            first.patches[0]
                .as_deref()
                .is_some_and(|patch| patch.starts_with("diff --git a/src/lib.rs b/src/lib.rs\n"))
        );
        assert_eq!(first.versions, read(Some("@@ -1 +1,2 @@\n a\n+b\n")).versions);
        assert_ne!(first.versions, read(Some("@@ -1 +1,2 @@\n a\n+c\n")).versions);
        assert_eq!(read(None).patches, [None]);
    }
}
