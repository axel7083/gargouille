//! A pull or merge request's changes, as its review shows them: the commits, the files and
//! their patches, the review threads on their lines; and the line comments the user is writing,
//! kept here until the review is submitted.

use serde::{Deserialize, Serialize};

use crate::{Comment, ItemKey, Side, Timestamp};

/// Which of a change's commits a review covers.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "range", rename_all = "snake_case")]
pub enum ChangeRange {
    /// All of them: the change as it would merge, from where it leaves its base.
    All,
    /// From commit `first` to commit `last`, both included (one commit: the same twice), in
    /// the change's order (oldest first).
    Commits {
        /// The first commit, its full id.
        first: String,
        /// The last commit, its full id.
        last: String,
    },
}

/// A change's changes, over a [`ChangeRange`]: what a review shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    /// The commit the files are compared from.
    pub base: String,
    /// The change's head when read: what a review is given on.
    pub head: String,
    /// The change's commits, oldest first, whatever the range: what the picker offers.
    pub commits: Vec<ChangeCommit>,
    /// The files the range changes, in the source's order.
    pub files: Vec<ChangedFile>,
    /// The review threads on the change, on any of its files (untrusted text).
    pub threads: Vec<ReviewThread>,
    /// Files the source has but were not read: there were more than a review reads
    /// ([`Changes::files`] is shorter than the change). `None` when every file was read.
    pub files_left_out: Option<FilesLeftOut>,
}

/// Files a [`Changes`] left out, too many to read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilesLeftOut {
    /// How many files the change has, when the source says; `None` when it does not.
    pub total: Option<u32>,
}

/// One commit of a change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeCommit {
    /// Its full id.
    pub sha: String,
    /// Its message's first line (untrusted).
    pub title: String,
    /// Who wrote it, as the source names them.
    pub author: Option<String>,
    /// When it was written.
    pub at: Option<Timestamp>,
}

impl ChangeCommit {
    /// Its short id, as git shows it: the first seven characters.
    #[must_use]
    pub fn short_sha(&self) -> &str {
        self.sha.get(..7).unwrap_or(&self.sha)
    }
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileStatus {
    /// New.
    Added,
    /// Gone.
    Removed,
    /// Changed in place.
    Modified,
    /// Moved, and maybe changed: [`ChangedFile::old_path`] says from where.
    Renamed,
}

/// One file a change changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    /// Its path after the change (before it, for a removed file).
    pub path: String,
    /// Its path before, when it moved.
    pub old_path: Option<String>,
    /// How it changed.
    pub status: FileStatus,
    /// Lines added.
    pub added: u32,
    /// Lines removed.
    pub removed: u32,
    /// Its hunks, as the source gives them (`@@ -1,3 +1,4 @@` and their lines); `None` when it
    /// is not shown: binary, too large for the source, or left out so the review stays light
    /// (see [`MAX_PATCH`] and [`MAX_PATCHES`]).
    pub patch: Option<String>,
}

/// The largest patch of one file a review keeps; a larger one is left out, said so.
pub const MAX_PATCH: usize = 512 * 1024;

/// The most patch text a review keeps over all its files; the files past it are listed without
/// their patch, said so.
pub const MAX_PATCHES: usize = 8 * 1024 * 1024;

impl ChangedFile {
    /// Its change as `git diff` writes it, for a diff to show: the header, then its hunks;
    /// `None` without a patch.
    #[must_use]
    pub fn git_patch(&self) -> Option<String> {
        let hunks = self.patch.as_deref()?;
        let old = self.old_path.as_deref().unwrap_or(&self.path);
        let (from, to) = match self.status {
            FileStatus::Added => ("/dev/null".to_owned(), format!("b/{}", self.path)),
            FileStatus::Removed => (format!("a/{old}"), "/dev/null".to_owned()),
            FileStatus::Modified | FileStatus::Renamed => (format!("a/{old}"), format!("b/{}", self.path)),
        };
        let mut patch = format!("diff --git a/{old} b/{}\n--- {from}\n+++ {to}\n", self.path);
        patch.push_str(hunks);
        if !patch.ends_with('\n') {
            patch.push('\n');
        }
        Some(patch)
    }
}

/// Lines added and removed in `hunks` (a file's patch, as [`ChangedFile::patch`]).
#[must_use]
pub fn count_lines(hunks: &str) -> (u32, u32) {
    hunks
        .lines()
        .filter(|line| !line.starts_with("+++") && !line.starts_with("---"))
        .fold((0, 0), |(added, removed), line| match line.as_bytes().first() {
            Some(b'+') => (added + 1, removed),
            Some(b'-') => (added, removed + 1),
            _ => (added, removed),
        })
}

/// Keeps the patches of `files` within [`MAX_PATCH`] each and [`MAX_PATCHES`] in all: a patch
/// larger than the first is dropped, and from the first that would pass the second, every one
/// after it (their files stay, their counts too).
pub fn bound_patches(files: &mut [ChangedFile]) {
    let mut kept = 0usize;
    let mut full = false;
    for file in files {
        let Some(len) = file.patch.as_ref().map(String::len) else {
            continue;
        };
        full = full || kept + len > MAX_PATCHES;
        if len > MAX_PATCH || full {
            file.patch = None;
        } else {
            kept += len;
        }
    }
}

/// A review thread: comments on lines of a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewThread {
    /// The source's id for it: what a reply names.
    pub id: String,
    /// The file.
    pub path: String,
    /// Which side of the diff its lines are on.
    pub side: Side,
    /// Its last (or only) line in the change as it is; `None` when the line is gone (outdated).
    pub line: Option<u32>,
    /// Its first line, when it spans several.
    pub start_line: Option<u32>,
    /// It was written on lines the change has changed since.
    pub outdated: bool,
    /// Someone marked it resolved.
    pub resolved: bool,
    /// Its comments, oldest first (untrusted).
    pub comments: Vec<Comment>,
}

/// A line comment the user is writing, kept here until the review is submitted (or discarded).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewDraft {
    /// Its id here.
    pub id: i64,
    /// The pull or merge request.
    pub item: ItemKey,
    /// The file.
    pub path: String,
    /// Which side of the diff.
    pub side: Side,
    /// First line, when it spans several.
    pub start_line: Option<u32>,
    /// Last (or only) line.
    pub line: u32,
    /// What the user wrote.
    pub body: String,
    /// When it was first written.
    pub created_at: Timestamp,
    /// When it was last changed.
    pub updated_at: Timestamp,
}

impl ReviewDraft {
    /// The line comment it becomes in a submitted review.
    #[must_use]
    pub fn line_comment(&self) -> crate::LineComment {
        crate::LineComment {
            path: self.path.clone(),
            side: self.side,
            start_line: self.start_line,
            line: self.line,
            body: self.body.clone(),
        }
    }
}

/// A line comment to keep as a draft: [`ReviewDraft`] before it has an id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewReviewDraft {
    /// The pull or merge request.
    pub item: ItemKey,
    /// The file.
    pub path: String,
    /// Which side of the diff.
    pub side: Side,
    /// First line, when it spans several.
    pub start_line: Option<u32>,
    /// Last (or only) line.
    pub line: u32,
    /// What the user wrote.
    pub body: String,
}

/// Whether `sha`, from a source or the user's pick, names a commit and nothing else: 7 to 64 hex
/// digits, so it can go into an endpoint's path.
#[must_use]
pub fn is_commit_id(sha: &str) -> bool {
    (7..=64).contains(&sha.len()) && sha.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(status: FileStatus, old_path: Option<&str>, patch: &str) -> ChangedFile {
        ChangedFile {
            path: "src/new.rs".into(),
            old_path: old_path.map(str::to_owned),
            status,
            added: 1,
            removed: 0,
            patch: Some(patch.into()),
        }
    }

    #[test]
    fn a_files_git_patch_has_the_header_a_diff_reads() {
        let modified = file(FileStatus::Modified, None, "@@ -1 +1,2 @@\n a\n+b");
        assert_eq!(
            modified.git_patch().unwrap(),
            "diff --git a/src/new.rs b/src/new.rs\n--- a/src/new.rs\n+++ b/src/new.rs\n@@ -1 +1,2 @@\n a\n+b\n"
        );
        let added = file(FileStatus::Added, None, "@@ -0,0 +1 @@\n+b\n");
        assert!(added.git_patch().unwrap().contains("--- /dev/null\n+++ b/src/new.rs\n"));
        let renamed = file(FileStatus::Renamed, Some("src/old.rs"), "@@ -1 +1 @@\n-a\n+b\n");
        assert!(
            renamed
                .git_patch()
                .unwrap()
                .starts_with("diff --git a/src/old.rs b/src/new.rs\n--- a/src/old.rs\n+++ b/src/new.rs\n")
        );
        let hidden = ChangedFile { patch: None, ..added };
        assert_eq!(hidden.git_patch(), None);
    }

    #[test]
    fn lines_are_counted_from_the_hunks() {
        assert_eq!(count_lines("@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n"), (2, 1));
        assert_eq!(count_lines(""), (0, 0));
    }

    #[test]
    fn a_patch_too_large_alone_or_past_the_total_is_dropped() {
        let sized = |len: usize| file(FileStatus::Modified, None, &"x".repeat(len));
        let fill = MAX_PATCHES / MAX_PATCH - 1;
        let mut files = vec![sized(10), sized(MAX_PATCH + 1)];
        files.extend((0..fill).map(|_| sized(MAX_PATCH)));
        files.extend([sized(MAX_PATCH), sized(1)]);
        bound_patches(&mut files);
        let kept: Vec<bool> = files.iter().map(|file| file.patch.is_some()).collect();
        let mut expected = vec![true, false];
        expected.extend((0..fill).map(|_| true));
        // Past the total: that one, and every one after, even a small one.
        expected.extend([false, false]);
        assert_eq!(kept, expected);
        assert!(files.iter().all(|file| file.added == 1), "the counts stay");
    }

    #[test]
    fn a_commit_id_is_hex_and_nothing_else() {
        assert!(is_commit_id("9513c4f"));
        assert!(is_commit_id(&"a".repeat(40)));
        for sha in ["", "abc", "9513c4g", "../main", "9513c4f/..", &"a".repeat(65)] {
            assert!(!is_commit_id(sha), "{sha}");
        }
    }

    #[test]
    fn a_short_sha_is_seven_characters() {
        let commit = ChangeCommit {
            sha: "9513c4f0000000".into(),
            title: String::new(),
            author: None,
            at: None,
        };
        assert_eq!(commit.short_sha(), "9513c4f");
    }

    #[test]
    fn a_range_reads_back_as_written() {
        let range = ChangeRange::Commits {
            first: "a".into(),
            last: "b".into(),
        };
        let json = serde_json::to_value(&range).unwrap();
        assert_eq!(json["range"], "commits");
        assert_eq!(serde_json::from_value::<ChangeRange>(json).unwrap(), range);
    }
}
