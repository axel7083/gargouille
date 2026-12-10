//! The commits a review covers, and a point picked among commits ("From: 9513c4f"), open at
//! their buttons. Real public data: the commits of tokio-rs/tokio#8870.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, rems, size};

use super::Story;
use crate::tokens::Space;
use crate::{Commit, CommitPicker, CommitPickerLabels, CommitSelection, PointPicker};

pub(super) fn stories() -> Vec<Story> {
    let story = |component, name, width: f32, height: f32, render| Story {
        component,
        name,
        size: size(rems(width), rems(height)),
        render,
    };
    vec![
        story("CommitPicker", "commit-picker", 40., 20., |window, cx| {
            commit_picker("cp-all", CommitSelection::All, window, cx)
        }),
        story("CommitPicker", "commit-picker-since", 40., 20., |window, cx| {
            commit_picker("cp-since", CommitSelection::SinceLastReview, window, cx)
        }),
        story("CommitPicker", "commit-picker-some", 40., 20., |window, cx| {
            commit_picker("cp-some", CommitSelection::Range { first: 1, last: 2 }, window, cx)
        }),
        story("PointPicker", "point-picker", 44., 14., point_picker),
    ]
}

/// The picker's words, in English.
pub(super) fn commit_picker_labels() -> CommitPickerLabels {
    CommitPickerLabels {
        all: "All commits".into(),
        since_last_review: "Since your last review".into(),
        choose: "Or choose".into(),
        new: "New".into(),
        menu: "Commits to review".into(),
        commits: Rc::new(|count| match count {
            1 => "1 commit".into(),
            count => format!("{count} commits").into(),
        }),
        some: Rc::new(|some, count| format!("{some} of {count} commits").into()),
        one: Rc::new(|sha| format!("Commit {sha}").into()),
    }
}

/// The pull request's commits, oldest first.
pub(super) fn tokio_commits() -> Vec<Commit> {
    vec![
        Commit::new(
            "9513c4f",
            "rt: release task reference if wake_by_val schedule panics",
            "2 Dec",
        ),
        Commit::new("6df8e9d", "rt: catch waker panics in LocalSet::schedule", "2 Dec"),
        Commit::new(
            "b755a7a",
            "rt: add test for panicking LocalSet waker in wake_by_val",
            "2 Dec",
        ),
        Commit::new("55c00d5", "rt: use task::catch_unwind in LocalSet::schedule", "4 Dec"),
    ]
}

/// A toolbar's end: what opens there stays in the window.
fn at_end(element: impl IntoElement) -> AnyElement {
    div().w_full().flex().justify_end().child(element).into_any_element()
}

fn commit_picker(id: &'static str, selection: CommitSelection, _: &mut Window, _: &mut App) -> AnyElement {
    at_end(
        CommitPicker::new(id, tokio_commits(), commit_picker_labels())
            .selection(selection)
            .last_reviewed(2, "4 Dec")
            .default_open(true),
    )
}

fn point_picker(_: &mut Window, _: &mut App) -> AnyElement {
    let commits = tokio_commits();
    let picker = |id: &'static str, label: &'static str, selected: usize| {
        commits
            .iter()
            .fold(PointPicker::new(id, label).selected(selected), |picker, commit| {
                picker.choice(commit.sha.clone(), Some(commit.title.clone()))
            })
    };
    div()
        .flex()
        .gap(Space::Sm)
        .child(picker("from", "From", 0).default_open(true))
        .child(picker("to", "To", 3))
        .into_any_element()
}
