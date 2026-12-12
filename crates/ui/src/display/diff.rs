//! Changes to files: what a change counts, and the change itself.

use gpui_kit::assets::IconName;
use gpui_kit::component::diff::{Diff as KitDiff, DiffFile, DiffMode, DiffState};
use gpui_kit::component::{ActiveTheme as _, Icon, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, Pixels, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};
use similar::{ChangeTag, TextDiff};

use crate::Label;
use crate::keyboard;
use crate::tokens::{Radius, Space, Typography, TypographyExt as _};

/// The most lines a [`Diff`] shows before it scrolls.
const MAX_LINES: u16 = 16;

/// A change of a file: its lines added and removed, and its patch, from one diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Lines added.
    pub added: usize,
    /// Lines removed.
    pub removed: usize,
    /// Its unified patch, as `git diff` writes it: what a [`Diff`] shows.
    pub patch: String,
}

/// The change of `path` from `old` to `new`, diffed once for its counts and its patch.
#[must_use]
pub fn change(path: &str, old: &str, new: &str) -> Change {
    let diff = TextDiff::from_lines(old, new);
    let (added, removed) = counts(&diff);
    // An absolute path (`/project/README.md`, as agents give them) without a doubled slash.
    let path = path.trim_start_matches('/');
    let unified = format!(
        "diff --git a/{path} b/{path}\n{}",
        diff.unified_diff()
            .context_radius(3)
            .header(&format!("a/{path}"), &format!("b/{path}"))
    );
    Change {
        added,
        removed,
        patch: unified,
    }
}

/// The unified patch of `path` from `old` to `new`: [`change`]'s, when only the patch is needed.
#[must_use]
pub fn unified_patch(path: &str, old: &str, new: &str) -> String {
    change(path, old, new).patch
}

/// Lines added and removed from `old` to `new`, as a diff counts them.
#[must_use]
pub fn line_changes(old: &str, new: &str) -> (usize, usize) {
    counts(&TextDiff::from_lines(old, new))
}

fn counts<'text>(diff: &TextDiff<'text, 'text, str>) -> (usize, usize) {
    diff.iter_all_changes()
        .fold((0, 0), |(added, removed), change| match change.tag() {
            ChangeTag::Insert => (added + 1, removed),
            ChangeTag::Delete => (added, removed + 1),
            ChangeTag::Equal => (added, removed),
        })
}

/// The files of `patch`, as gpui-kit's diff reads them.
///
/// The kit refuses a whole patch when one hunk's header counts more or fewer lines than the hunk
/// has (a patch cut at a size limit, or written by hand), and a diff of no file is blank: its
/// frame without a line (#380). Such a patch is read again with each hunk's header counted from
/// its lines. Each file is highlighted as its path says ([`language`](super::language::language)),
/// where gpui-kit's own guess misses it.
pub(crate) fn parse(patch: &str) -> Vec<DiffFile> {
    DiffFile::parse(patch)
        .or_else(|_| DiffFile::parse(&recounted(patch)))
        .unwrap_or_default()
        .into_iter()
        .map(|file| match guessed(&file) {
            Some(language) => file.with_language(language),
            None => file,
        })
        .collect()
}

/// The language `file` is highlighted as on both sides, when its path says one gpui-kit misses
/// and its old path, renamed, says the same: the language given is one for both sides, while
/// gpui-kit guesses each side from its own path, so a file renamed between formats is left to
/// it (#665).
fn guessed(file: &DiffFile) -> Option<&'static str> {
    let new = super::language::language(file.path())?;
    let old = file.original_path().filter(|old| *old != file.path());
    old.is_none_or(|old| super::language::language(old) == Some(new))
        .then_some(new)
}

/// `patch` with each hunk's header counting the lines the hunk has: a hunk is its header's
/// lines up to one that is not a hunk's (another header, a file's).
fn recounted(patch: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    // The hunk being read: its header's place in `out`, and its lines before and after.
    let mut hunk: Option<(usize, usize, usize)> = None;
    let close = |out: &mut Vec<String>, hunk: &mut Option<(usize, usize, usize)>| {
        if let Some((at, mut old, mut new)) = hunk.take() {
            // Empty lines at its end are what the patch ends with, not empty context lines.
            while out.len() > at + 1 && out.last().is_some_and(String::is_empty) {
                out.pop();
                (old, new) = (old - 1, new - 1);
            }
            out[at] = recount(&out[at], old, new);
        }
    };
    for line in patch.lines() {
        if let Some((_, old, new)) = hunk.as_mut() {
            match line.as_bytes().first() {
                None | Some(b' ') => {
                    *old += 1;
                    *new += 1;
                    out.push(line.to_owned());
                    continue;
                }
                Some(b'-') => {
                    *old += 1;
                    out.push(line.to_owned());
                    continue;
                }
                Some(b'+') => {
                    *new += 1;
                    out.push(line.to_owned());
                    continue;
                }
                Some(b'\\') => {
                    out.push(line.to_owned());
                    continue;
                }
                _ => close(&mut out, &mut hunk),
            }
        }
        if line.starts_with("@@ ") {
            hunk = Some((out.len(), 0, 0));
        }
        out.push(line.to_owned());
    }
    close(&mut out, &mut hunk);
    out.join("\n") + "\n"
}

/// The hunk header `header` counting `old` and `new` lines, from where it says.
fn recount(header: &str, old: usize, new: usize) -> String {
    let start = |side: &str| side.split_once(',').map_or(side, |(start, _)| start).to_owned();
    let mut parts = header.splitn(4, ' ');
    let (Some("@@"), Some(from), Some(to)) = (parts.next(), parts.next(), parts.next()) else {
        return header.to_owned();
    };
    let rest = parts.next().unwrap_or("@@");
    let (Some(from), Some(to)) = (from.strip_prefix('-'), to.strip_prefix('+')) else {
        return header.to_owned();
    };
    format!("@@ -{},{old} +{},{new} {rest}", start(from), start(to))
}

/// How many rows the change of `patch` takes in a [`Diff`]: its file's bar, then a row per
/// hunk header and per line, or side by side a row per pair of removed and added lines.
#[must_use]
pub fn patch_rows(patch: &str, split: bool) -> usize {
    let (mut rows, mut removed, mut added) = (0, 0, 0);
    let flush = |rows: &mut usize, removed: &mut usize, added: &mut usize| {
        *rows += if split {
            (*removed).max(*added)
        } else {
            *removed + *added
        };
        (*removed, *added) = (0, 0);
    };
    // A file's header lines come before its first hunk; after it, `--- x` is a removed line.
    let mut header = false;
    for line in patch.lines() {
        if line.starts_with("diff --git") {
            header = true;
            continue;
        }
        if line.starts_with("@@") {
            header = false;
        }
        if header {
            continue;
        }
        match line.chars().next() {
            Some('-') => removed += 1,
            Some('+') => added += 1,
            _ => {
                flush(&mut rows, &mut removed, &mut added);
                rows += 1;
            }
        }
    }
    flush(&mut rows, &mut removed, &mut added);
    // The file's bar takes about two rows.
    rows + 2
}

/// A change to files, line by line: the lines removed and added, with some around them; one
/// column, or the old and the new side by side. Scrolls past a few lines.
///
/// gpui-kit's diff, in the app's tokens. Its patch comes from [`unified_patch`].
#[derive(IntoElement)]
pub struct Diff {
    id: ElementId,
    state: Entity<DiffState>,
    split: bool,
    lines: u16,
    style: StyleRefinement,
}

impl Diff {
    /// The change `state` holds.
    pub fn new(id: impl Into<ElementId>, state: &Entity<DiffState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            split: false,
            lines: MAX_LINES,
            style: StyleRefinement::default(),
        }
    }

    /// The old and the new side by side, instead of one column.
    #[must_use]
    pub fn split(mut self, split: bool) -> Self {
        self.split = split;
        self
    }

    /// How many rows it shows before it scrolls: [`patch_rows`] of its patch, up to 16.
    #[must_use]
    pub fn lines(mut self, lines: usize) -> Self {
        self.lines = u16::try_from(lines).unwrap_or(MAX_LINES).clamp(1, MAX_LINES);
        self
    }

    /// The state of a change from its patch, made by its owner.
    pub fn state(patch: &str, cx: &mut App) -> Entity<DiffState> {
        let files = parse(patch);
        cx.new(|cx| DiffState::new(files, cx))
    }
}

impl Styled for Diff {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The height of a row of gpui-kit's diff: its monospace size at the window's rem, times 1.6.
fn row_height(window: &Window, cx: &App) -> Pixels {
    window.rem_size() * (f32::from(cx.theme().mono_font_size) / 16.) * 1.6
}

impl RenderOnce for Diff {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mode = if self.split { DiffMode::Split } else { DiffMode::Unified };
        if self.state.read(cx).mode() != mode {
            self.state.update(cx, |state, cx| state.set_mode(mode, cx));
        }
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .h(row_height(window, cx) * f32::from(self.lines))
            .rounded(Radius::Md.get(cx))
            .overflow_hidden()
            .border_1()
            .border_color(cx.theme().border)
            .child(KitDiff::new(&self.state).typography(Typography::Mono))
            .refine_style(&self.style)
    }
}

impl std::fmt::Debug for Diff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Diff").field("id", &self.id).finish_non_exhaustive()
    }
}

/// A file a change touches, and how much: its name, lines added and removed. Given its patch,
/// a click (or Enter) shows the change under it.
#[derive(Debug, IntoElement)]
pub struct DiffStat {
    id: ElementId,
    file: SharedString,
    added: usize,
    removed: usize,
    patch: Option<SharedString>,
    default_open: bool,
    style: StyleRefinement,
}

impl DiffStat {
    /// The change of `file` from `old` to `new`, counted now.
    pub fn new(id: impl Into<ElementId>, file: impl Into<SharedString>, old: &str, new: &str) -> Self {
        let (added, removed) = line_changes(old, new);
        Self::counted(id, file, added, removed)
    }

    /// A change of `file` already counted: `added` and `removed` lines.
    pub fn counted(id: impl Into<ElementId>, file: impl Into<SharedString>, added: usize, removed: usize) -> Self {
        Self {
            id: id.into(),
            file: file.into(),
            added,
            removed,
            patch: None,
            default_open: false,
            style: StyleRefinement::default(),
        }
    }

    /// Shows the change when first drawn; a click folds it.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// The change itself, from [`unified_patch`]: a click shows it.
    #[must_use]
    pub fn patch(mut self, patch: impl Into<SharedString>) -> Self {
        self.patch = Some(patch.into());
        self
    }
}

impl Styled for DiffStat {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for DiffStat {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, success, danger, hover) = (theme.muted_foreground, theme.success, theme.danger, theme.list_hover);
        let open = self.patch.as_ref().map(|_| {
            let default = self.default_open;
            window.use_keyed_state((self.id.clone(), "open"), cx, move |_, _| default)
        });
        let is_open = open.as_ref().is_some_and(|open| *open.read(cx));
        let row_id = ElementId::from((self.id.clone(), "row"));
        let row = div()
            .id(row_id.clone())
            .test_support()
            .role(if open.is_some() { Role::Button } else { Role::Group })
            .aria_label(format!("{} +{} −{}", self.file, self.added, self.removed))
            .when(open.is_some(), |row| row.aria_expanded(is_open))
            .flex()
            .items_center()
            .gap(Space::Sm)
            .px(Space::Xxs)
            .rounded(Radius::Sm.get(cx))
            .child(Icon::new(IconName::File).text_color(muted))
            .child(
                Label::new(self.file)
                    .id((self.id.clone(), "file"))
                    .typography(Typography::Sm),
            )
            .child(
                Label::new(format!("+{}", self.added))
                    .id((self.id.clone(), "added"))
                    .typography(Typography::Sm)
                    .text_color(success),
            )
            .child(
                Label::new(format!("−{}", self.removed))
                    .id((self.id.clone(), "removed"))
                    .typography(Typography::Sm)
                    .text_color(danger),
            )
            .when_some(open.clone(), |row, open| {
                // A disclosure: a click, a tab stop, Enter or Space shows or hides the change.
                keyboard::disclosure(row, &open, &row_id, window, cx)
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .child(
                        Icon::new(if is_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .text_color(muted),
                    )
            });
        let diff = self.patch.filter(|_| is_open).map(|patch| {
            let lines = patch_rows(&patch, false);
            let parsed = patch.clone();
            let state = window.use_keyed_state((self.id.clone(), "diff"), cx, move |_, cx| {
                DiffState::new(parse(&parsed), cx)
            });
            // A change revised while shown (the agent updated its tool call) is parsed again.
            let shown = window.use_keyed_state((self.id.clone(), "shown"), cx, {
                let patch = patch.clone();
                move |_, _| patch
            });
            if *shown.read(cx) != patch {
                let files = parse(&patch);
                state.update(cx, |state, cx| state.set_files(files, cx));
                shown.update(cx, |shown, _| *shown = patch);
            }
            Diff::new((self.id.clone(), "diff"), &state).lines(lines)
        });
        div()
            .id(self.id)
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .child(row)
            .children(diff)
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_counts_the_lines_a_diff_does() {
        assert_eq!(line_changes("a\nb\nc\n", "a\nB\nc\nd\n"), (2, 1));
        assert_eq!(line_changes("", "new\nfile\n"), (2, 0));
        assert_eq!(line_changes("same\n", "same\n"), (0, 0));
        // A moved line is removed where it was and added where it goes.
        assert_eq!(line_changes("a\nb\n", "b\na\n"), (1, 1));
    }

    #[test]
    fn a_patch_takes_a_row_per_line_or_per_pair_side_by_side() {
        let patch = unified_patch("lib.rs", "a\nb\nc\n", "a\nB\nC\nD\nc\n");
        // The hunk header, `a`, `b` removed and 3 added (3 rows side by side), `c`; the bar.
        assert_eq!(patch_rows(&patch, false), 1 + 1 + 4 + 1 + 2);
        assert_eq!(patch_rows(&patch, true), 1 + 1 + 3 + 1 + 2);
    }

    #[test]
    fn an_absolute_path_has_one_slash_and_a_removed_sql_comment_is_a_row() {
        let change = change("/project/schema.sql", "-- old\nselect 1;\n", "select 1;\n");
        assert!(
            change
                .patch
                .starts_with("diff --git a/project/schema.sql b/project/schema.sql\n")
        );
        assert_eq!((change.added, change.removed), (0, 1));
        // The removed `-- old` line is a row, not a header.
        assert_eq!(patch_rows(&change.patch, false), 1 + 1 + 1 + 2);
    }

    /// tokio-rs/tokio#8870's `mod.rs`: one hunk, 6 lines before and 7 after.
    const MOD: &str = "diff --git a/tokio/src/runtime/task/mod.rs b/tokio/src/runtime/task/mod.rs\n\
        --- a/tokio/src/runtime/task/mod.rs\n+++ b/tokio/src/runtime/task/mod.rs\n\
        @@ -186,6 +186,7 @@ mod error;\n pub use self::error::JoinError;\n \n mod harness;\n\
        +pub(crate) use self::harness::catch_unwind;\n use self::harness::Harness;\n \n mod id;\n";

    #[test]
    fn a_whole_patch_parses_as_the_kit_parses_it() {
        let files = parse(MOD);
        assert_eq!(files.len(), 1);
        assert_eq!((files[0].additions(), files[0].deletions()), (1, 0));
        assert!(DiffFile::parse(MOD).is_ok());
    }

    #[test]
    fn a_patch_cut_short_shows_the_lines_it_has() {
        // Cut after the line added: its hunk says 7 lines, 4 are there.
        let cut = MOD.split_inclusive('\n').take(8).collect::<String>();
        assert!(DiffFile::parse(&cut).is_err(), "the kit refuses it whole");
        let files = parse(&cut);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path().as_ref(), "tokio/src/runtime/task/mod.rs");
        assert_eq!((files[0].additions(), files[0].deletions()), (1, 0));
    }

    #[test]
    fn a_hunk_counted_wrong_shows_its_lines() {
        // Its header says one line less on each side than the hunk has, then the next file.
        let wrong = MOD.replace("@@ -186,6 +186,7 @@", "@@ -186,5 +186,6 @@") + &unified_patch("lib.rs", "a\n", "b\n");
        assert!(DiffFile::parse(&wrong).is_err(), "the kit refuses it whole");
        let files = parse(&wrong);
        assert_eq!(files.len(), 2);
        assert_eq!((files[0].additions(), files[0].deletions()), (1, 0));
        assert_eq!((files[1].additions(), files[1].deletions()), (1, 1));
    }

    #[test]
    fn a_patch_is_a_git_diff_of_the_file() {
        let patch = unified_patch(
            "src/reader.rs",
            "fn read() {\n    fetch()\n}\n",
            "fn read() {\n    cache.get_or(fetch)\n}\n",
        );
        assert!(
            patch.starts_with("diff --git a/src/reader.rs b/src/reader.rs\n--- a/src/reader.rs\n+++ b/src/reader.rs\n")
        );
        assert!(patch.contains("-    fetch()\n+    cache.get_or(fetch)\n"));
        assert_eq!(DiffFile::parse(&patch).map(|files| files.len()).ok(), Some(1));
    }
}
