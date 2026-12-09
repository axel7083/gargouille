//! Mockups, round 8: code review (#289 section B), as chosen. A pull request's changes open in a
//! review tab of their own, wide and side by side: the files at its left (a list or a tree,
//! viewed ones folded), threads and your pending comments under their lines, the commits the
//! review covers picked in the head (all of them by default), and "Finish review" opening its
//! popover (pending comments, summary, verdict). Real public data: tokio-rs/tokio#8870, its
//! diff, its commits, its one thread.

#![expect(
    clippy::disallowed_methods,
    reason = "a story's canvas is a fixed size, not part of the interface"
)]

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::diff::{
    Diff as KitDiff, DiffAnnotation, DiffFile, DiffHoverHighlight, DiffLinePosition, DiffMode, DiffSide, DiffState,
};
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Entity, FontWeight, SharedString, Stateful, Window, div, px};

use super::Story;
use super::fake::{column, tool};
use super::frame::{frame, panel};
use super::panel::line;
use crate::samples;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};
use crate::{
    Button, ButtonVariant, Checkbox, Comment, Document, DocumentHead, ItemMark, Label, Markdown, Progress, RadioGroup,
    RelativeTime, SidePanel, Tab, TabBar, TabVariant, Tag, TagVariant, Textarea, TextareaState,
};

/// A part of `id`.
fn sub(id: &'static str, part: &'static str) -> ElementId {
    (ElementId::from(id), part).into()
}

const PATCH: &str = include_str!("data/tokio-8870.patch");
const HARNESS: &str = "tokio/src/runtime/task/harness.rs";
const MOD: &str = "tokio/src/runtime/task/mod.rs";
const LOCAL: &str = "tokio/src/task/local.rs";
const TEST: &str = "tokio/tests/task_local_set.rs";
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

/// The open tabs: the pull request first.
fn tabs(review_tab: bool) -> TabBar {
    let pr = || ItemMark::new(ItemType::PullRequest, ItemState::Open, samples::GITHUB).into_any_element();
    let bar = TabBar::new("tabs").variant(TabVariant::Editor).tab(
        Tab::new(REFERENCE)
            .leading(move |_, _| pr())
            .on_close("Close tokio-rs/tokio#8870", |_, _, _| {}),
    );
    let bar = if review_tab {
        bar.tab(
            Tab::new("Review · tokio#8870")
                .icon(IconName::FileDiff)
                .on_close("Close the review", |_, _, _| {}),
        )
        .selected(1)
    } else {
        bar.selected(0)
    };
    bar.tab(
        Tab::new("tokio-rs/tokio#8866")
            .leading(|_, _| ItemMark::new(ItemType::Issue, ItemState::Closed, samples::GITHUB).into_any_element())
            .on_close("Close tokio-rs/tokio#8866", |_, _, _| {}),
    )
    .trailing(tool("new-tab", IconName::Plus, "New tab"))
}

/// The head: the tabs, where the pull request lives, and what follows.
fn head(review_tab: bool, trailing: Vec<AnyElement>) -> DocumentHead {
    let head = DocumentHead::new("head", tabs(review_tab))
        .part(crate::SourceMark::new("ctx-mark", samples::GITHUB), "tokio-rs/tokio")
        .part(Icon::new(IconName::GitBranch), "fix-8866 → master");
    trailing.into_iter().fold(head, DocumentHead::trailing)
}

/// The diff's state: the pull request's four files, parsed once.
fn diff_state(key: &'static str, mode: DiffMode, window: &mut Window, cx: &mut App) -> Entity<DiffState> {
    window.use_keyed_state(key, cx, move |_, cx| {
        let mut state = DiffState::new(DiffFile::parse(PATCH).unwrap_or_default(), cx).with_mode(mode);
        // Viewed, so folded, as a forge folds a file marked viewed.
        state.set_file_collapsed(MOD, true, cx);
        state
    })
}

/// A thread on a line: its comments, then Reply and Resolve.
fn thread(id: &'static str, cx: &App) -> Stateful<Div> {
    let surfaces = cx.surfaces();
    div()
        .id(id)
        .mx(Space::Md)
        .my(Space::Sm)
        .p(Space::Md)
        .flex()
        .flex_col()
        .gap(Space::Md)
        .rounded(Radius::Lg.get(cx))
        .border_1()
        .border_color(cx.theme().border)
        .bg(surfaces.island)
        .font_family(cx.theme().font_family.clone())
        .child(
            Comment::new(sub(id, "add-sp"), "ADD-SP")
                .size(ControlSize::Sm)
                .role("Member")
                .time(RelativeTime::new(sub(id, "t1"), "6d", "3 December 2026, 13:05"))
                .body(Markdown::new(
                    sub(id, "b1"),
                    "Since this change discards the panic, this future will hang forever silently until a \
                     manually poll.\n\nShall we re-throw this panic after the `drop_reference()`?",
                )),
        )
        .child(
            Comment::new(sub(id, "darksonn"), "Darksonn")
                .size(ControlSize::Sm)
                .role("Author")
                .time(RelativeTime::new(sub(id, "t2"), "6d", "3 December 2026, 15:49"))
                .body(Markdown::new(
                    sub(id, "b2"),
                    "I'm not sure how that would help.\n\nWe called wake on the waker as we needed to. That \
                     it's broken is the person who wants the wakeup's problem.",
                )),
        )
        .child(Label::secondary("3 more replies").id(sub(id, "more")))
        .child(
            line()
                .gap_x(Space::Sm)
                .child(Button::new(sub(id, "reply"), "Reply").size(ControlSize::Sm))
                .child(
                    Button::new(sub(id, "resolve"), "Resolve")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                ),
        )
}

/// Your comment, not sent yet: part of the review you are writing.
fn pending(id: &'static str, cx: &App) -> Stateful<Div> {
    div()
        .id(id)
        .mx(Space::Md)
        .my(Space::Sm)
        .p(Space::Md)
        .flex()
        .flex_col()
        .gap(Space::Sm)
        .rounded(Radius::Lg.get(cx))
        .border_1()
        .border_color(cx.theme().warning)
        .bg(cx.surfaces().island)
        .font_family(cx.theme().font_family.clone())
        .child(
            Comment::new(sub(id, "you"), "You")
                .size(ControlSize::Sm)
                .role("Pending")
                .body(Markdown::new(
                    sub(id, "body"),
                    "Could `DropRef` live beside `RawTask`, so that `wake_by_ref` can use the same guard?",
                )),
        )
        .child(
            line()
                .gap_x(Space::Sm)
                .child(
                    Button::new(sub(id, "edit"), "Edit")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                )
                .child(
                    Button::new(sub(id, "delete"), "Delete")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                ),
        )
}

/// The changes, threads under their lines.
fn changes(key: &'static str, mode: DiffMode, window: &mut Window, cx: &mut App) -> KitDiff {
    let state = diff_state(key, mode, window, cx);
    KitDiff::new(&state)
        .typography(Typography::Mono)
        .hover_highlight(DiffHoverHighlight::Both)
        .annotations([
            DiffAnnotation::line("pending", DiffLinePosition::new(HARNESS, DiffSide::Modified, 87)),
            DiffAnnotation::line("thread", DiffLinePosition::new(LOCAL, DiffSide::Modified, 1113)),
        ])
        .render_annotation(|annotation, _, cx| {
            if annotation.id() == &gpui_kit::ElementId::from("pending") {
                pending("pending-comment", cx).into_any_element()
            } else {
                thread("thread-1113", cx).into_any_element()
            }
        })
        .header_suffix(|file, _, _| {
            let path = file.path().clone();
            let viewed = path.as_ref() == MOD;
            Checkbox::new(SharedString::from(format!("viewed-{path}")), "Viewed")
                .size(ControlSize::Sm)
                .checked(viewed)
        })
        .on_add_annotation(|_, _, _| {})
}

/// A file of the list: viewed or not, its comments, its counts.
#[expect(clippy::too_many_arguments, reason = "a mockup's row of literal data")]
fn file_row(
    id: &'static str,
    path: &'static str,
    added: usize,
    removed: usize,
    comments: usize,
    viewed: bool,
    selected: bool,
    tree: bool,
    cx: &App,
) -> Stateful<Div> {
    let theme = cx.theme();
    let name = path.rsplit('/').next().unwrap_or(path);
    let dir = path.strip_suffix(name).unwrap_or("");
    line()
        .id(id)
        .gap_x(Space::Sm)
        .px(Space::Sm)
        .py(Space::Xxs)
        .rounded(Radius::Md.get(cx))
        .when(selected, |row| row.bg(theme.list_active))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(
                    Checkbox::new(sub(id, "viewed"), name)
                        .size(ControlSize::Sm)
                        .checked(viewed),
                )
                .when(!tree, |row| {
                    row.child(
                        Label::new(dir.trim_end_matches('/'))
                            .id(sub(id, "dir"))
                            .typography(Typography::Xs)
                            .muted(true)
                            .truncate(),
                    )
                }),
        )
        .when(comments > 0, |row| {
            row.child(
                line()
                    .gap_x(Space::Xxs)
                    .child(
                        Icon::new(IconName::MessageSquare)
                            .size(px(12.))
                            .text_color(theme.muted_foreground),
                    )
                    .child(
                        Label::new(comments.to_string())
                            .id(sub(id, "comments"))
                            .typography(Typography::Xs)
                            .muted(true),
                    ),
            )
        })
        .child(
            Label::new(format!("+{added}"))
                .id(sub(id, "add"))
                .typography(Typography::Xs)
                .text_color(theme.success),
        )
        .child(
            Label::new(format!("−{removed}"))
                .id(sub(id, "rm"))
                .typography(Typography::Xs)
                .text_color(theme.danger),
        )
}

/// A folder of the tree: its path, folded single-child folders joined ("src/runtime/task").
fn folder(id: &'static str, path: &'static str, depth: f32, cx: &App) -> Stateful<Div> {
    line()
        .id(id)
        .gap_x(Space::Xs)
        .pl(gpui_kit::rems(0.5 + depth))
        .py(Space::Xxs)
        .child(
            Icon::new(IconName::ChevronDown)
                .size(px(12.))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            Icon::new(IconName::Folder)
                .size(px(14.))
                .text_color(cx.theme().muted_foreground),
        )
        .child(Label::new(path).id(sub(id, "name")).typography(Typography::Sm))
}

/// The pull request's four files, with what you have seen of them: as a list, or as a tree.
fn files(tree: bool, cx: &App) -> Div {
    let indent = |row: Stateful<Div>, depth: f32| row.pl(gpui_kit::rems(0.5 + depth));
    let rows = if tree {
        column()
            .pt(Space::Xs)
            .child(folder("d-tokio", "tokio", 0., cx))
            .child(folder("d-task", "src/runtime/task", 1., cx))
            .child(indent(
                file_row("f-harness", HARNESS, 10, 6, 1, false, true, true, cx),
                2.,
            ))
            .child(indent(file_row("f-mod", MOD, 1, 0, 0, true, false, true, cx), 2.))
            .child(folder("d-local", "src/task", 1., cx))
            .child(indent(file_row("f-local", LOCAL, 8, 3, 5, false, false, true, cx), 2.))
            .child(folder("d-tests", "tests", 1., cx))
            .child(indent(file_row("f-test", TEST, 47, 0, 0, false, false, true, cx), 2.))
    } else {
        column()
            .pt(Space::Xs)
            .child(file_row("f-harness", HARNESS, 10, 6, 1, false, true, false, cx))
            .child(file_row("f-mod", MOD, 1, 0, 0, true, false, false, cx))
            .child(file_row("f-local", LOCAL, 8, 3, 5, false, false, false, cx))
            .child(file_row("f-test", TEST, 47, 0, 0, false, false, false, cx))
    };
    column()
        .gap(Space::Xs)
        .child(
            line()
                .child(
                    Label::new("Files")
                        .id("files-title")
                        .font_weight(FontWeight::MEDIUM)
                        .flex_1(),
                )
                .child(Label::secondary("1 of 4 viewed").id("files-viewed"))
                .when(tree, |line| {
                    line.child(
                        TabBar::new("files-as")
                            .variant(TabVariant::Segmented)
                            .tab(Tab::new("List").icon(IconName::List))
                            .tab(Tab::new("Tree").icon(IconName::FolderTree))
                            .selected(1),
                    )
                })
                .child(tool("files-collapse", IconName::ChevronsDownUp, "Collapse all")),
        )
        .child(Progress::new("files-progress", "Files viewed").value(25.))
        .child(rows)
}

/// The review you are writing: its pending comments, a summary, your verdict.
fn your_review(window: &mut Window, cx: &mut App, with_list: bool) -> Div {
    let summary = window.use_keyed_state("review-summary", cx, |window, cx| {
        TextareaState::new(window, cx)
            .placeholder("Leave a summary (optional)")
            .rows(3)
    });
    column()
        .gap(Space::Sm)
        .child(
            line()
                .child(
                    Label::new("Your review")
                        .id("review-title")
                        .font_weight(FontWeight::MEDIUM)
                        .flex_1(),
                )
                .child(
                    Tag::new("review-pending", "1 pending")
                        .variant(TagVariant::Warning)
                        .size(ControlSize::Sm),
                ),
        )
        .when(with_list, |review| {
            review.child(
                column().gap(Space::Xxs).child(
                    line()
                        .gap_x(Space::Xs)
                        .child(Icon::new(IconName::MessageSquare).size(px(12.)))
                        .child(
                            Label::new("harness.rs:87")
                                .id("pending-at")
                                .typography(Typography::Mono),
                        )
                        .child(
                            Label::secondary("Could DropRef live beside RawTask…")
                                .id("pending-text")
                                .truncate(),
                        ),
                ),
            )
        })
        .child(Textarea::new("review-summary-box", &summary, "Summary"))
        .child(
            RadioGroup::new("review-verdict", "Verdict")
                .option("Comment")
                .option("Approve")
                .option("Request changes")
                .selected(Some(1)),
        )
        .child(
            line()
                .gap_x(Space::Sm)
                .child(
                    Button::new("review-submit", "Submit review")
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Sm),
                )
                .child(
                    Button::new("review-discard", "Discard")
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                ),
        )
}

/// The commits the review covers: all of them, those since your last review, or some.
fn commits_menu(cx: &App) -> Stateful<Div> {
    let theme = cx.theme();
    let commit = |id: &'static str, sha: &'static str, title: &'static str, when: &'static str, checked: bool| {
        line()
            .id(id)
            .gap_x(Space::Sm)
            .px(Space::Sm)
            .py(Space::Xs)
            .rounded(Radius::Md.get(cx))
            .child(
                Checkbox::new(sub(id, "check"), title)
                    .size(ControlSize::Sm)
                    .checked(checked)
                    .flex_1(),
            )
            .child(
                Label::new(sha)
                    .id(sub(id, "sha"))
                    .typography(Typography::Mono)
                    .text_color(theme.muted_foreground),
            )
            .child(Label::secondary(when).id(sub(id, "when")).typography(Typography::Xs))
    };
    column()
        .id("commits-menu")
        .w(Width::Dialog)
        .p(Space::Xs)
        .gap(Space::Xxs)
        .rounded(Radius::Lg.get(cx))
        .border_1()
        .border_color(theme.border)
        .bg(theme.popover)
        .shadow_lg()
        .child(
            line()
                .id("commits-all")
                .gap_x(Space::Sm)
                .px(Space::Sm)
                .py(Space::Xs)
                .rounded(Radius::Md.get(cx))
                .bg(theme.accent)
                .child(Icon::new(IconName::Check).size(px(14.)))
                .child(Label::new("All commits").id("commits-all-label").flex_1())
                .child(Label::secondary("4").id("commits-all-count")),
        )
        .child(
            line()
                .id("commits-since")
                .gap_x(Space::Sm)
                .px(Space::Sm)
                .py(Space::Xs)
                .pl(gpui_kit::rems(1.75))
                .child(Label::new("Since your last review").id("commits-since-label").flex_1())
                .child(Label::secondary("1 commit · 5 Dec").id("commits-since-count")),
        )
        .child(crate::Separator::horizontal())
        .child(
            Label::secondary("Or choose")
                .id("commits-choose")
                .typography(Typography::Xs)
                .px(Space::Sm)
                .pt(Space::Xs),
        )
        .child(commit(
            "c-1",
            "9513c4f",
            "rt: release task reference if wake_by_val schedule panics",
            "2 Dec",
            true,
        ))
        .child(commit(
            "c-2",
            "6df8e9d",
            "rt: catch waker panics in LocalSet::schedule",
            "2 Dec",
            true,
        ))
        .child(commit(
            "c-3",
            "b755a7a",
            "rt: add test for panicking LocalSet waker in wake_by_val",
            "2 Dec",
            true,
        ))
        .child(commit(
            "c-4",
            "55c00d5",
            "rt: use task::catch_unwind in LocalSet::schedule",
            "4 Dec",
            true,
        ))
}

/// B: a tab of its own, side by side, the files at its left (as a tree); Finish review opens
/// its popover, or the commit picker shows the commits the review covers.
fn review_tab(commits_open: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let diff = changes("b-diff", DiffMode::Split, window, cx);
    let theme = cx.theme().clone();
    let finish = Button::new("finish", "Finish review · 1")
        .variant(ButtonVariant::Primary)
        .size(ControlSize::Sm);
    let commits = Button::new("commits", "All commits · 4")
        .leading_icon(IconName::GitCommitHorizontal)
        .size(ControlSize::Sm);
    // What is open, under its button (drawn over the window: the head would clip it).
    let popover = if commits_open {
        div().absolute().top(px(124.)).right(px(250.)).child(commits_menu(cx))
    } else {
        div()
            .absolute()
            .top(px(124.))
            .right(px(16.))
            .w(Width::Margin)
            .p(Space::Md)
            .rounded(Radius::Lg.get(cx))
            .border_1()
            .border_color(theme.border)
            .bg(theme.popover)
            .shadow_lg()
            .child(your_review(window, cx, true))
    };
    let mode = TabBar::new("diff-mode")
        .variant(TabVariant::Segmented)
        .tab(Tab::new("Unified"))
        .tab(Tab::new("Split"))
        .selected(1);
    let center = Document::new("review-b", "Review")
        .wide(true)
        .head(head(
            true,
            vec![
                commits.into_any_element(),
                mode.into_any_element(),
                finish.into_any_element(),
            ],
        ))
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
                        .child(files(true, cx)),
                )
                .child(div().flex_1().min_w_0().h_full().child(diff)),
        );
    div()
        .relative()
        .size_full()
        .child(frame("inbox", Some(inbox().into_any_element()), center, None))
        .child(popover)
        .into_any_element()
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

use crate::IconName;
