//! A session working in git, as the views read it: the diffs between two of its points, read
//! once per pair and split by file off the main thread.

use std::sync::Arc;

use gargouille_model::agent::SnapshotPoint;
use gpui_kit::SharedString;

/// Two points of a session's worktree a diff goes between: from, to.
pub type DiffPair = (SnapshotPoint, SnapshotPoint);

/// A file a diff changes: its path, its lines added and removed, and its own patch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// Where it is (where it went, for a file renamed; where it was, for a file removed).
    pub path: SharedString,
    /// Lines added.
    pub added: usize,
    /// Lines removed.
    pub removed: usize,
    /// Its part of the patch, as `git diff` writes it: what a diff component shows.
    pub patch: SharedString,
}

/// A diff between two points of a session's worktree, as read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffRead {
    /// On its way.
    Reading,
    /// Read: the files it changes, in git's order.
    Read(Arc<[FileChange]>),
    /// Larger than Gargouille's git reads (32 MiB): not shown.
    TooLarge,
    /// Why it could not be read.
    Failed(SharedString),
}

impl DiffRead {
    /// A diff that could not be read because of `error`: too large, or why.
    #[must_use]
    pub fn failed(error: &gargouille_engine::Error) -> Self {
        match error {
            gargouille_engine::Error::GitTooLarge { .. } => Self::TooLarge,
            error => Self::Failed(super::explain_git(error)),
        }
    }
}

/// The files `patch` (a `git diff`) changes, each with its counts and its own part of the patch.
#[must_use]
pub fn files(patch: &str) -> Vec<FileChange> {
    let mut files = Vec::new();
    let mut start = None;
    let mut offset = 0;
    for line in patch.split_inclusive('\n') {
        if line.starts_with("diff --git ") {
            if let Some(from) = start {
                files.push(file(&patch[from..offset]));
            }
            start = Some(offset);
        }
        offset += line.len();
    }
    if let Some(from) = start {
        files.push(file(&patch[from..]));
    }
    files
}

/// One file's part of a patch.
fn file(part: &str) -> FileChange {
    let (mut added, mut removed) = (0, 0);
    let (mut old, mut new, mut renamed) = (None, None, None);
    // Its header comes before its first hunk; after it, `--- x` is a removed line.
    let mut header = true;
    for line in part.lines().skip(1) {
        if line.starts_with("@@") {
            header = false;
            continue;
        }
        if header {
            if let Some(path) = line.strip_prefix("--- ") {
                old = side(path, "a/");
            } else if let Some(path) = line.strip_prefix("+++ ") {
                new = side(path, "b/");
            } else if let Some(path) = line.strip_prefix("rename to ") {
                renamed = Some(path.to_owned());
            }
            continue;
        }
        match line.as_bytes().first() {
            Some(b'+') => added += 1,
            Some(b'-') => removed += 1,
            _ => {}
        }
    }
    let path = new
        .or(renamed)
        .or(old)
        .unwrap_or_else(|| named_in_first_line(part.lines().next().unwrap_or_default()));
    FileChange {
        path: path.into(),
        added,
        removed,
        patch: part.to_owned().into(),
    }
}

/// The path a `---` or `+++` line names; `None` for `/dev/null`.
fn side(path: &str, prefix: &str) -> Option<String> {
    let path = path.trim_end_matches('\t');
    if path == "/dev/null" {
        return None;
    }
    Some(path.strip_prefix(prefix).unwrap_or(path).to_owned())
}

/// The path of `diff --git a/<path> b/<path>` (a file without hunks: binary, mode only).
fn named_in_first_line(line: &str) -> String {
    let rest = line.strip_prefix("diff --git ").unwrap_or(line);
    match rest.rfind(" b/") {
        Some(at) => rest[at + 3..].to_owned(),
        None => rest.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_is_split_by_file_with_its_counts() {
        let patch = "diff --git a/README.md b/README.md\nindex 1..2 100644\n--- a/README.md\n+++ b/README.md\n\
                     @@ -1 +1,2 @@\n-widget\n+widget, cached\n+--- a line that looks like a header\n\
                     diff --git a/notes.txt b/notes.txt\nnew file mode 100644\nindex 0..3\n--- /dev/null\n\
                     +++ b/notes.txt\n@@ -0,0 +1 @@\n+the agent's notes\n\
                     diff --git a/old.rs b/old.rs\ndeleted file mode 100644\n--- a/old.rs\n+++ /dev/null\n\
                     @@ -1,2 +0,0 @@\n-fn old() {}\n-\n";
        let files = files(patch);
        let summary: Vec<(&str, usize, usize)> = files
            .iter()
            .map(|file| (file.path.as_ref(), file.added, file.removed))
            .collect();
        assert_eq!(summary, [("README.md", 2, 1), ("notes.txt", 1, 0), ("old.rs", 0, 2)]);
        assert!(files[1].patch.starts_with("diff --git a/notes.txt"));
        assert!(files[1].patch.ends_with("+the agent's notes\n"));
        assert_eq!(
            files.iter().map(|file| file.patch.len()).sum::<usize>(),
            patch.len(),
            "every line in one file's part"
        );
    }

    #[test]
    fn a_diff_over_what_git_reads_is_too_large_not_failed() {
        let too_large = gargouille_engine::Error::GitTooLarge {
            what: "git diff".into(),
            limit: 32 * 1024 * 1024,
        };
        assert_eq!(DiffRead::failed(&too_large), DiffRead::TooLarge);
        assert!(matches!(
            DiffRead::failed(&gargouille_engine::Error::Git("bad object".into())),
            DiffRead::Failed(said) if said.contains("bad object")
        ));
    }

    #[test]
    fn a_file_without_hunks_is_named_by_its_first_line() {
        let files = files(
            "diff --git a/logo.png b/logo.png\nindex 1..2 100644\nBinary files a/logo.png and b/logo.png differ\n\
             diff --git a/a.txt b/b.txt\nsimilarity index 100%\nrename from a.txt\nrename to b.txt\n",
        );
        let summary: Vec<(&str, usize, usize)> = files
            .iter()
            .map(|file| (file.path.as_ref(), file.added, file.removed))
            .collect();
        assert_eq!(summary, [("logo.png", 0, 0), ("b.txt", 0, 0)]);
        assert_eq!(super::files(""), []);
    }
}
