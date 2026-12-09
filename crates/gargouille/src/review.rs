//! A pull or merge request's review, in a tab of its own (round 8, "code review B"), built from
//! the kit's review components: its files at the left (`FileTree`: a list or a tree, with what
//! the user has viewed), its changes file by file (`Diff`, one column or side by side, as the
//! head's `ViewSwitch` says) with the review threads and the user's drafts under each, the
//! commits it covers picked in the head (`CommitPicker`), and "Finish review" opening the review
//! being written (`FinishReview`: its drafts, a summary, a verdict).
//!
//! Everything is read through the bridge's [`ReviewModel`]; every write (a draft, a file viewed,
//! the review, a reply) goes through the engine, and comes back through the bridge.

use std::collections::BTreeSet;
use std::sync::Arc;

use gargouille_engine::{Engine, Origin};
use gargouille_model::{Action, ChangeRange, ItemKey, NewReviewDraft, ReviewDraft, ReviewThread, Side, Timestamp};
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use gargouille_ui::{
    Alert, AlertVariant, Button, ButtonVariant, Card, Comment, Commit, CommitPicker, CommitSelection, Diff, Empty,
    FileTree, FileTreeEvent, FileTreeState, FinishReview, IconName, Input, InputState, Label, PendingComment,
    Separator, Tag, TagVariant, Textarea, TextareaState, ViewSwitch, patch_rows,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, Role, ScrollHandle, SharedString, Subscription, Task,
    TestSupportExt as _, Window, div,
};

use crate::item::{full_time, short_time};
use crate::state::{Bridge, ChangesRead, ReviewFiles, ReviewModel};
use crate::text;

/// A line comment being written: on which file, which side, which line.
struct Composing {
    file: usize,
    path: String,
    side: Side,
    line: Entity<InputState>,
    body: Entity<TextareaState>,
}

/// A file's diff, its state the kit's: drawn as a `Diff` (an id, side by side or not, how many
/// rows), folded or unfolded.
struct FileDiff {
    draw: Box<dyn Fn(ElementId, bool, usize) -> Diff>,
    fold: Box<Fold>,
}

/// Folds a file's diff, or unfolds it.
type Fold = dyn Fn(bool, &mut App);

/// The diffs of the files read: one per file the source shows, made once per read.
struct Shown {
    files: Arc<ReviewFiles>,
    diffs: Vec<Option<FileDiff>>,
    /// Which files are folded: those viewed.
    folded: Vec<bool>,
    /// A diff prepares its lines off the main thread, then says so: drawn again.
    _diffs: Vec<Subscription>,
}

/// A review's tab.
pub struct ReviewPage {
    engine: Arc<Engine>,
    model: Entity<ReviewModel>,
    /// The files at the left.
    tree: Entity<FileTreeState>,
    shown: Option<Shown>,
    /// The old and the new side by side, or one column.
    split: bool,
    /// The changes' column, scrolled to a file opened in the tree.
    scroll: ScrollHandle,
    composing: Option<Composing>,
    editing: Option<(i64, Entity<TextareaState>)>,
    replying: Option<(String, Entity<TextareaState>)>,
    summary: Entity<TextareaState>,
    verdict: gargouille_ui::Verdict,
    /// Whether "Finish review" is open: closed once the review is sent.
    finishing: bool,
    /// The review was sent: its summary is emptied when next drawn (emptying a text wants
    /// its window).
    sent: bool,
    /// The write under way (a draft, a review, a reply): one at a time.
    writing: Option<Task<()>>,
    /// How the last write went, when it failed.
    said: Option<SharedString>,
    _model: Subscription,
    _tree: Subscription,
}

impl std::fmt::Debug for ReviewPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewPage").finish_non_exhaustive()
    }
}

impl ReviewPage {
    /// The review of `key`.
    pub fn new(bridge: &Entity<Bridge>, key: ItemKey, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let engine = Arc::clone(bridge.read(cx).engine());
        let model = bridge.update(cx, |bridge, cx| bridge.open_review(key, cx));
        let observe = cx.observe(&model, |page, _, cx| {
            page.follow(cx);
            cx.notify();
        });
        let tree = cx.new(|cx| FileTreeState::new([], cx));
        let heard = cx.subscribe(&tree, |page, _, event: &FileTreeEvent, cx| page.heard(event, cx));
        let summary = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(text("review.summary.placeholder"))
                .rows(3)
        });
        let mut page = Self {
            engine,
            model,
            tree,
            shown: None,
            split: true,
            scroll: ScrollHandle::new(),
            composing: None,
            editing: None,
            replying: None,
            summary,
            verdict: gargouille_ui::Verdict::Comment,
            finishing: false,
            sent: false,
            writing: None,
            said: None,
            _model: observe,
            _tree: heard,
        };
        page.follow(cx);
        page
    }

    /// The pull or merge request.
    #[must_use]
    pub fn key(&self, cx: &App) -> ItemKey {
        self.model.read(cx).key().clone()
    }

    /// Follows the model: the diffs of the files read (made once per read), the files at the
    /// left with what is viewed and commented, the viewed ones folded.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let ChangesRead::Read(files) = self.model.read(cx).changes().clone() else {
            return;
        };
        if self
            .shown
            .as_ref()
            .is_none_or(|shown| !Arc::ptr_eq(&shown.files, &files))
        {
            let mut observed = Vec::new();
            let mut diffs = Vec::with_capacity(files.patches.len());
            for (patch, file) in files.patches.iter().zip(&files.changes.files) {
                let Some(patch) = patch else {
                    diffs.push(None);
                    continue;
                };
                let state = Diff::state(patch, cx);
                observed.push(cx.observe(&state, |_, _, cx| cx.notify()));
                let (drawn, folded, file_path) = (state.clone(), state, file.path.clone());
                diffs.push(Some(FileDiff {
                    draw: Box::new(move |id, split, rows| Diff::new(id, &drawn).split(split).lines(rows)),
                    fold: Box::new(move |fold, cx| {
                        folded.update(cx, |diff, cx| diff.set_file_collapsed(file_path.as_str(), fold, cx));
                    }),
                }));
            }
            self.shown = Some(Shown {
                folded: vec![false; files.changes.files.len()],
                files: Arc::clone(&files),
                diffs,
                _diffs: observed,
            });
        }
        let model = self.model.read(cx);
        let mut listed = Vec::with_capacity(files.changes.files.len());
        let mut viewed = Vec::with_capacity(files.changes.files.len());
        for (index, file) in files.changes.files.iter().enumerate() {
            let version = files.versions.get(index).map_or("", String::as_str);
            let seen = model.is_viewed(&file.path, version);
            let comments = files
                .changes
                .threads
                .iter()
                .filter(|thread| thread.path == file.path)
                .count()
                + model.drafts().iter().filter(|draft| draft.path == file.path).count();
            listed.push(
                gargouille_ui::ChangedFile::new(
                    file.path.clone(),
                    usize::try_from(file.added).unwrap_or(usize::MAX),
                    usize::try_from(file.removed).unwrap_or(usize::MAX),
                )
                .comments(comments)
                .viewed(seen),
            );
            viewed.push(seen);
        }
        if self.tree.read(cx).files() != listed.as_slice() {
            self.tree.update(cx, |tree, cx| tree.set_files(listed, cx));
        }
        let Some(shown) = &mut self.shown else { return };
        for (index, seen) in viewed.into_iter().enumerate() {
            if shown.folded[index] == seen {
                continue;
            }
            shown.folded[index] = seen;
            if let Some(diff) = &shown.diffs[index] {
                (diff.fold)(seen, cx);
            }
        }
    }

    /// What the files at the left ask: show a file's change, mark it viewed or not.
    fn heard(&mut self, event: &FileTreeEvent, cx: &mut Context<Self>) {
        let Some(shown) = &self.shown else { return };
        let files = Arc::clone(&shown.files);
        let index_of = |path: &str| files.changes.files.iter().position(|file| file.path == path);
        match event {
            FileTreeEvent::Open(path) => {
                if let Some(index) = index_of(path) {
                    self.scroll.scroll_to_item(index);
                    cx.notify();
                }
            }
            FileTreeEvent::Viewed { path, viewed } => {
                let Some(index) = index_of(path) else { return };
                let version = viewed.then(|| files.versions.get(index).cloned().unwrap_or_default());
                self.set_viewed(path.to_string(), version, cx);
            }
        }
    }

    /// Runs `write` (an engine call) as the page's one write; a failure is said.
    fn write<T: 'static>(
        &mut self,
        write: impl Future<Output = gargouille_engine::Result<T>> + 'static,
        then: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
        cx: &mut Context<Self>,
    ) {
        self.said = None;
        self.writing = Some(cx.spawn(async move |page, cx| {
            let outcome = write.await;
            let _ = page.update(cx, |page, cx| {
                page.writing = None;
                match outcome {
                    Ok(value) => then(page, value, cx),
                    Err(error) => page.said = Some(error.to_string().into()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Starts a line comment on file `file`.
    fn compose(&mut self, file: usize, path: String, window: &mut Window, cx: &mut Context<Self>) {
        let line = cx.new(|cx| InputState::new(window, cx).placeholder(text("review.draft.line.placeholder")));
        let body = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(text("review.draft.placeholder"))
                .rows(3)
        });
        self.composing = Some(Composing {
            file,
            path,
            side: Side::New,
            line,
            body,
        });
        cx.notify();
    }

    /// Keeps the line comment written as a draft.
    fn save_draft(&mut self, cx: &mut Context<Self>) {
        let Some(composing) = &self.composing else { return };
        let body = composing.body.read(cx).value().trim().to_owned();
        let Ok(line) = composing.line.read(cx).value().trim().parse::<u32>() else {
            self.said = Some(text("review.draft.line.invalid"));
            cx.notify();
            return;
        };
        let draft = NewReviewDraft {
            item: self.key(cx),
            path: composing.path.clone(),
            side: composing.side,
            start_line: None,
            line,
            body,
        };
        let add = self.engine.add_review_draft(draft);
        self.write(add, |page, _, _| page.composing = None, cx);
    }

    /// Starts editing draft `draft`.
    fn edit(&mut self, draft: &ReviewDraft, window: &mut Window, cx: &mut Context<Self>) {
        let body = draft.body.clone();
        let state = cx.new(|cx| TextareaState::new(window, cx).rows(3).default_value(body));
        self.editing = Some((draft.id, state));
        cx.notify();
    }

    /// Keeps the draft being edited.
    fn save_edit(&mut self, cx: &mut Context<Self>) {
        let Some((id, state)) = &self.editing else { return };
        let body = state.read(cx).value().trim().to_owned();
        let edit = self.engine.edit_review_draft(*id, body);
        self.write(edit, |page, _, _| page.editing = None, cx);
    }

    /// Starts a reply in thread `thread`.
    fn reply(&mut self, thread: String, window: &mut Window, cx: &mut Context<Self>) {
        let state = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(text("review.reply.placeholder"))
                .rows(3)
        });
        self.replying = Some((thread, state));
        cx.notify();
    }

    /// Sends the reply written.
    fn send_reply(&mut self, cx: &mut Context<Self>) {
        let Some((thread, state)) = &self.replying else { return };
        let body = state.read(cx).value().trim().to_owned();
        if body.is_empty() {
            return;
        }
        let action = Action::Reply {
            thread: thread.clone(),
            body,
        };
        let send = self.engine.perform(self.key(cx), action, Origin::Click);
        let model = self.model.clone();
        self.write(
            send,
            move |page, _, cx| {
                page.replying = None;
                // The thread as the source has it now.
                model.update(cx, ReviewModel::read_changes);
            },
            cx,
        );
    }

    /// Submits the review: `verdict`, the summary, the drafts, on the head read.
    fn submit(&mut self, verdict: gargouille_ui::Verdict, cx: &mut Context<Self>) {
        let ChangesRead::Read(files) = self.model.read(cx).changes() else {
            return;
        };
        let head = Some(files.changes.head.clone()).filter(|head| !head.is_empty());
        let verdict = match verdict {
            gargouille_ui::Verdict::Comment => gargouille_model::Verdict::Comment,
            gargouille_ui::Verdict::Approve => gargouille_model::Verdict::Approve,
            gargouille_ui::Verdict::RequestChanges => gargouille_model::Verdict::RequestChanges,
        };
        let body = self.summary.read(cx).value().trim().to_owned();
        let submit = self.engine.submit_review(self.key(cx), verdict, body, head);
        let model = self.model.clone();
        self.write(
            submit,
            move |page, _, cx| {
                page.finishing = false;
                page.verdict = gargouille_ui::Verdict::Comment;
                page.sent = true;
                model.update(cx, ReviewModel::read_changes);
            },
            cx,
        );
    }

    /// Forgets the review being written: its drafts and its summary.
    fn discard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let discarding = self.engine.discard_review_drafts(self.key(cx));
        self.summary.update(cx, |summary, cx| summary.set_value("", window, cx));
        self.write(discarding, |_, _, _| {}, cx);
    }

    /// Marks file `path` viewed in `version`, or not.
    fn set_viewed(&mut self, path: String, version: Option<String>, cx: &mut Context<Self>) {
        let set = self.engine.set_file_viewed(self.key(cx), path, version);
        self.write(set, |_, (), _| {}, cx);
    }

    /// What the head shows at its end: the commits covered, one column or side by side, Finish
    /// review.
    pub fn head_trailing(page: &Entity<Self>, cx: &App) -> Vec<AnyElement> {
        let this = page.read(cx);
        let model = this.model.read(cx);
        let mut trailing = Vec::new();
        if let ChangesRead::Read(files) = model.changes() {
            trailing.push(commit_picker(page, files, model.range()).into_any_element());
        }
        let mode = page.downgrade();
        trailing.push(
            ViewSwitch::new("review-mode", text("review.mode"))
                .view(text("review.mode.unified"))
                .view(text("review.mode.split"))
                .selected(usize::from(this.split))
                .size(ControlSize::Sm)
                .on_select(move |index, _, cx| {
                    let _ = mode.update(cx, |page, cx| {
                        page.split = *index == 1;
                        cx.notify();
                    });
                })
                .into_any_element(),
        );
        let pending: Vec<PendingComment> = model
            .drafts()
            .iter()
            .map(|draft| PendingComment::new(format!("{}:{}", file_name(&draft.path), draft.line), draft.body.clone()))
            .collect();
        let (open, verdict, submit, discard) = (page.downgrade(), page.downgrade(), page.downgrade(), page.downgrade());
        trailing.push(
            FinishReview::new("review-finish", &this.summary)
                .pending(pending)
                .verdict(this.verdict)
                .submitting(this.finishing && this.writing.is_some())
                .open(this.finishing)
                .on_open_change(move |shown, _, cx| {
                    let _ = open.update(cx, |page, cx| {
                        page.finishing = *shown;
                        cx.notify();
                    });
                })
                .on_verdict(move |chosen, _, cx| {
                    let _ = verdict.update(cx, |page, cx| {
                        page.verdict = *chosen;
                        cx.notify();
                    });
                })
                .on_submit(move |chosen, _, cx| {
                    let _ = submit.update(cx, |page, cx| page.submit(*chosen, cx));
                })
                .on_discard(move |window, cx| {
                    let _ = discard.update(cx, |page, cx| page.discard(window, cx));
                })
                .into_any_element(),
        );
        trailing
    }

    /// File `index`: its diff (folded when viewed), its threads and drafts, where a line comment
    /// is written.
    fn file_part(&self, files: &ReviewFiles, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let file = &files.changes.files[index];
        let shown = self.shown.as_ref();
        let state = shown.and_then(|shown| shown.diffs.get(index)).and_then(Option::as_ref);
        let folded = shown.is_some_and(|shown| shown.folded.get(index).copied().unwrap_or(false));
        let diff = match (state, files.patches.get(index).cloned().flatten()) {
            (Some(state), Some(patch)) => {
                // Folded, its file's bar alone (taller than a line).
                let rows = if folded { 2 } else { patch_rows(&patch, self.split) };
                div()
                    .id(ElementId::Name(format!("review-diff-{index}").into()))
                    .test_support()
                    .role(Role::Group)
                    .aria_label(text("review.changes"))
                    .child((state.draw)(
                        ElementId::Name(format!("review-diff-{index}-lines").into()),
                        self.split,
                        rows,
                    ))
                    .into_any_element()
            }
            _ => div()
                .flex()
                .flex_col()
                .gap(Space::Xxs)
                .child(
                    Label::new(file.path.clone())
                        .id(ElementId::Name(format!("review-path-{index}").into()))
                        .typography(Typography::Mono),
                )
                .child(
                    Label::secondary(text("review.not_shown"))
                        .id(ElementId::Name(format!("review-not-shown-{index}").into())),
                )
                .into_any_element(),
        };
        let mut threads: Vec<&ReviewThread> = files
            .changes
            .threads
            .iter()
            .filter(|thread| thread.path == file.path)
            .collect();
        // On their lines first, in order; the outdated ones after.
        threads.sort_by_key(|thread| (thread.outdated, thread.line.unwrap_or(u32::MAX)));
        let drafts: Vec<ReviewDraft> = model
            .drafts()
            .iter()
            .filter(|draft| draft.path == file.path)
            .cloned()
            .collect();
        let threads: Vec<_> = threads.into_iter().map(|thread| self.thread(thread, cx)).collect();
        let drafts: Vec<_> = drafts.iter().map(|draft| self.draft(draft, cx)).collect();
        let weak = cx.entity().downgrade();
        let path = file.path.clone();
        let comment = Button::new(
            ElementId::Name(format!("review-comment-{index}").into()),
            text("review.comment"),
        )
        .leading_icon(IconName::MessageSquare)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .on_click(move |_, window, cx| {
            let path = path.clone();
            let _ = weak.update(cx, |page, cx| page.compose(index, path, window, cx));
        });
        div()
            .id(ElementId::Name(format!("review-file-{index}").into()))
            .test_support()
            .role(Role::Group)
            .aria_label(file.path.clone())
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .pb(Space::Lg)
            .child(diff)
            .children(threads)
            .children(drafts)
            .child(match &self.composing {
                Some(composing) if composing.file == index => self.composer(composing, cx).into_any_element(),
                _ => div().flex().child(comment).into_any_element(),
            })
            .into_any_element()
    }

    /// A review thread: where it is, its comments, Reply.
    #[allow(clippy::too_many_lines, reason = "a thread, top to bottom")]
    fn thread(&self, thread: &ReviewThread, cx: &mut Context<Self>) -> AnyElement {
        let id = thread.id.clone();
        let now = Timestamp::now();
        let comments = thread.comments.iter().enumerate().map(|(index, comment)| {
            let view = Comment::new(
                ElementId::Name(format!("review-thread-{id}-{index}").into()),
                comment.author.clone(),
            )
            .size(ControlSize::Sm)
            .time(gargouille_ui::RelativeTime::new(
                ElementId::Name(format!("review-thread-{id}-{index}-time").into()),
                short_time(comment.at, now),
                full_time(comment.at),
            ))
            .body(
                Label::new(comment.body.clone())
                    .id(ElementId::Name(format!("review-thread-{id}-{index}-body").into()))
                    .typography(Typography::Sm),
            );
            if comment.author_is_bot {
                view.role(text("comment.bot"))
            } else {
                view
            }
        });
        let weak = cx.entity().downgrade();
        let replying = self
            .replying
            .as_ref()
            .filter(|(thread, _)| *thread == id)
            .map(|(_, state)| state.clone());
        let reply_to = id.clone();
        let tail = match replying {
            Some(state) => self.writer(
                "review-reply",
                &state,
                text("review.reply"),
                text("review.reply.send"),
                cx.listener(|page, _, _, cx| page.send_reply(cx)),
                cx.listener(|page, _, _, cx| {
                    page.replying = None;
                    cx.notify();
                }),
            ),
            None => div().flex().child(
                Button::new(
                    ElementId::Name(format!("review-thread-{id}-reply").into()),
                    text("review.reply"),
                )
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| {
                    let thread = reply_to.clone();
                    let _ = weak.update(cx, |page, cx| page.reply(thread, window, cx));
                }),
            ),
        };
        let at = lines_said(thread.side, thread.start_line, thread.line);
        div()
            .id(ElementId::Name(format!("review-thread-{id}").into()))
            .test_support()
            .role(Role::Group)
            .aria_label(at.clone())
            .mx(Space::Md)
            .child(
                Card::new(ElementId::Name(format!("review-thread-{id}-card").into()))
                    .label(text("review.thread"))
                    .flex()
                    .flex_col()
                    .gap(Space::Sm)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .child(
                                Label::secondary(at)
                                    .id(ElementId::Name(format!("review-thread-{id}-at").into()))
                                    .typography(Typography::Xs),
                            )
                            .when(thread.outdated, |row| {
                                row.child(
                                    Tag::new(
                                        ElementId::Name(format!("review-thread-{id}-outdated").into()),
                                        text("review.outdated"),
                                    )
                                    .size(ControlSize::Sm),
                                )
                            })
                            .when(thread.resolved, |row| {
                                row.child(
                                    Tag::new(
                                        ElementId::Name(format!("review-thread-{id}-resolved").into()),
                                        text("review.resolved"),
                                    )
                                    .variant(TagVariant::Success)
                                    .size(ControlSize::Sm),
                                )
                            }),
                    )
                    .children(comments)
                    .child(tail),
            )
            .into_any_element()
    }

    /// A draft: the user's comment, not sent yet; Edit, Delete.
    fn draft(&self, draft: &ReviewDraft, cx: &mut Context<Self>) -> AnyElement {
        let id = draft.id;
        let editing = self
            .editing
            .as_ref()
            .filter(|(editing, _)| *editing == id)
            .map(|(_, state)| state.clone());
        let body = if let Some(state) = editing {
            self.writer(
                "review-edit",
                &state,
                text("review.draft"),
                text("review.draft.save"),
                cx.listener(|page, _, _, cx| page.save_edit(cx)),
                cx.listener(|page, _, _, cx| {
                    page.editing = None;
                    cx.notify();
                }),
            )
            .into_any_element()
        } else {
            let (edit, delete) = (cx.entity().downgrade(), cx.entity().downgrade());
            let shown = draft.clone();
            let engine = Arc::clone(&self.engine);
            Comment::new(
                ElementId::Name(format!("review-draft-{id}-comment").into()),
                text("review.you"),
            )
            .size(ControlSize::Sm)
            .role(text("review.pending.role"))
            .body(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::Xs)
                    .child(
                        Label::new(draft.body.clone())
                            .id(ElementId::Name(format!("review-draft-{id}-body").into()))
                            .typography(Typography::Sm),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(Space::Sm)
                            .child(
                                Button::new(
                                    ElementId::Name(format!("review-draft-{id}-edit").into()),
                                    text("review.draft.edit"),
                                )
                                .variant(ButtonVariant::Ghost)
                                .size(ControlSize::Sm)
                                .on_click(move |_, window, cx| {
                                    let _ = edit.update(cx, |page, cx| page.edit(&shown, window, cx));
                                }),
                            )
                            .child(
                                Button::new(
                                    ElementId::Name(format!("review-draft-{id}-delete").into()),
                                    text("review.draft.delete"),
                                )
                                .variant(ButtonVariant::Ghost)
                                .size(ControlSize::Sm)
                                .on_click(move |_, _, cx| {
                                    let deleting = engine.delete_review_draft(id);
                                    let _ = delete.update(cx, |page, cx| page.write(deleting, |_, _, _| {}, cx));
                                }),
                            ),
                    ),
            )
            .into_any_element()
        };
        let at = lines_said(draft.side, draft.start_line, Some(draft.line));
        div()
            .id(ElementId::Name(format!("review-draft-{id}").into()))
            .test_support()
            .role(Role::Group)
            .aria_label(at.clone())
            .mx(Space::Md)
            .child(
                Card::new(ElementId::Name(format!("review-draft-{id}-card").into()))
                    .label(text("review.draft"))
                    .flex()
                    .flex_col()
                    .gap(Space::Xxs)
                    .child(
                        Label::secondary(at)
                            .id(ElementId::Name(format!("review-draft-{id}-at").into()))
                            .typography(Typography::Xs),
                    )
                    .child(body),
            )
            .into_any_element()
    }

    /// Where a line comment is written: its side, its line, its text.
    fn composer(&self, composing: &Composing, cx: &mut Context<Self>) -> AnyElement {
        let weak = cx.entity().downgrade();
        let side = ViewSwitch::new("review-draft-side", text("review.draft.side"))
            .view(text("review.side.old"))
            .view(text("review.side.new"))
            .selected(usize::from(composing.side == Side::New))
            .size(ControlSize::Sm)
            .on_select(move |index, _, cx| {
                let _ = weak.update(cx, |page, cx| {
                    if let Some(composing) = &mut page.composing {
                        composing.side = if *index == 1 { Side::New } else { Side::Old };
                    }
                    cx.notify();
                });
            });
        div()
            .id("review-draft-form")
            .test_support()
            .role(Role::Form)
            .aria_label(text("review.draft"))
            .ml(Space::Md)
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .child(div().flex().items_end().gap(Space::Sm).child(side).child(
                Input::new("review-draft-line", &composing.line, text("review.draft.line")).size(ControlSize::Sm),
            ))
            .child(self.writer(
                "review-draft",
                &composing.body,
                text("review.draft"),
                text("review.draft.save"),
                cx.listener(|page, _, _, cx| page.save_draft(cx)),
                cx.listener(|page, _, _, cx| {
                    page.composing = None;
                    cx.notify();
                }),
            ))
            .into_any_element()
    }

    /// A text being written (`{id}-body`), what it is for (`{id}-save` or `{id}-send`) and Cancel.
    fn writer(
        &self,
        id: &'static str,
        state: &Entity<TextareaState>,
        label: SharedString,
        action: SharedString,
        on_action: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
        on_cancel: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static,
    ) -> gpui_kit::Div {
        let act = if id == "review-reply" { "send" } else { "save" };
        div()
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .child(Textarea::new(
                ElementId::Name(format!("{id}-body").into()),
                state,
                label,
            ))
            .child(
                div()
                    .flex()
                    .gap(Space::Sm)
                    .child(
                        Button::new(ElementId::Name(format!("{id}-{act}").into()), action)
                            .variant(ButtonVariant::Primary)
                            .size(ControlSize::Sm)
                            .loading(self.writing.is_some())
                            .on_click(on_action),
                    )
                    .child(
                        Button::new(ElementId::Name(format!("{id}-cancel").into()), text("review.cancel"))
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .on_click(on_cancel),
                    ),
            )
    }
}

/// The commits the review covers, picked under its button: all of them, or a run of them (the
/// source reads a range: from the first picked to the last).
fn commit_picker(page: &Entity<ReviewPage>, files: &ReviewFiles, range: &ChangeRange) -> CommitPicker {
    let now = Timestamp::now();
    let commits = &files.changes.commits;
    let index = |sha: &str| commits.iter().position(|commit| commit.sha == sha);
    let selection = match range {
        ChangeRange::All => CommitSelection::All,
        ChangeRange::Commits { first, last } => match (index(first), index(last)) {
            (Some(first), Some(last)) if first <= last => CommitSelection::Some((first..=last).collect()),
            _ => CommitSelection::All,
        },
    };
    let shas: Vec<String> = commits.iter().map(|commit| commit.sha.clone()).collect();
    let page = page.downgrade();
    CommitPicker::new(
        "review-commits",
        commits
            .iter()
            .map(|commit| {
                Commit::new(
                    commit.short_sha().to_owned(),
                    commit.title.clone(),
                    commit.at.map_or_else(SharedString::default, |at| short_time(at, now)),
                )
            })
            .collect::<Vec<_>>(),
    )
    .selection(selection)
    .size(ControlSize::Sm)
    .on_change(move |selection, _, cx| {
        let range = range_of(selection, &shas);
        let _ = page.update(cx, |page, cx| {
            page.model.update(cx, |model, cx| model.set_range(range, cx));
        });
    })
}

/// The range a selection of the commits `shas` reads: all of them, or from the first picked to
/// the last.
fn range_of(selection: &CommitSelection, shas: &[String]) -> ChangeRange {
    let picked: BTreeSet<usize> = selection.commits(shas.len(), None);
    match (picked.first(), picked.last()) {
        (Some(&first), Some(&last)) if picked.len() < shas.len() => ChangeRange::Commits {
            first: shas[first].clone(),
            last: shas[last].clone(),
        },
        _ => ChangeRange::All,
    }
}

/// Where comments are: "Line 12", "Lines 4–6", before the change "(before)".
fn lines_said(side: Side, start: Option<u32>, line: Option<u32>) -> SharedString {
    let at = match (start, line) {
        (_, None) => text("review.line.gone"),
        (Some(start), Some(line)) if start < line => rust_i18n::t!("review.lines", start = start, end = line)
            .into_owned()
            .into(),
        (_, Some(line)) => rust_i18n::t!("review.line", line = line).into_owned().into(),
    };
    match side {
        Side::New => at,
        Side::Old => rust_i18n::t!("review.before", at = at).into_owned().into(),
    }
}

/// The name of `path`'s file.
fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

impl Render for ReviewPage {
    #[allow(clippy::too_many_lines, reason = "the tab, top to bottom")]
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.sent) {
            self.summary.update(cx, |summary, cx| summary.set_value("", window, cx));
        }
        let changes = self.model.read(cx).changes().clone();
        let body = match changes {
            ChangesRead::Reading => Label::secondary(text("review.reading"))
                .id("review-reading")
                .into_any_element(),
            ChangesRead::Failed(why) => div()
                .id("review-failed")
                .test_support()
                .role(Role::Alert)
                .aria_label(why.clone())
                .p(Space::Md)
                .child(Alert::new("review-failed-alert", AlertVariant::Destructive, why))
                .into_any_element(),
            ChangesRead::Read(files) if files.changes.files.is_empty() => {
                Empty::new("review-none", IconName::FileDiff, text("review.none")).into_any_element()
            }
            ChangesRead::Read(files) => {
                let left_out = files.changes.files_left_out.map(|left_out| {
                    let shown = files.changes.files.len();
                    let said = left_out
                        .total
                        .map_or_else(
                            || rust_i18n::t!("review.left_out", shown = shown),
                            |total| rust_i18n::t!("review.left_out_of", shown = shown, total = total),
                        )
                        .into_owned();
                    div()
                        .id("review-left-out")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(said.clone())
                        .px(Space::Md)
                        .pt(Space::Md)
                        .child(Alert::new("review-left-out-alert", AlertVariant::Warning, said))
                });
                // A write that failed (the review refused): said above the changes.
                let said = self.said.clone().map(|said| {
                    div()
                        .id("review-said")
                        .test_support()
                        .role(Role::Alert)
                        .aria_label(said.clone())
                        .px(Space::Md)
                        .pt(Space::Md)
                        .child(Alert::new("review-said-alert", AlertVariant::Destructive, said))
                });
                let parts: Vec<_> = (0..files.changes.files.len())
                    .map(|index| self.file_part(&files, index, cx))
                    .collect();
                div()
                    .size_full()
                    .flex()
                    .child(
                        div()
                            .w(Width::Side)
                            .flex_shrink_0()
                            .h_full()
                            .p(Space::Md)
                            .flex()
                            .flex_col()
                            .child(
                                FileTree::new("review-files", &self.tree)
                                    .title(text("review.files"))
                                    .flex_1(),
                            ),
                    )
                    .child(Separator::vertical())
                    .child(
                        div()
                            .id("review-changes")
                            .test_support()
                            .role(Role::Region)
                            .aria_label(text("review.changes"))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .children(left_out)
                            .children(said)
                            .child(
                                div()
                                    .id("review-parts")
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.scroll)
                                    .p(Space::Md)
                                    .flex()
                                    .flex_col()
                                    .gap(Space::Sm)
                                    .children(parts),
                            ),
                    )
                    .into_any_element()
            }
        };
        div()
            .id("review")
            .test_support()
            .role(Role::Region)
            .aria_label(text("review.label"))
            .size_full()
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_files_name_is_after_its_last_slash() {
        assert_eq!(file_name("src/runtime/task.rs"), "task.rs");
        assert_eq!(file_name("README.md"), "README.md");
    }

    #[test]
    fn commits_picked_are_read_from_the_first_to_the_last() {
        let shas: Vec<String> = ["a", "b", "c", "d"].map(str::to_owned).to_vec();
        assert_eq!(range_of(&CommitSelection::All, &shas), ChangeRange::All);
        let range = |first: &str, last: &str| ChangeRange::Commits {
            first: first.into(),
            last: last.into(),
        };
        assert_eq!(range_of(&CommitSelection::Some([1].into()), &shas), range("b", "b"));
        // The source reads a range: a gap is read too.
        assert_eq!(range_of(&CommitSelection::Some([0, 2].into()), &shas), range("a", "c"));
        assert_eq!(
            range_of(&CommitSelection::Some([0, 1, 2, 3].into()), &shas),
            ChangeRange::All
        );
    }
}
