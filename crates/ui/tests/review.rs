//! Reviewing a change in a window: the changed files moved through, folded and marked viewed
//! from the keyboard and the pointer; the commits a review covers ticked.

use std::cell::RefCell;
use std::rc::Rc;

use gargouille_model::{FileStatus, Side};
use gargouille_ui::samples::GITHUB_REACTIONS;
use gargouille_ui::{
    ChangedFile, Comment, Commit, CommitPicker, CommitSelection, FileTree, FileTreeEvent, FileTreeState, FinishReview,
    Label, PendingComment, Reaction, ReactionCount, ReviewDiff, ReviewDiffState, ReviewFile, ReviewLine, ReviewLines,
    ReviewOptions, ReviewThread, TextareaState, ThreadVisibility, Verdict,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    Context, ElementId, Entity, SharedString, Subscription, TestAppContext, VisualTestContext, Window, div,
};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

fn part(id: &'static str, part: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(ElementId::from(id)), part.into())
}

/// The part `part` of the part `of` of the element `id`.
fn nested(id: &'static str, of: impl Into<SharedString>, part: impl Into<SharedString>) -> ElementId {
    ElementId::NamedChild(std::sync::Arc::new(self::part(id, of)), part.into())
}

fn click(cx: &mut VisualTestContext, id: ElementId) {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    });
    cx.run_until_parked();
}

const HARNESS: &str = "tokio/src/runtime/task/harness.rs";

fn tokio() -> Vec<ChangedFile> {
    vec![
        ChangedFile::new(HARNESS, 10, 6).comments(1),
        ChangedFile::new("tokio/src/runtime/task/mod.rs", 1, 0).viewed(true),
        ChangedFile::new("tokio/src/task/local.rs", 8, 3).comments(5),
        ChangedFile::new("tokio/tests/task_local_set.rs", 47, 0),
    ]
}

struct Files {
    tree: Entity<FileTreeState>,
    heard: Rc<RefCell<Vec<FileTreeEvent>>>,
    _events: Subscription,
}

impl Render for Files {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(FileTree::new("files", &self.tree).flex_1())
    }
}

fn files(cx: &mut TestAppContext) -> (Entity<Files>, &mut VisualTestContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let tree = cx.new(|cx| FileTreeState::new(tokio(), cx));
        let heard = Rc::new(RefCell::new(Vec::new()));
        let log = heard.clone();
        let events = cx.subscribe(&tree, move |_, _, event: &FileTreeEvent, _| {
            log.borrow_mut().push(event.clone());
        });
        Files {
            tree,
            heard,
            _events: events,
        }
    });
    cx.run_until_parked();
    (view, cx)
}

#[gpui_kit::test]
fn the_tree_is_one_tab_stop_its_arrows_fold_and_enter_opens_a_file(cx: &mut TestAppContext) {
    let (view, cx) = files(cx);
    let tree = cx.read(|cx| view.read(cx).tree.clone());
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(part("files", "tree")).role(), Some(gpui_kit::Role::Tree));
        for _ in 0..8 {
            if window.find(part("files", "tree")).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(
            window.find(part("files", "tree")).focused(),
            Some(true),
            "Tab reaches the tree"
        );
    });
    let selected = |cx: &mut VisualTestContext| cx.read(|cx| tree.read(cx).selected().map(|path| path.to_string()));

    cx.simulate_keystrokes("down");
    assert_eq!(selected(cx).as_deref(), Some("tokio"));
    cx.simulate_keystrokes("left");
    assert_eq!(cx.read(|cx| tree.read(cx).visible_paths().len()), 1, "Left folds");
    cx.simulate_keystrokes("right right down down");
    assert_eq!(selected(cx).as_deref(), Some(HARNESS));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let row = window.find(part("files", HARNESS));
        assert_eq!(row.role(), Some(gpui_kit::Role::TreeItem));
        assert_eq!(row.selected(), Some(true));
    });

    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("space");
    let heard = cx.read(|cx| view.read(cx).heard.borrow().clone());
    assert_eq!(
        heard,
        [
            FileTreeEvent::Open(HARNESS.into()),
            FileTreeEvent::Viewed {
                path: HARNESS.into(),
                viewed: true,
            },
        ]
    );
    assert_eq!(cx.read(|cx| tree.read(cx).viewed_count()), 2);
}

#[gpui_kit::test]
fn collapse_all_then_expand_all_and_a_box_marks_a_file_viewed(cx: &mut TestAppContext) {
    let (view, cx) = files(cx);
    let tree = cx.read(|cx| view.read(cx).tree.clone());
    click(cx, part("files", "collapse-all"));
    assert_eq!(cx.read(|cx| tree.read(cx).visible_paths()), ["tokio"]);
    click(cx, part("files", "expand-all"));
    assert_eq!(cx.read(|cx| tree.read(cx).visible_paths().len()), 9);

    click(cx, part("files", format!("{HARNESS}/viewed")));
    let heard = cx.read(|cx| view.read(cx).heard.borrow().clone());
    assert_eq!(
        heard,
        [FileTreeEvent::Viewed {
            path: HARNESS.into(),
            viewed: true,
        }],
        "the box marks it, without opening it"
    );
    click(cx, part("files", HARNESS));
    assert_eq!(
        cx.read(|cx| view.read(cx).heard.borrow().last().cloned()),
        Some(FileTreeEvent::Open(HARNESS.into())),
        "a click on the row opens it"
    );
}

struct Picker {
    selection: Rc<RefCell<CommitSelection>>,
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let chosen = self.selection.clone();
        let changed = cx.listener(move |_, selection: &CommitSelection, _, cx| {
            *chosen.borrow_mut() = selection.clone();
            cx.notify();
        });
        div().size_full().child(
            CommitPicker::new(
                "commits",
                [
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
                ],
            )
            .selection(self.selection.borrow().clone())
            .last_reviewed(2, "4 Dec")
            .on_change(changed),
        )
    }
}

#[gpui_kit::test]
fn the_picker_opens_at_its_button_and_its_choices_are_taken(cx: &mut TestAppContext) {
    init(cx);
    let selection = Rc::new(RefCell::new(CommitSelection::All));
    let (_, cx) = cx.add_window_view({
        let selection = selection.clone();
        move |_, _| Picker { selection }
    });
    cx.run_until_parked();
    click(cx, part("commits", "trigger"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(part("commits", "menu")).role(), Some(gpui_kit::Role::Menu));
        let item = window.find(part("commits", "commit-1"));
        assert_eq!(item.role(), Some(gpui_kit::Role::MenuItemCheckBox));
    });
    click(cx, part("commits", "commit-1"));
    assert_eq!(*selection.borrow(), CommitSelection::Some([0, 2, 3].into()));
    click(cx, part("commits", "commit-1"));
    assert_eq!(
        *selection.borrow(),
        CommitSelection::All,
        "drawn again: ticking it back is all of them"
    );
    click(cx, part("commits", "since"));
    assert_eq!(*selection.borrow(), CommitSelection::SinceLastReview);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(part("commits", "menu")).is_none(),
            "a whole choice closes the popover"
        );
    });
}

/// A review being finished: its owner decides whether the popover is open and whether the
/// review is being sent.
struct Finish {
    summary: Entity<TextareaState>,
    open: bool,
    submitting: bool,
    discarded: Rc<RefCell<bool>>,
}

impl Render for Finish {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let discarded = self.discarded.clone();
        div().size_full().child(
            FinishReview::new("finish", &self.summary)
                .pending([PendingComment::new(
                    "harness.rs:87",
                    "Could DropRef live beside RawTask?",
                )])
                .verdict(Verdict::Approve)
                .submitting(self.submitting)
                .open(self.open)
                .on_open_change(cx.listener(|this, open: &bool, _, cx| {
                    this.open = *open;
                    cx.notify();
                }))
                .on_submit(cx.listener(|this, _: &Verdict, _, cx| {
                    this.submitting = true;
                    cx.notify();
                }))
                .on_discard(move |_, _| *discarded.borrow_mut() = true),
        )
    }
}

fn finish(cx: &mut TestAppContext) -> (Entity<Finish>, &mut VisualTestContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|window, cx| Finish {
        summary: cx.new(|cx| TextareaState::new(window, cx)),
        open: false,
        submitting: false,
        discarded: Rc::default(),
    });
    cx.run_until_parked();
    (view, cx)
}

fn form_shown(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window.try_find(part("finish", "form")).is_some()
    })
}

#[gpui_kit::test]
fn a_sent_review_freezes_its_form_and_its_owner_closes_it(cx: &mut TestAppContext) {
    let (view, cx) = finish(cx);
    click(cx, part("finish", "trigger"));
    assert!(form_shown(cx), "its button opens it, the owner told");
    click(cx, part("finish", "submit"));
    let summary = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Summary").bounds().center()
    });
    cx.simulate_click(summary, gpui_kit::Modifiers::none());
    cx.simulate_input("Thanks!");
    assert_eq!(
        cx.read(|cx| view.read(cx).summary.read(cx).value().to_string()),
        "",
        "the summary can't change while it is sent"
    );
    view.update(cx, |finish, cx| {
        finish.submitting = false;
        finish.open = false;
        cx.notify();
    });
    cx.run_until_parked();
    assert!(!form_shown(cx), "sent, its owner closes it");
}

#[gpui_kit::test]
fn discard_closes_the_popover(cx: &mut TestAppContext) {
    let (view, cx) = finish(cx);
    click(cx, part("finish", "trigger"));
    click(cx, part("finish", "discard"));
    assert!(cx.read(|cx| *view.read(cx).discarded.borrow()));
    assert!(!form_shown(cx), "discarded, nothing is left to finish");
    assert!(!cx.read(|cx| view.read(cx).open), "its owner is told it closed");
}

const THUMBS_UP: Reaction = GITHUB_REACTIONS[0];
const HEART: Reaction = GITHUB_REACTIONS[5];

/// A thread of tokio-rs/tokio#8870, folded or not as its owner keeps it.
struct Thread {
    collapsed: bool,
    reactions: &'static [Reaction],
    reacted: Rc<RefCell<Vec<(usize, Reaction)>>>,
}

impl Render for Thread {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let reacted = self.reacted.clone();
        div().size_full().child(
            ReviewThread::new("thread", "Thread on local.rs line 1113")
                .comment_reactions(
                    Comment::new("c-0", "ADD-SP").body(Label::new("Since this change discards the panic…").id("b-0")),
                    [
                        ReactionCount::new(THUMBS_UP, 1, true),
                        ReactionCount::new(HEART, 1, false),
                    ],
                )
                .comment(
                    Comment::new("c-1", "Darksonn").body(Label::new("I'm not sure how that would help.").id("b-1")),
                )
                .hidden_replies(3, |_, _| {})
                .excerpt("Since this change discards the panic, this future will hang forever")
                .collapsed(self.collapsed)
                .reactions(self.reactions)
                .on_toggle(cx.listener(|this, collapsed: &bool, _, cx| {
                    this.collapsed = *collapsed;
                    cx.notify();
                }))
                .on_react(move |at, reaction, _, _| reacted.borrow_mut().push((*at, *reaction))),
        )
    }
}

fn thread<'a>(
    reactions: &'static [Reaction],
    cx: &'a mut TestAppContext,
) -> (Entity<Thread>, &'a mut VisualTestContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(move |_, _| Thread {
        collapsed: false,
        reactions,
        reacted: Rc::default(),
    });
    cx.run_until_parked();
    (view, cx)
}

#[gpui_kit::test]
fn a_click_enter_or_space_on_its_head_folds_a_thread(cx: &mut TestAppContext) {
    let (view, cx) = thread(GITHUB_REACTIONS, cx);
    let folded = |cx: &mut VisualTestContext| cx.read(|cx| view.read(cx).collapsed);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let head = window.find(part("thread", "head"));
        assert_eq!(head.role(), Some(gpui_kit::Role::Button));
        assert_eq!(head.expanded(), Some(true));
        assert!(window.try_find("b-1").is_some(), "open, its comments show");
    });
    click(cx, part("thread", "head"));
    assert!(folded(cx), "a click folds it");
    cx.update(|window, cx| {
        window.render_frame(cx);
        let head = window.find(part("thread", "head"));
        assert_eq!(head.expanded(), Some(false));
        assert_eq!(
            head.label(),
            Some("Thread on local.rs line 1113, folded: 4 replies"),
            "folded, it says how many replies it hides"
        );
        assert!(
            window.try_find(part("thread", "head-author")).is_some(),
            "who started it"
        );
        assert!(
            window.try_find(part("thread", "head-excerpt")).is_some(),
            "how it starts"
        );
        assert!(window.try_find("b-0").is_none(), "its comments are hidden");
        // The head is a tab stop.
        for _ in 0..8 {
            if window.find(part("thread", "head")).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find(part("thread", "head")).focused(), Some(true));
    });
    gargouille_ui::test_support::press(cx, "enter");
    assert!(!folded(cx), "Enter opens it");
    gargouille_ui::test_support::press(cx, "space");
    assert!(folded(cx), "Space folds it");
}

#[gpui_kit::test]
fn reactions_show_their_counts_and_the_picker_at_its_button_gives_one(cx: &mut TestAppContext) {
    let (view, cx) = thread(GITHUB_REACTIONS, cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let mine = window.find(nested("thread", "reactions-0", "+1"));
        assert_eq!(mine.label(), Some("Thumbs up, 1, yours"));
        assert_eq!(
            window.find(nested("thread", "reactions-0", "heart")).label(),
            Some("Heart, 1")
        );
        assert!(window.try_find(nested("thread", "reactions-0", "choices")).is_none());
    });
    click(cx, nested("thread", "reactions-0", "add"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let add = window.find(nested("thread", "reactions-0", "add")).bounds();
        let menu = window.find(nested("thread", "reactions-0", "choices"));
        assert_eq!(menu.role(), Some(gpui_kit::Role::Menu));
        assert!(
            window
                .try_find(nested("thread", "reactions-0", "eyes-choice"))
                .is_some()
                && window.try_find(nested("thread", "reactions-0", "joy-choice")).is_none(),
            "the choice is the source's: GitHub's eight"
        );
        // Its popover's edge is at the button's; the choices sit in its padding.
        let (top, left) = (menu.bounds().top(), menu.bounds().left());
        assert!(
            top >= add.bottom() && left >= add.left() && left - add.left() < add.size.width,
            "the choice opens under its button: {:?} under {add:?}",
            menu.bounds()
        );
    });
    click(cx, nested("thread", "reactions-0", "heart-choice"));
    assert_eq!(*cx.read(|cx| view.read(cx).reacted.borrow().clone()), [(0, HEART)]);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(nested("thread", "reactions-0", "choices")).is_none(),
            "a reaction given closes the choice"
        );
    });
    click(cx, nested("thread", "reactions-0", "+1"));
    assert_eq!(
        cx.read(|cx| view.read(cx).reacted.borrow().last().copied()),
        Some((0, THUMBS_UP)),
        "a click on a reaction takes yours back"
    );
}

#[gpui_kit::test]
fn a_forge_without_reactions_shows_none(cx: &mut TestAppContext) {
    let (_, cx) = thread(&[], cx);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(part("thread", "reactions-0")).is_none());
        assert!(window.try_find(nested("thread", "reactions-0", "add")).is_none());
        assert!(window.try_find("b-0").is_some(), "the comments still show");
    });
}

/// The review's head end: its "⋯" menu.
struct Options {
    threads: ThreadVisibility,
}

impl Render for Options {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .justify_end()
            .child(
                ReviewOptions::new("options")
                    .threads(self.threads)
                    .on_threads(cx.listener(|this, threads: &ThreadVisibility, _, cx| {
                        this.threads = *threads;
                        cx.notify();
                    })),
            )
    }
}

#[gpui_kit::test]
fn the_review_menu_opens_at_its_button_and_hides_the_resolved_threads(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, _| Options {
        threads: ThreadVisibility::All,
    });
    cx.run_until_parked();
    click(cx, part("options", "trigger"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let trigger = window.find(part("options", "trigger"));
        assert_eq!(trigger.label(), Some("Review options"));
        let menu = window.find(part("options", "menu"));
        assert_eq!(menu.role(), Some(gpui_kit::Role::Menu));
        assert!(
            menu.bounds().top() >= trigger.bounds().bottom(),
            "the menu opens under its button"
        );
        assert_eq!(window.find(part("options", "threads")).label(), Some("Threads"));
        let all = window.find(part("options", "show-all"));
        assert_eq!(all.role(), Some(gpui_kit::Role::MenuItemRadio));
        assert_eq!(all.checked(), Some(true));
        assert_eq!(window.find(part("options", "hide-resolved")).checked(), Some(false));
    });
    click(cx, part("options", "hide-resolved"));
    assert_eq!(cx.read(|cx| view.read(cx).threads), ThreadVisibility::Unresolved);
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(part("options", "menu")).is_none(),
            "a choice closes the menu"
        );
    });
    click(cx, part("options", "trigger"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(part("options", "hide-resolved")).checked(), Some(true));
    });
}

const TIME_ALT: &str = "tokio/tests/time_alt.rs";

/// tokio-rs/tokio#8755: a comment on a whole file.
struct FileComment {
    state: Entity<ReviewDiffState>,
    asked: Rc<RefCell<Vec<SharedString>>>,
}

impl Render for FileComment {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let asked = self.asked.clone();
        div().size_full().child(
            ReviewDiff::new("diff", &self.state)
                .file_thread(TIME_ALT, |_, _| {
                    ReviewThread::new("file-thread", "Thread on time_alt.rs").comment(
                        Comment::new("fc-0", "Darksonn").body(Label::new("These tests are pretty complex.").id("fb-0")),
                    )
                })
                .on_comment_file(move |path, _, _| asked.borrow_mut().push(path.clone())),
        )
    }
}

#[gpui_kit::test]
fn a_file_has_a_comment_button_and_its_thread_under_its_header(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| FileComment {
        state: cx.new(|cx| ReviewDiffState::new(patch_files(include_str!("../src/stories/data/tokio-8755.patch")), cx)),
        asked: Rc::default(),
    });
    cx.run_until_parked();
    let button = part("diff", format!("comment-{TIME_ALT}"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let comment = window.find(button.clone());
        assert_eq!(comment.label(), Some("Comment on tokio/tests/time_alt.rs"));
        let thread = window.find("file-thread");
        assert!(
            thread.bounds().top() >= comment.bounds().bottom(),
            "the file's thread is under its header"
        );
    });
    click(cx, button);
    assert_eq!(
        *cx.read(|cx| view.read(cx).asked.borrow().clone()),
        [SharedString::from(TIME_ALT)]
    );
}

#[gpui_kit::test]
fn another_source_offers_its_own_reactions(cx: &mut TestAppContext) {
    let (_, cx) = thread(gargouille_ui::samples::GITLAB_REACTIONS, cx);
    click(cx, nested("thread", "reactions-0", "add"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let joy = window.find(nested("thread", "reactions-0", "joy-choice"));
        assert_eq!(joy.label(), Some("Joy"));
        assert!(
            window.try_find(nested("thread", "reactions-0", "+1-choice")).is_none(),
            "GitLab names its thumbs up thumbsup"
        );
    });
}

#[gpui_kit::test]
fn a_reaction_is_a_tab_stop_and_the_arrows_go_across_the_choice(cx: &mut TestAppContext) {
    let (view, cx) = thread(GITHUB_REACTIONS, cx);
    let pill = nested("thread", "reactions-0", "+1");
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..12 {
            if window.find(pill.clone()).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(
            window.find(pill.clone()).focused(),
            Some(true),
            "Tab reaches a reaction"
        );
    });
    gargouille_ui::test_support::press(cx, "enter");
    assert_eq!(
        cx.read(|cx| view.read(cx).reacted.borrow().last().copied()),
        Some((0, THUMBS_UP)),
        "Enter takes yours back"
    );

    click(cx, nested("thread", "reactions-0", "add"));
    let first = nested("thread", "reactions-0", "+1-choice");
    let second = nested("thread", "reactions-0", "-1-choice");
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..16 {
            if window.find(first.clone()).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find(first.clone()).focused(), Some(true));
    });
    gargouille_ui::test_support::press(cx, "right");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(second.clone()).focused(),
            Some(true),
            "Right goes to the next"
        );
    });
    gargouille_ui::test_support::press(cx, "left");
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(first).focused(), Some(true), "Left comes back");
    });
}

/// Each file of a whole patch, as a forge gives them: its path, how it changed, its patch.
fn patch_files(patch: &str) -> Vec<ReviewFile> {
    patch
        .split_inclusive('\n')
        .fold(Vec::<String>::new(), |mut files, line| {
            match files.last_mut() {
                Some(file) if !line.starts_with("diff --git") => file.push_str(line),
                _ => files.push(line.to_owned()),
            }
            files
        })
        .into_iter()
        .map(|file| {
            let name = file
                .lines()
                .next()
                .and_then(|head| head.rsplit_once(" b/"))
                .map_or_else(String::new, |(_, name)| name.to_owned());
            ReviewFile::new(name, FileStatus::Modified, file)
        })
        .collect()
}

/// tokio-rs/tokio#8870's change, lines selected, a thread under one of them.
struct Selected {
    state: Entity<ReviewDiffState>,
    asked: Rc<RefCell<Vec<ReviewLines>>>,
}

impl Render for Selected {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let asked = self.asked.clone();
        div().size_full().child(
            ReviewDiff::new("diff", &self.state)
                .thread(ReviewLine::new(HARNESS, Side::New, 87), |_, _| {
                    ReviewThread::new("in-diff", "Thread on harness.rs line 87")
                        .comment(Comment::new("d-0", "ADD-SP").body(Label::new("A comment.").id("db-0")))
                        .on_toggle(|_, _, _| {})
                })
                .on_comment(move |lines, _, _| asked.borrow_mut().push(lines.clone())),
        )
    }
}

#[gpui_kit::test]
fn c_comments_only_from_the_diff_itself(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| Selected {
        state: cx.new(|cx| {
            let mut state = ReviewDiffState::new(patch_files(include_str!("../src/stories/data/tokio-8870.patch")), cx);
            state.select_lines(Some(ReviewLines::new(HARNESS, Side::New, 81, 83)), cx);
            state
        }),
        asked: Rc::default(),
    });
    cx.run_until_parked();
    let head = part("in-diff", "head");
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..12 {
            if window.find(head.clone()).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(window.find(head).focused(), Some(true));
    });
    gargouille_ui::test_support::press(cx, "c");
    assert!(
        cx.read(|cx| view.read(cx).asked.borrow().is_empty()),
        "C on a thread's head is not the diff's"
    );
    let state = cx.read(|cx| view.read(cx).state.clone());
    cx.update(|window, cx| {
        let focus = gpui_kit::Focusable::focus_handle(state.read(cx), cx);
        window.focus(&focus, cx);
    });
    gargouille_ui::test_support::press(cx, "c");
    assert_eq!(
        cx.read(|cx| view.read(cx).asked.borrow().clone()),
        [ReviewLines::new(HARNESS, Side::New, 81, 83)],
        "C on the diff comments on its lines"
    );
}

/// A change as a forge gives it: per file its path, the path it had, how it changed, its hunks.
struct FromForge {
    state: Entity<ReviewDiffState>,
}

impl Render for FromForge {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(ReviewDiff::new("forge", &self.state).on_comment_file(|_, _, _| {}))
    }
}

#[gpui_kit::test]
fn a_review_is_built_from_each_files_hunks(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| FromForge {
        state: cx.new(|cx| {
            ReviewDiffState::new(
                [
                    ReviewFile::new(
                        "src/cache.rs",
                        FileStatus::Added,
                        "@@ -0,0 +1,2 @@\n+pub struct Cache;\n+\n",
                    ),
                    ReviewFile::new(
                        "src/lib.rs",
                        FileStatus::Modified,
                        "@@ -1,2 +1,2 @@\n mod reader;\n-mod old;\n+mod cache;\n",
                    ),
                    ReviewFile::new("src/old.rs", FileStatus::Removed, "@@ -1 +0,0 @@\n-pub struct Old;\n"),
                    ReviewFile::new(
                        "src/read.rs",
                        FileStatus::Renamed,
                        "@@ -1 +1 @@\n-fn a() {}\n+fn b() {}\n",
                    )
                    .old_path("src/reader.rs"),
                    ReviewFile::new("docs/a b \"c\".md", FileStatus::Modified, "@@ -1 +1 @@\n-a\n+b"),
                    ReviewFile::new("docs/empty.md", FileStatus::Added, ""),
                    ReviewFile::new(
                        "docs/@@.png",
                        FileStatus::Removed,
                        "Binary files a/docs/@@.png and /dev/null differ",
                    ),
                ],
                cx,
            )
        }),
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        for path in [
            "src/cache.rs",
            "src/lib.rs",
            "src/old.rs",
            "src/read.rs",
            "docs/a b \"c\".md",
        ] {
            assert!(
                window.try_find(part("forge", format!("comment-{path}"))).is_some(),
                "{path} has its header"
            );
        }
    });
    // Read again: the files replaced, the lines selected on the new ones.
    cx.update(|_, cx| {
        view.read(cx).state.clone().update(cx, |state, cx| {
            state.set_files(
                [ReviewFile::new(
                    "src/lib.rs",
                    FileStatus::Modified,
                    "@@ -1 +1 @@\n-a\n+b\n",
                )],
                cx,
            );
            state.select_lines(Some(ReviewLines::new("src/lib.rs", Side::Old, 1, 1)), cx);
        });
    });
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(part("forge", "comment-src/cache.rs")).is_none());
        assert!(window.try_find(part("forge", "comment-src/lib.rs")).is_some());
        assert_eq!(
            view.read(cx).state.read(cx).selected_lines(cx),
            Some(ReviewLines::new("src/lib.rs", Side::Old, 1, 1))
        );
    });
}
