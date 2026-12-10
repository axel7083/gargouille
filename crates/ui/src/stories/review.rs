//! Mockups, round 8: code review (#289 section B), as chosen. A pull request's changes open in a
//! review tab of their own, wide and side by side: the files at its left (a list or a tree,
//! viewed ones folded), threads and your pending comments under their lines, the commits the
//! review covers picked in the head (all of them by default), "Finish review" opening its
//! popover (pending comments, summary, verdict), and the review's "⋯" menu after it. Real public
//! data: tokio-rs/tokio#8870, its diff, its commits, its one thread.

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div};

use super::Story;
use super::commit_picker::{commit_picker_labels, tokio_commits};
use super::fake::{column, tool};
use super::file_tree::file_tree_labels;
use super::finish_review::finish_review_labels;
use super::frame::{frame, panel};
use super::review_diff::{review_options_labels, tokio_diff, tokio_review_diff};
use super::tokio_8870::{HARNESS, tokio_files};
use crate::samples;
use crate::tokens::{ControlSize, Space, Width};
use crate::{
    CommitPicker, Document, DocumentHead, FileTree, FileTreeState, FinishReview, IconName, ItemMark, PendingComment,
    RelativeTime, ReviewOptions, SidePanel, Tab, TabBar, TabVariant, TextareaState, ThreadVisibility, Verdict,
    ViewSwitch,
};

const REFERENCE: &str = "tokio-rs/tokio#8870";
const TITLE: &str = "rt: handle panicking LocalSet waker in wake_by_val";

pub(super) fn stories() -> Vec<Story> {
    let story = |name, render| Story {
        component: "Mockup",
        name,
        size: super::frame::window_size(),
        render,
    };
    vec![
        story("review-tab", |window, cx| review_tab(false, window, cx)),
        story("review-commits", |window, cx| review_tab(true, window, cx)),
    ]
}

/// The open tabs: the pull request, its review (open), the issue it fixes.
fn tabs() -> TabBar {
    let pr = || ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB).into_any_element();
    let bar = TabBar::new("tabs").variant(TabVariant::Editor).label("Open items").tab(
        Tab::new(REFERENCE)
            .leading(move |_, _| pr())
            .on_close("Close tokio-rs/tokio#8870", |_, _, _| {}),
    );
    bar.tab(
        Tab::new("Review · tokio#8870")
            .icon(IconName::FileDiff)
            .on_close("Close the review", |_, _, _| {}),
    )
    .selected(1)
    .tab(
        Tab::new("tokio-rs/tokio#8866")
            .leading(|_, _| ItemMark::new(ItemType::Issue, ItemState::Closed, samples::GITHUB).into_any_element())
            .on_close("Close tokio-rs/tokio#8866", |_, _, _| {}),
    )
    .trailing(tool("new-tab", IconName::Plus, "New tab"))
}

/// The head: the tabs, where the pull request lives, and what follows.
fn head(trailing: Vec<AnyElement>) -> DocumentHead {
    let head = DocumentHead::new("head", tabs())
        .part(crate::SourceMark::new("ctx-mark", samples::GITHUB), "tokio-rs/tokio")
        .part(Icon::new(IconName::GitBranch), "fix-8866 → master");
    trailing.into_iter().fold(head, DocumentHead::trailing)
}

/// The review you are writing: its pending comment, a summary, your verdict.
fn finish(open: bool, window: &mut Window, cx: &mut App) -> FinishReview {
    let summary = window.use_keyed_state("review-summary", cx, |window, cx| {
        TextareaState::new(window, cx)
            .placeholder("Leave a summary (optional)")
            .rows(3)
    });
    FinishReview::new("finish", &summary, finish_review_labels())
        .pending([PendingComment::new(
            "harness.rs:87",
            "Could DropRef live beside RawTask, so that wake_by_ref can use the same guard?",
        )])
        .verdict(Verdict::Approve)
        .on_verdict(|_, _, _| {})
        .on_submit(|_, _, _| {})
        .on_discard(|_, _| {})
        .default_open(open)
}

/// B: a tab of its own, side by side, the files at its left (as a tree); Finish review opens
/// its popover, or the commit picker shows the commits the review covers.
fn review_tab(commits_open: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let state = tokio_diff("b-diff", window, cx);
    let diff = tokio_review_diff("b-changes", &state, true);
    let files = window.use_keyed_state("b-files", cx, |_, cx| {
        let mut files = FileTreeState::new(tokio_files(), cx);
        files.select(HARNESS, cx);
        files
    });
    let theme = cx.theme().clone();
    let commits = CommitPicker::new("commits", tokio_commits(), commit_picker_labels())
        .last_reviewed(2, "4 Dec")
        .on_change(|_, _, _| {})
        .default_open(commits_open);
    let mode = ViewSwitch::new("diff-mode", "Show the diff as")
        .view("Unified")
        .view("Split")
        .size(ControlSize::Sm)
        .selected(1);
    let center = Document::new("review-b", "Review")
        .wide(true)
        .head(head(vec![
            commits.into_any_element(),
            mode.into_any_element(),
            finish(!commits_open, window, cx).into_any_element(),
            ReviewOptions::new("options", review_options_labels())
                .threads(ThreadVisibility::All)
                .on_threads(|_, _, _| {})
                .into_any_element(),
        ]))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(
                    column()
                        .w(Width::Side)
                        .flex_shrink_0()
                        .p(Space::Md)
                        .border_r_1()
                        .border_color(theme.border)
                        .child(FileTree::new("files", &files, file_tree_labels()).flex_1()),
                )
                .child(div().flex_1().min_w_0().h_full().child(diff)),
        );
    frame("inbox", Some(inbox().into_any_element()), center, None).into_any_element()
}

/// The list at the left: your review requests, real tokio pull requests.
fn inbox() -> SidePanel {
    let rows: [(&'static str, &'static str, &'static str, &'static str); 4] = [
        (REFERENCE, TITLE, "Review requested", "7d"),
        (
            "tokio-rs/tokio#8819",
            "Ensure that `Waker::clone()` returns the same vtable as the original waker for `block_on` and `JoinSet`",
            "Review requested",
            "9d",
        ),
        (
            "tokio-rs/tokio#8753",
            "util: fix `spawn_pinned` source location for console",
            "Approved by ADD-SP",
            "2w",
        ),
        (
            "tokio-rs/tokio#8752",
            "rt: return error from build when worker threads cannot be spawned",
            "Changes requested",
            "2w",
        ),
    ];
    let list = rows.into_iter().enumerate().fold(
        column().p(Space::Xs),
        |list, (index, (reference, title, brief, time))| {
            list.child(
                crate::ItemRow::new(("row", index), ItemType::PullRequest, ItemState::Open, title)
                    .source(samples::GITHUB)
                    .reference(reference)
                    .brief(brief)
                    .time(RelativeTime::new(("row-time", index), time, "December 2026"))
                    .selected(index == 0),
            )
        },
    );
    SidePanel::new("inbox", "Inbox")
        .header(panel("inbox-header", "Inbox", Some(4), &[], false))
        .child(list)
}
