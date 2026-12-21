//! Reviewing a change in a window: the changed files moved through, folded and marked viewed
//! from the keyboard and the pointer; the commits a review covers ticked.

use std::cell::RefCell;
use std::rc::Rc;

use gargouille_model::{FileStatus, Side};
use gargouille_ui::samples::GITHUB_REACTIONS;
use gargouille_ui::{
    ChangedFile, Comment, Commit, CommitPicker, CommitPickerLabels, CommitSelection, FileTree, FileTreeEvent,
    FileTreeLabels, FileTreeState, FinishReview, FinishReviewLabels, Label, PendingComment, Reaction, ReactionCount,
    Reactions, ReactionsLabels, ReviewDiff, ReviewDiffLabels, ReviewDiffState, ReviewFile, ReviewLine, ReviewLines,
    ReviewOptions, ReviewOptionsLabels, ReviewThread, ReviewThreadLabels, TextareaState, ThreadVisibility, Verdict,
};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{
    Context, ElementId, Entity, SharedString, Subscription, TestAppContext, TestSupportExt as _, VisualTestContext,
    Window, div,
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

/// The file tree's words, in English.
fn file_tree_labels() -> FileTreeLabels {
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

/// The commit picker's words, in English.
fn commit_labels() -> CommitPickerLabels {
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

/// Finishing a review's words, in English.
fn finish_labels() -> FinishReviewLabels {
    FinishReviewLabels {
        button: "Finish review".into(),
        title: "Finish your review".into(),
        pending: Rc::new(|count| format!("{count} pending").into()),
        pending_list: "Pending comments".into(),
        summary: "Summary".into(),
        verdict: "Verdict".into(),
        comment: "Comment".into(),
        approve: "Approve".into(),
        request_changes: "Request changes".into(),
        submit: "Submit review".into(),
        discard: "Discard".into(),
        own_change: "Your own change: you can comment, not approve it or request changes.".into(),
    }
}

/// The review menu's words, in English.
fn options_labels() -> ReviewOptionsLabels {
    ReviewOptionsLabels {
        button: "Review options".into(),
        threads: "Threads".into(),
        show_all: "Show all".into(),
        hide_all: "Hide all".into(),
        hide_resolved: "Hide resolved".into(),
    }
}

/// The reactions' words, in English: a reaction's name is its source's.
fn reactions_labels() -> ReactionsLabels {
    ReactionsLabels {
        reactions: "Reactions".into(),
        add: "Add a reaction".into(),
        name: Rc::new(|reaction| reaction.name.into()),
        given: Rc::new(|name, count, mine| {
            if mine {
                format!("{name}, {count}, yours").into()
            } else {
                format!("{name}, {count}").into()
            }
        }),
    }
}

/// A review thread's words, in English.
fn thread_labels() -> ReviewThreadLabels {
    ReviewThreadLabels {
        pending: "Pending".into(),
        resolved: "Resolved".into(),
        reply: "Reply".into(),
        resolve: "Resolve".into(),
        unresolve: "Unresolve".into(),
        edit: "Edit".into(),
        delete: "Delete".into(),
        comments: Rc::new(|count| match count {
            1 => "1 comment".into(),
            count => format!("{count} comments").into(),
        }),
        replies: Rc::new(|count| match count {
            1 => "1 reply".into(),
            count => format!("{count} replies").into(),
        }),
        more_replies: Rc::new(|count| match count {
            1 => "1 more reply".into(),
            count => format!("{count} more replies").into(),
        }),
        folded: Rc::new(|label, replies| match replies {
            1 => format!("{label}, folded: 1 reply").into(),
            replies => format!("{label}, folded: {replies} replies").into(),
        }),
    }
}

/// A change's words, in English.
fn diff_labels() -> ReviewDiffLabels {
    ReviewDiffLabels {
        changes: "Changes".into(),
        viewed: "Viewed".into(),
        viewed_file: Rc::new(|path| format!("Viewed {path}").into()),
        comment_file: Rc::new(|path| format!("Comment on {path}").into()),
        comment_file_tooltip: "Comment on this file".into(),
    }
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
            .child(FileTree::new("files", &self.tree, file_tree_labels()).flex_1())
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
                commit_labels(),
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
    click(cx, part("commits", "commit-0"));
    assert_eq!(*selection.borrow(), CommitSelection::Range { first: 1, last: 3 });
    click(cx, part("commits", "commit-2"));
    assert_eq!(
        *selection.borrow(),
        CommitSelection::SinceLastReview,
        "unticking one in the middle keeps the newer side, no gap: here the new commit"
    );
    click(cx, part("commits", "commit-1"));
    assert_eq!(
        *selection.borrow(),
        CommitSelection::Range { first: 1, last: 3 },
        "ticking one fills the commits between"
    );
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(part("commits", "commit-2")).checked(), Some(true));
    });
    click(cx, part("commits", "commit-0"));
    assert_eq!(
        *selection.borrow(),
        CommitSelection::All,
        "drawn again: ticking the first back is all of them"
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
            FinishReview::new("finish", &self.summary, finish_labels())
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

/// A review on a forge with no "Request changes" (GitLab): its owner offers Comment and
/// Approve, and keeps the verdict chosen.
struct TwoVerdicts {
    summary: Entity<TextareaState>,
    verdict: Verdict,
    own: bool,
}

impl Render for TwoVerdicts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            FinishReview::new("finish", &self.summary, finish_labels())
                .verdicts([Verdict::Comment, Verdict::Approve])
                .verdict(self.verdict)
                .own_change(self.own)
                .default_open(true)
                .on_verdict(cx.listener(|this, verdict: &Verdict, _, cx| {
                    this.verdict = *verdict;
                    cx.notify();
                })),
        )
    }
}

fn two_verdicts(cx: &mut TestAppContext, verdict: Verdict, own: bool) -> (Entity<TwoVerdicts>, &mut VisualTestContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|window, cx| TwoVerdicts {
        summary: cx.new(|cx| TextareaState::new(window, cx)),
        verdict,
        own,
    });
    cx.run_until_parked();
    (view, cx)
}

/// The verdicts offered, by name, and whether each is the one chosen.
fn radios(cx: &mut VisualTestContext) -> Vec<(String, Option<bool>)> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        window
            .find_all_by_role(gpui_kit::Role::RadioButton)
            .iter()
            .map(|radio| (radio.label().unwrap_or_default().to_owned(), radio.checked()))
            .collect()
    })
}

#[gpui_kit::test]
fn a_review_offers_only_the_verdicts_its_owner_gives(cx: &mut TestAppContext) {
    let (view, cx) = two_verdicts(cx, Verdict::Comment, false);
    assert_eq!(
        radios(cx),
        [("Comment".to_owned(), Some(true)), ("Approve".to_owned(), Some(false))],
        "no Request changes where the forge has none"
    );
    let approve = cx.update(|window, cx| {
        window.render_frame(cx);
        window.find_by_label("Approve").bounds().center()
    });
    cx.simulate_click(approve, gpui_kit::Modifiers::none());
    cx.run_until_parked();
    assert_eq!(cx.read(|cx| view.read(cx).verdict), Verdict::Approve);
    assert_eq!(radios(cx)[1], ("Approve".to_owned(), Some(true)));
}

#[gpui_kit::test]
fn a_verdict_not_offered_is_not_chosen(cx: &mut TestAppContext) {
    let (_, cx) = two_verdicts(cx, Verdict::RequestChanges, false);
    assert_eq!(
        radios(cx),
        [("Comment".to_owned(), Some(true)), ("Approve".to_owned(), Some(false))],
        "it falls back to the first offered"
    );
}

#[gpui_kit::test]
fn on_your_own_change_only_a_comment_is_offered(cx: &mut TestAppContext) {
    let (_, cx) = two_verdicts(cx, Verdict::Approve, true);
    assert!(radios(cx).is_empty(), "no verdict to choose");
    assert!(
        painted(cx).iter().any(|said| said.starts_with("Your own change")),
        "it says why"
    );
}

/// The three review components in another language: their words are their owner's.
struct InFrench {
    files: Entity<FileTreeState>,
    summary: Entity<TextareaState>,
}

impl Render for InFrench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let files = FileTreeLabels {
            title: "Fichiers".into(),
            show_as: "Afficher les fichiers en".into(),
            list: "Liste".into(),
            tree: "Arbre".into(),
            collapse_all: "Tout replier".into(),
            expand_all: "Tout déplier".into(),
            progress: "Fichiers vus".into(),
            empty: "Aucun fichier modifié".into(),
            empty_description: "Ce changement ne touche aucun fichier.".into(),
            file_viewed: "vu".into(),
            viewed: Rc::new(|viewed, count| format!("{viewed}/{count} vus").into()),
            comments: Rc::new(|count| match count {
                1 => "1 remarque".into(),
                count => format!("{count} remarques").into(),
            }),
            mark_viewed: Rc::new(|path| format!("{path} vu").into()),
        };
        let commits = CommitPickerLabels {
            all: "Tous les commits".into(),
            since_last_review: "Depuis votre dernière revue".into(),
            choose: "Ou choisir".into(),
            new: "Nouveau".into(),
            menu: "Commits à revoir".into(),
            commits: Rc::new(|count| match count {
                1 => "1 commit".into(),
                count => format!("{count} commits").into(),
            }),
            some: Rc::new(|some, count| format!("{some} commits parmi {count}").into()),
            one: Rc::new(|sha| format!("Le commit {sha}").into()),
        };
        let finish = FinishReviewLabels {
            button: "Terminer la revue".into(),
            title: "Terminez votre revue".into(),
            pending: Rc::new(|count| format!("{count} en attente").into()),
            pending_list: "Remarques en attente".into(),
            summary: "Résumé".into(),
            verdict: "Avis".into(),
            comment: "Commenter".into(),
            approve: "Approuver".into(),
            request_changes: "Demander des changements".into(),
            submit: "Envoyer la revue".into(),
            discard: "Abandonner".into(),
            own_change: "Votre propre changement : vous pouvez seulement commenter.".into(),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .child(
                        CommitPicker::new(
                            "commits",
                            [
                                Commit::new("9513c4f", "rt: release task reference", "2 Dec"),
                                Commit::new("6df8e9d", "rt: catch waker panics", "2 Dec"),
                                Commit::new("55c00d5", "rt: use task::catch_unwind", "4 Dec"),
                            ],
                            commits,
                        )
                        .selection(CommitSelection::Range { first: 2, last: 2 })
                        .last_reviewed(1, "4 Dec"),
                    )
                    .child(
                        FinishReview::new("finish", &self.summary, finish).pending([PendingComment::new(
                            "harness.rs:87",
                            "Could DropRef live beside RawTask?",
                        )]),
                    ),
            )
            .child(FileTree::new("files", &self.files, files).flex_1())
    }
}

/// The English the components drew before their owner gave them words.
const ENGLISH: &[&str] = &[
    "Files",
    "List",
    "Tree",
    "Collapse all",
    "1 of 4 viewed",
    "All commits",
    "Since your last review",
    "Or choose",
    "New",
    "Commit 55c00d5",
    "Finish review · 1",
    "Finish your review",
    "1 pending",
    "Summary",
    "Comment",
    "Approve",
    "Request changes",
    "Submit review",
];

/// What the window says: the texts drawn, and the names of its elements (a button's, a
/// tab's, a radio's).
fn painted(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| {
        window.render_frame(cx);
        let drawn = gpui_kit::base::test_support::texts(window)
            .iter()
            .map(|text| text.text().to_owned())
            .collect::<Vec<_>>();
        let named = window
            .elements()
            .iter()
            .filter_map(|element| element.label().map(str::to_owned))
            .collect::<Vec<_>>();
        drawn.into_iter().chain(named).collect()
    })
}

#[gpui_kit::test]
fn the_review_components_speak_their_owners_language(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|window, cx| InFrench {
        files: cx.new(|cx| FileTreeState::new(tokio(), cx)),
        summary: cx.new(|cx| TextareaState::new(window, cx)),
    });
    cx.run_until_parked();
    let shown = painted(cx);
    let english: Vec<_> = shown.iter().filter(|text| ENGLISH.contains(&text.as_str())).collect();
    assert!(
        english.is_empty(),
        "no English in the files or the buttons: {english:?}"
    );
    for said in [
        "Fichiers",
        "Liste",
        "Arbre",
        "1/4 vus",
        "Le commit 55c00d5",
        "Terminer la revue · 1",
    ] {
        assert!(shown.iter().any(|text| text == said), "{said} is said");
    }
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Tout replier").is_some());
        let switch = window.find(part("files", "mode"));
        assert_eq!(
            (switch.role(), switch.label()),
            (Some(gpui_kit::Role::TabList), Some("Afficher les fichiers en")),
            "the list-or-tree switch is named in the owner's words"
        );
        assert!(window.try_find_by_label("Fichiers vus").is_some());
        assert!(
            window
                .try_find_by_label(&format!("{HARNESS}, +10 −6, 1 remarque"))
                .is_some(),
            "a file's row reads its comments in the owner's words"
        );
        assert!(window.try_find_by_label(&format!("{HARNESS} vu")).is_some());
        assert!(
            window
                .try_find_by_label("tokio/src/runtime/task/mod.rs, vu, +1 −0")
                .is_some(),
            "a viewed file says so in the owner's words"
        );
    });

    click(cx, part("commits", "trigger"));
    let menu = painted(cx);
    for said in [
        "Tous les commits",
        "Depuis votre dernière revue",
        "1 commit · 4 Dec",
        "Ou choisir",
        "Nouveau",
    ] {
        assert!(menu.iter().any(|text| text == said), "{said} is said");
    }
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(part("commits", "menu")).label(), Some("Commits à revoir"));
    });
    let english: Vec<_> = menu.iter().filter(|text| ENGLISH.contains(&text.as_str())).collect();
    assert!(english.is_empty(), "no English in the commit picker: {english:?}");

    press_escape(cx);
    click(cx, part("finish", "trigger"));
    let form = painted(cx);
    for said in [
        "Terminez votre revue",
        "1 en attente",
        "Commenter",
        "Approuver",
        "Demander des changements",
        "Envoyer la revue",
    ] {
        assert!(form.iter().any(|text| text == said), "{said} is said");
    }
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Résumé").is_some());
        assert!(window.try_find_by_label("Avis").is_some());
        assert!(window.try_find_by_label("Remarques en attente").is_some());
    });
    let english: Vec<_> = form.iter().filter(|text| ENGLISH.contains(&text.as_str())).collect();
    assert!(english.is_empty(), "no English in the review's form: {english:?}");
}

fn press_escape(cx: &mut VisualTestContext) {
    gargouille_ui::test_support::press(cx, "escape");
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
            ReviewThread::new("thread", "Thread on local.rs line 1113", thread_labels())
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
                .reactions(self.reactions, reactions_labels())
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
        div().size_full().flex().justify_end().child(
            ReviewOptions::new("options", options_labels())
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
            ReviewDiff::new("diff", &self.state, diff_labels())
                .file_thread(TIME_ALT, |_, _| {
                    ReviewThread::new("file-thread", "Thread on time_alt.rs", thread_labels()).comment(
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
            ReviewDiff::new("diff", &self.state, diff_labels())
                .thread(ReviewLine::new(HARNESS, Side::New, 87), |_, _| {
                    ReviewThread::new("in-diff", "Thread on harness.rs line 87", thread_labels())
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
            .child(ReviewDiff::new("forge", &self.state, diff_labels()).on_comment_file(|_, _, _| {}))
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

/// A change of many files, in the list: more rows than the window shows.
struct ManyFiles {
    tree: Entity<FileTreeState>,
}

impl Render for ManyFiles {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(FileTree::new("files", &self.tree, file_tree_labels()).flex_1())
    }
}

/// Whether the row of `path` is drawn inside the tree's bounds.
fn row_in_view(cx: &mut VisualTestContext, path: &str) -> bool {
    let path = path.to_owned();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let tree = window.find(part("files", "tree")).bounds();
        window.try_find(part("files", path)).is_some_and(|row| {
            let row = row.bounds();
            row.top() >= tree.top() && row.bottom() <= tree.bottom()
        })
    })
}

#[gpui_kit::test]
fn the_keys_and_a_selection_from_the_diff_scroll_the_row_into_view(cx: &mut TestAppContext) {
    init(cx);
    let paths: Vec<String> = (0..2000).map(|at| format!("src/f{at:04}.rs")).collect();
    let files = paths.iter().map(|path| ChangedFile::new(path.clone(), 1, 1));
    let (view, cx) = cx.add_window_view(|_, cx| ManyFiles {
        tree: cx.new(|cx| FileTreeState::new(files, cx).with_mode(gargouille_ui::FileTreeMode::List)),
    });
    let tree = cx.read(|cx| view.read(cx).tree.clone());
    cx.update(|window, cx| {
        window.render_frame(cx);
        for _ in 0..8 {
            if window.find(part("files", "tree")).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
    });
    assert!(row_in_view(cx, &paths[0]));
    assert!(!row_in_view(cx, &paths[1999]), "only the rows in view are drawn");

    cx.simulate_keystrokes("end");
    assert!(row_in_view(cx, &paths[1999]), "End scrolls the last file into view");
    cx.simulate_keystrokes("up");
    assert!(row_in_view(cx, &paths[1998]));

    // The diff shows another file: the tree goes to it.
    cx.update(|_, cx| tree.update(cx, |tree, cx| tree.select(&paths[3], cx)));
    cx.run_until_parked();
    row_in_view(cx, &paths[3]);
    assert!(
        row_in_view(cx, &paths[3]),
        "a file selected from the diff is scrolled to"
    );
}

/// The review's menu and a comment's reactions in another language: their words are their
/// owner's.
struct OptionsInFrench;

impl Render for OptionsInFrench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let options = ReviewOptionsLabels {
            button: "Options de la revue".into(),
            threads: "Discussions".into(),
            show_all: "Tout afficher".into(),
            hide_all: "Tout masquer".into(),
            hide_resolved: "Masquer les résolus".into(),
        };
        let reactions = ReactionsLabels {
            reactions: "Réactions".into(),
            add: "Ajouter une réaction".into(),
            // By its emoji, the same on every source.
            name: Rc::new(|reaction| match reaction.emoji {
                "👍" => "Pouce levé".into(),
                "❤" => "Cœur".into(),
                emoji => emoji.to_owned().into(),
            }),
            given: Rc::new(|name, count, mine| {
                if mine {
                    format!("{name}, {count}, dont vous").into()
                } else {
                    format!("{name}, {count}").into()
                }
            }),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex().justify_end().child(ReviewOptions::new("options", options)))
            .child(Reactions::new("reactions", GITHUB_REACTIONS, reactions).counts([
                ReactionCount::new(THUMBS_UP, 2, true),
                ReactionCount::new(HEART, 1, false),
            ]))
    }
}

/// The English the review's menu and the reactions said before their owner gave them words.
const OPTIONS_ENGLISH: &[&str] = &[
    "Review options",
    "Threads",
    "Show all",
    "Hide all",
    "Hide resolved",
    "Reactions",
    "Add a reaction",
    "Thumbs up, 2, yours",
    "Heart, 1",
    "Thumbs up",
    "Heart",
];

#[gpui_kit::test]
fn the_review_menu_and_the_reactions_speak_their_owners_language(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| OptionsInFrench);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(part("options", "trigger")).label(),
            Some("Options de la revue")
        );
        assert_eq!(window.find("reactions").label(), Some("Réactions"));
        assert_eq!(
            window.find(part("reactions", "add")).label(),
            Some("Ajouter une réaction")
        );
        assert_eq!(
            window.find(part("reactions", "+1")).label(),
            Some("Pouce levé, 2, dont vous")
        );
        assert_eq!(window.find(part("reactions", "heart")).label(), Some("Cœur, 1"));
    });
    let shown = painted(cx);
    let english: Vec<_> = shown
        .iter()
        .filter(|text| OPTIONS_ENGLISH.contains(&text.as_str()))
        .collect();
    assert!(english.is_empty(), "no English at rest: {english:?}");

    click(cx, part("options", "trigger"));
    let menu = painted(cx);
    for said in ["Discussions", "Tout afficher", "Tout masquer", "Masquer les résolus"] {
        assert!(menu.iter().any(|text| text == said), "{said} is said");
    }
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find(part("options", "menu")).label(),
            Some("Options de la revue")
        );
        assert_eq!(window.find(part("options", "threads")).label(), Some("Discussions"));
    });
    let english: Vec<_> = menu
        .iter()
        .filter(|text| OPTIONS_ENGLISH.contains(&text.as_str()))
        .collect();
    assert!(english.is_empty(), "no English in the review's menu: {english:?}");

    press_escape(cx);
    click(cx, part("reactions", "add"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(part("reactions", "choices")).label(), Some("Réactions"));
        assert_eq!(window.find(part("reactions", "+1-choice")).label(), Some("Pouce levé"));
        assert_eq!(window.find(part("reactions", "heart-choice")).label(), Some("Cœur"));
    });
    let choice = painted(cx);
    let english: Vec<_> = choice
        .iter()
        .filter(|text| OPTIONS_ENGLISH.contains(&text.as_str()))
        .collect();
    assert!(english.is_empty(), "no English in the choice of reactions: {english:?}");
}

const TASK_LOCAL_SET: &str = "tokio/tests/task_local_set.rs";

/// tokio-rs/tokio#8870's change in a short pane: its last file below what it shows.
struct ShortPane {
    state: Entity<ReviewDiffState>,
}

impl Render for ShortPane {
    #[expect(clippy::disallowed_methods, reason = "a test's pane, not a size drawn")]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            div().h(gpui_kit::px(320.)).child(
                ReviewDiff::new("diff", &self.state, diff_labels())
                    .on_comment_file(|_, _, _| {})
                    .on_viewed(|_, _, _, _| {}),
            ),
        )
    }
}

#[gpui_kit::test]
#[expect(clippy::disallowed_methods, reason = "a test's positions, not sizes drawn")]
fn a_file_opened_brings_its_header_to_the_top_and_the_focus_to_it(cx: &mut TestAppContext) {
    init(cx);
    let (view, cx) = cx.add_window_view(|_, cx| ShortPane {
        state: cx.new(|cx| ReviewDiffState::new(patch_files(include_str!("../src/stories/data/tokio-8870.patch")), cx)),
    });
    cx.run_until_parked();
    let comment = part("diff", format!("comment-{TASK_LOCAL_SET}"));
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(
            window.try_find(comment.clone()).is_none(),
            "the last file is out of view"
        );
    });
    let state = cx.read(|cx| view.read(cx).state.clone());
    let missing = cx.update(|window, cx| state.update(cx, |state, cx| state.scroll_to_file("nowhere.rs", window, cx)));
    assert!(!missing, "a file the change lacks is not there to scroll to");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert!(window.focused(cx).is_none(), "nor does the focus move");
        assert!(window.try_find(comment.clone()).is_none(), "nothing moves");
    });
    let found = cx.update(|window, cx| state.update(cx, |state, cx| state.scroll_to_file(TASK_LOCAL_SET, window, cx)));
    assert!(found, "the change has the file");
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let diff = window.find("diff").bounds();
        let button = window.find(comment.clone()).bounds();
        assert!(
            button.top() >= diff.top() && button.bottom() <= diff.top() + gpui_kit::px(48.),
            "its header is at the top: {button:?} in {diff:?}"
        );
        let focus = gpui_kit::Focusable::focus_handle(state.read(cx), cx);
        assert!(focus.is_focused(window), "the change has the focus");
        // Tab goes on to the header's controls, the comment button among the first.
        for _ in 0..3 {
            if window.find(comment.clone()).focused() == Some(true) {
                break;
            }
            window.focus_next(cx);
            window.render_frame(cx);
        }
        assert_eq!(
            window.find(comment.clone()).focused(),
            Some(true),
            "Tab reaches its header"
        );
    });
}

/// A change with files a source sends no patch for: a binary image, a file too large.
struct WithoutPatch {
    state: Entity<ReviewDiffState>,
}

impl Render for WithoutPatch {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            ReviewDiff::new("diff", &self.state, diff_labels())
                .viewed([SharedString::from("assets/logo.png")])
                .on_viewed(|_, _, _, _| {})
                .on_comment_file(|_, _, _| {}),
        )
    }
}

#[gpui_kit::test]
fn a_file_without_a_patch_keeps_its_header_and_says_why(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| WithoutPatch {
        state: cx.new(|cx| {
            ReviewDiffState::new(
                [
                    ReviewFile::new("src/lib.rs", FileStatus::Modified, "@@ -1 +1 @@\n-a\n+b\n"),
                    ReviewFile::not_shown("assets/logo.png", FileStatus::Added, "Binary file, not shown"),
                    ReviewFile::not_shown("Cargo.lock", FileStatus::Modified, "Too large to show"),
                ],
                cx,
            )
        }),
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        for path in ["src/lib.rs", "assets/logo.png", "Cargo.lock"] {
            assert!(
                window.try_find(part("diff", format!("comment-{path}"))).is_some(),
                "{path} has its header"
            );
            assert!(
                window.try_find(part("diff", format!("viewed-{path}"))).is_some(),
                "{path} has its Viewed box"
            );
        }
        assert_eq!(
            window.find(part("diff", "viewed-assets/logo.png")).checked(),
            Some(true)
        );
    });
    // The reason, in place of the lines, is gpui-kit's text: its golden and the unit tests show it.
}

/// A review thread's words, in French.
fn thread_labels_fr() -> ReviewThreadLabels {
    ReviewThreadLabels {
        pending: "En attente".into(),
        resolved: "Résolue".into(),
        reply: "Répondre".into(),
        resolve: "Résoudre".into(),
        unresolve: "Rouvrir".into(),
        edit: "Modifier".into(),
        delete: "Supprimer".into(),
        comments: Rc::new(|count| format!("{count} commentaire(s)").into()),
        replies: Rc::new(|count| format!("{count} réponse(s)").into()),
        more_replies: Rc::new(|count| format!("{count} autre(s) réponse(s)").into()),
        folded: Rc::new(|label, replies| format!("{label}, repliée : {replies} réponse(s)").into()),
    }
}

/// A change's words, in French.
fn diff_labels_fr() -> ReviewDiffLabels {
    ReviewDiffLabels {
        changes: "Modifications".into(),
        viewed: "Vu".into(),
        viewed_file: Rc::new(|path| format!("{path} vu").into()),
        comment_file: Rc::new(|path| format!("Commenter {path}").into()),
        comment_file_tooltip: "Commenter ce fichier".into(),
    }
}

/// tokio-rs/tokio#8870's change in French: a thread posted (resolved, a reply hidden), yours
/// not sent yet, another thread folded.
struct ReviewInFrench {
    state: Entity<ReviewDiffState>,
}

impl Render for ReviewInFrench {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(
            ReviewDiff::new("diff", &self.state, diff_labels_fr())
                .thread(ReviewLine::new(HARNESS, Side::New, 87), |_, _| {
                    ReviewThread::new("posted", "Discussion de harness.rs ligne 87", thread_labels_fr())
                        .comment(Comment::new("p-0", "ADD-SP").body(Label::new("Un commentaire.").id("pb-0")))
                        .hidden_replies(1, |_, _| {})
                        .resolved(true)
                        .on_toggle(|_, _, _| {})
                        .on_reply(|_, _| {})
                        .on_resolve(|_, _| {})
                })
                .thread(ReviewLine::new(HARNESS, Side::New, 88), |_, _| {
                    ReviewThread::pending(
                        "yours",
                        "Votre commentaire, harness.rs ligne 88",
                        Comment::new("y-0", "Vous").body(Label::new("Le vôtre.").id("yb-0")),
                        thread_labels_fr(),
                    )
                    .on_toggle(|_, _, _| {})
                    .on_edit(|_, _| {})
                    .on_delete(|_, _| {})
                })
                .thread(ReviewLine::new(HARNESS, Side::New, 89), |_, _| {
                    ReviewThread::new("folded", "Discussion de harness.rs ligne 89", thread_labels_fr())
                        .comment(Comment::new("f-0", "Darksonn").body(Label::new("Plié.").id("fb-0")))
                        .comment(Comment::new("f-1", "ADD-SP").body(Label::new("Oui.").id("fb-1")))
                        .collapsed(true)
                        .on_toggle(|_, _, _| {})
                })
                .thread(ReviewLine::new(HARNESS, Side::New, 90), |_, _| {
                    ReviewThread::new("open", "Discussion de harness.rs ligne 90", thread_labels_fr())
                        .comment(Comment::new("o-0", "Darksonn").body(Label::new("Ouverte.").id("ob-0")))
                        .on_resolve(|_, _| {})
                })
                .thread(ReviewLine::new(HARNESS, Side::New, 84), |_, _| {
                    ReviewThread::pending(
                        "yours-folded",
                        "Votre commentaire, harness.rs ligne 84",
                        Comment::new("yf-0", "Vous").body(Label::new("Plié aussi.").id("yfb-0")),
                        thread_labels_fr(),
                    )
                    .collapsed(true)
                    .on_toggle(|_, _, _| {})
                })
                .viewed([SharedString::from(HARNESS)])
                .on_viewed(|_, _, _, _| {})
                .on_comment_file(|_, _, _| {}),
        )
    }
}

/// The English a review thread and the change said before their owner gave them words.
const THREAD_ENGLISH: &[&str] = &[
    "Pending",
    "Resolved",
    "Reply",
    "Resolve",
    "Unresolve",
    "Edit",
    "Delete",
    "1 comment",
    "2 comments",
    "1 reply",
    "1 more reply",
    "Changes",
    "Viewed",
];

#[gpui_kit::test]
#[expect(clippy::disallowed_methods, reason = "a test's window, not sizes drawn")]
fn a_thread_and_the_change_speak_their_owners_language(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, cx| ReviewInFrench {
        state: cx.new(|cx| ReviewDiffState::new(patch_files(include_str!("../src/stories/data/tokio-8870.patch")), cx)),
    });
    // Tall enough for its five threads, the last one included.
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(1600.), gpui_kit::px(2400.)));
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("diff").label(), Some("Modifications"));
        assert_eq!(
            window.find(part("diff", format!("comment-{HARNESS}"))).label(),
            Some(format!("Commenter {HARNESS}").as_str())
        );
        assert_eq!(
            window.find(part("diff", format!("viewed-{HARNESS}"))).label(),
            Some(format!("{HARNESS} vu").as_str())
        );
        assert_eq!(
            window.find(part("folded", "head")).label(),
            Some("Discussion de harness.rs ligne 89, repliée : 1 réponse(s)")
        );
        assert_eq!(window.find(part("posted", "reply")).label(), Some("Répondre"));
        assert_eq!(window.find(part("posted", "resolve")).label(), Some("Rouvrir"));
        assert_eq!(
            window.find(part("posted", "more")).label(),
            Some("1 autre(s) réponse(s)")
        );
        assert_eq!(window.find(part("open", "resolve")).label(), Some("Résoudre"));
        assert_eq!(window.find("yours").description(), Some("En attente"));
        assert_eq!(
            window.find(part("yours-folded", "head-pending")).label(),
            Some("En attente")
        );
        assert_eq!(window.find(part("yours", "edit")).label(), Some("Modifier"));
        assert_eq!(window.find(part("yours", "delete")).label(), Some("Supprimer"));
    });
    let shown = painted(cx);
    for said in [
        "Résolue",
        "2 commentaire(s)",
        "1 commentaire(s)",
        "1 réponse(s)",
        "En attente",
    ] {
        assert!(shown.iter().any(|text| text == said), "{said} is said: {shown:?}");
    }
    let english: Vec<_> = shown
        .iter()
        .filter(|text| THREAD_ENGLISH.contains(&text.as_str()))
        .collect();
    assert!(english.is_empty(), "no English: {english:?}");
}

/// A Rust file with a removed and an added line, and a file without a grammar.
fn highlighted_review(cx: &mut gpui_kit::App) -> gpui_kit::Entity<ReviewDiffState> {
    cx.new(|cx| {
        ReviewDiffState::new(
            [
                ReviewFile::new(
                    "src/cache.rs",
                    FileStatus::Modified,
                    "@@ -1 +1 @@\n-struct Old;\n+pub fn new() {}\n",
                ),
                ReviewFile::new("notes.unknown", FileStatus::Added, "@@ -0,0 +1 @@\n+pub fn new() {}\n"),
            ],
            cx,
        )
    })
}

#[gpui_kit::test]
fn a_line_says_which_of_its_words_are_highlighted(cx: &mut TestAppContext) {
    init(cx);
    let state = cx.update(highlighted_review);
    cx.run_until_parked();
    cx.update(|cx| {
        let state = state.read(cx);
        let words = state.highlighted_words("src/cache.rs", Side::New, 1, cx);
        assert!(
            words.iter().any(|word| word == "pub") && words.iter().any(|word| word == "fn"),
            "a .rs line has its keywords highlighted: {words:?}"
        );
        assert_eq!(
            state.highlighted_words("notes.unknown", Side::New, 1, cx),
            Vec::<String>::new(),
            "a file without a grammar is plain"
        );
        // A removed line, on the old side.
        let old = state.highlighted_words("src/cache.rs", Side::Old, 1, cx);
        assert!(old.iter().any(|word| word == "struct"), "the removed line: {old:?}");
        // A line or a file the change does not show has none.
        assert_eq!(
            state.highlighted_words("src/cache.rs", Side::New, 9, cx),
            Vec::<String>::new()
        );
        assert_eq!(
            state.highlighted_words("src/missing.rs", Side::New, 1, cx),
            Vec::<String>::new()
        );
    });
}

#[gpui_kit::test]
fn a_file_named_for_its_language_is_painted_in_it(cx: &mut TestAppContext) {
    init(cx);
    let state = cx.update(|cx| {
        cx.new(|cx| {
            ReviewDiffState::new(
                [
                    ReviewFile::new(
                        "Cargo.lock",
                        FileStatus::Modified,
                        "@@ -1 +1 @@\n-version = \"2.7.4\"\n+version = \"2.7.5\"\n",
                    ),
                    ReviewFile::new(
                        "home/.zshrc",
                        FileStatus::Modified,
                        "@@ -1 +1 @@\n-export EDITOR=vi\n+export EDITOR=nvim\n",
                    ),
                ],
                cx,
            )
        })
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let state = state.read(cx);
        let lock = state.highlighted_words("Cargo.lock", Side::New, 1, cx);
        assert!(
            lock.iter().any(|word| word.contains("2.7.5")),
            "a TOML string: {lock:?}"
        );
        let zshrc = state.highlighted_words("home/.zshrc", Side::New, 1, cx);
        assert!(zshrc.iter().any(|word| word == "export"), "a shell keyword: {zshrc:?}");
    });
}

/// A lock file's long line beside a short one, in a narrow pane: wrapped or cut.
struct Wrapping {
    state: Entity<ReviewDiffState>,
    wrap: bool,
    split: bool,
}

const LONG_LINE_PATCH: &str = "diff --git a/package-lock.json b/package-lock.json\n\
--- a/package-lock.json\n\
+++ b/package-lock.json\n\
@@ -1,2 +1,2 @@\n\
-      \"integrity\": \"sha512-old\",\n\
+      \"integrity\": \"sha512-8Kz1Q9cX0b4mYt3rYQd6pHjVw3n2M7uS0aQe5Lr9VtWZk1Fh2Gx8Pc4Nd7Bb6Ys0Ej3Uo5Ti9Rw2Al1Mq7Hv4Jz8Ck==\",\n\
       \"dev\": true\n";

impl Render for Wrapping {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[expect(clippy::disallowed_methods, reason = "a narrow pane, in pixels")]
        let width = gpui_kit::px(420.);
        div().w(width).h_full().child(
            ReviewDiff::new("diff", &self.state, diff_labels())
                .split(self.split)
                .wrap_lines(self.wrap),
        )
    }
}

/// Where the code of the diff's rows is drawn, top to bottom, and their line numbers.
struct Rows {
    sources: Vec<gpui_kit::Bounds<gpui_kit::Pixels>>,
    numbers: Vec<gpui_kit::Bounds<gpui_kit::Pixels>>,
}

impl Rows {
    fn heights(&self) -> Vec<gpui_kit::Pixels> {
        self.sources.iter().map(|row| row.size.height).collect()
    }

    /// Every row one line high, in its column.
    fn assert_cut(&self) {
        let heights = self.heights();
        assert!(heights.len() >= 2, "the removed and the added line: {heights:?}");
        assert!(
            heights.windows(2).all(|pair| pair[0] == pair[1]),
            "one line each: {heights:?}"
        );
    }

    /// The long line takes several lines, its number on the first of them, one line high.
    fn assert_wrapped(&self) {
        let heights = self.heights();
        assert!(
            !heights.is_empty() && !self.numbers.is_empty(),
            "rows and line numbers drawn"
        );
        let shortest = heights.iter().copied().fold(heights[0], gpui_kit::Pixels::min);
        assert!(
            heights.iter().any(|height| *height >= shortest * 2.),
            "the long line takes several lines, its gutter beside all of them: {heights:?}"
        );
        for number in &self.numbers {
            assert!(
                number.size.height <= shortest,
                "a line's number is one line high: {number:?}"
            );
            assert!(
                self.sources.iter().any(|source| source.top() == number.top()),
                "a line's number sits on its first line: {number:?} beside {:?}",
                self.sources
            );
        }
    }
}

fn rows(cx: &mut VisualTestContext) -> Rows {
    for _ in 0..3 {
        cx.update(|window, cx| window.render_frame(cx));
        cx.run_until_parked();
    }
    cx.update(|window, _| {
        let bounds = |id: ElementId| {
            let mut rows: Vec<_> = window.find_all(id).into_iter().map(|row| row.bounds()).collect();
            rows.sort_by(|a, b| a.top().partial_cmp(&b.top()).expect("ordered"));
            rows
        };
        Rows {
            sources: bounds("source".into()),
            numbers: bounds(("line", 0usize).into()),
        }
    })
}

fn wrapping(cx: &mut TestAppContext, wrap: bool, split: bool) -> (Entity<Wrapping>, &mut VisualTestContext) {
    init(cx);
    cx.add_window_view(move |_, cx| Wrapping {
        state: cx.new(|cx| ReviewDiffState::new(patch_files(LONG_LINE_PATCH), cx)),
        wrap,
        split,
    })
}

#[gpui_kit::test]
fn a_long_line_is_cut_unless_lines_wrap(cx: &mut TestAppContext) {
    let (_, cx) = wrapping(cx, false, false);
    rows(cx).assert_cut();
}

#[gpui_kit::test]
fn a_long_line_is_cut_side_by_side_unless_lines_wrap(cx: &mut TestAppContext) {
    let (_, cx) = wrapping(cx, false, true);
    rows(cx).assert_cut();
}

#[gpui_kit::test]
fn a_long_line_wraps_in_the_unified_view(cx: &mut TestAppContext) {
    let (_, cx) = wrapping(cx, true, false);
    rows(cx).assert_wrapped();
}

#[gpui_kit::test]
fn a_long_line_wraps_in_the_split_view(cx: &mut TestAppContext) {
    let (_, cx) = wrapping(cx, true, true);
    rows(cx).assert_wrapped();
}

#[gpui_kit::test]
fn the_same_diff_wraps_then_cuts_its_lines_as_the_option_changes(cx: &mut TestAppContext) {
    let (view, cx) = wrapping(cx, false, false);
    let set = |cx: &mut VisualTestContext, wrap: bool| {
        view.update(cx, |view, cx| {
            view.wrap = wrap;
            cx.notify();
        });
    };
    rows(cx).assert_cut();
    set(cx, true);
    rows(cx).assert_wrapped();
    set(cx, false);
    rows(cx).assert_cut();
}

/// A folded thread as narrow as a side panel, started by a bot with a long name, resolved and
/// with a reply: its tag and count after the name.
struct LongThreadAuthor;

impl Render for LongThreadAuthor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("column")
            .test_support()
            .w(gargouille_ui::tokens::Width::Side)
            .child(
                ReviewThread::new("thread", "Thread on harness.rs line 87", thread_labels())
                    .comment(
                        Comment::new("t-0", "group_191354_bot_7efa53e22c1fdd8684781a8522a1658d")
                            .body(Label::new("Integration test for pr group passed")),
                    )
                    .comment(Comment::new("t-1", "Darksonn").body(Label::new("Thanks.")))
                    .excerpt("Integration test for pr group passed")
                    .resolved(true)
                    .collapsed(true)
                    .on_toggle(|_, _, _| {}),
            )
    }
}

#[gpui_kit::test]
fn a_folded_threads_long_author_gives_way_to_its_tag_and_count(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| LongThreadAuthor);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let column = window.find("column").bounds();
        let author = window.find(part("thread", "head-author")).bounds();
        for name in ["head-resolved", "head-count"] {
            let bounds = window.find(part("thread", name)).bounds();
            assert!(
                bounds.left() >= column.left() && bounds.right() <= column.right(),
                "{name} stays inside: {bounds:?} in {column:?}"
            );
            assert!(author.right() <= bounds.left(), "the name ends before {name}");
        }
    });
}
