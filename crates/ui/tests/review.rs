//! Reviewing a change in a window: the changed files moved through, folded and marked viewed
//! from the keyboard and the pointer; the commits a review covers ticked.

use std::cell::RefCell;
use std::rc::Rc;

use gargouille_ui::{
    ChangedFile, Commit, CommitPicker, CommitSelection, FileTree, FileTreeEvent, FileTreeState, FinishReview,
    PendingComment, TextareaState, Verdict,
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
