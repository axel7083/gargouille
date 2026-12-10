//! The changed files of a review: a tree or a list, folded, many, narrow, empty. Real public
//! data: tokio-rs/tokio#8870, and this project's own history as a change of hundreds of files.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, rems, size};

use super::Story;
use super::tokio_8870::{HARNESS, tokio_files};
use crate::{ChangedFile, FileTree, FileTreeLabels, FileTreeMode, FileTreeState};

/// This project from its first commit to the one these stories were written on, as
/// `git diff --numstat`: 802 files.
const HISTORY: &str = include_str!("data/gargouille-history.numstat");

pub(super) fn stories() -> Vec<Story> {
    let story = |name, width: f32, height: f32, render| Story {
        component: "FileTree",
        name,
        size: size(rems(width), rems(height)),
        render,
    };
    vec![
        story("file-tree", 24., 18., |window, cx| {
            file_tree("ft-tree", FileTreeMode::Tree, false, window, cx)
        }),
        story("file-tree-list", 24., 18., |window, cx| {
            file_tree("ft-list", FileTreeMode::List, false, window, cx)
        }),
        story("file-tree-collapsed", 24., 18., |window, cx| {
            file_tree("ft-collapsed", FileTreeMode::Tree, true, window, cx)
        }),
        story("file-tree-many", 24., 40., file_tree_many),
        story("file-tree-narrow", 16., 18., file_tree_narrow),
        story("file-tree-empty", 24., 14., file_tree_empty),
    ]
}

/// The tree's words, in English.
pub(super) fn file_tree_labels() -> FileTreeLabels {
    FileTreeLabels {
        title: "Files".into(),
        show_as: "Show the files as".into(),
        list: "List".into(),
        tree: "Tree".into(),
        collapse_all: "Collapse all".into(),
        expand_all: "Expand all".into(),
        progress: "Files viewed".into(),
        empty: "No changed files".into(),
        empty_description: "This change touches no file.".into(),
        file_viewed: "viewed".into(),
        viewed: Rc::new(|viewed, count| format!("{viewed} of {count} viewed").into()),
        comments: Rc::new(|count| match count {
            1 => "1 comment".into(),
            count => format!("{count} comments").into(),
        }),
        mark_viewed: Rc::new(|path| format!("Viewed {path}").into()),
    }
}

fn file_tree(key: &'static str, mode: FileTreeMode, collapsed: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state(key, cx, move |_, cx| {
        let mut state = FileTreeState::new(tokio_files(), cx).with_mode(mode);
        state.select(HARNESS, cx);
        if collapsed {
            state.set_open("tokio/src/runtime/task", false, cx);
            state.set_open("tokio/tests", false, cx);
        }
        state
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(FileTree::new(key, &state, file_tree_labels()).flex_1())
        .into_any_element()
}

/// This project's history as one change: hundreds of files, folders deep, binary images.
fn history() -> Vec<ChangedFile> {
    HISTORY
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (added, removed, path) = (parts.next()?, parts.next()?, parts.next()?);
            Some(ChangedFile::new(
                path.to_owned(),
                added.parse().unwrap_or(0),
                removed.parse().unwrap_or(0),
            ))
        })
        .enumerate()
        .map(|(at, file)| file.viewed(at % 3 == 0))
        .collect()
}

fn file_tree_many(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("ft-many", cx, |_, cx| {
        let mut state = FileTreeState::new(history(), cx);
        state.select("crates/ui/src/display/diff.rs", cx);
        state
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(
            FileTree::new(
                "ft-many",
                &state,
                FileTreeLabels {
                    title: "Changes".into(),
                    ..file_tree_labels()
                },
            )
            .flex_1(),
        )
        .into_any_element()
}

fn file_tree_narrow(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("ft-narrow", cx, |_, cx| {
        FileTreeState::new(tokio_files(), cx).with_mode(FileTreeMode::List)
    });
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(FileTree::new("ft-narrow", &state, file_tree_labels()).flex_1())
        .into_any_element()
}

fn file_tree_empty(window: &mut Window, cx: &mut App) -> AnyElement {
    let state = window.use_keyed_state("ft-empty", cx, |_, cx| FileTreeState::new([], cx));
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(FileTree::new("ft-empty", &state, file_tree_labels()).flex_1())
        .into_any_element()
}
