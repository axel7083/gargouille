//! A pull or merge request's review, in a tab of its own (round 8, "code review B"): its files
//! at the left (a list or a tree, with what the user has viewed), its changes file by file with
//! the review threads and the user's drafts under each, the commits it covers picked in the head,
//! and "Finish review" opening the review being written (its drafts, a summary, a verdict).
//!
//! Everything is read through the bridge's [`ReviewModel`]; every write (a draft, a file viewed,
//! the review, a reply) goes through the engine, and comes back through the bridge.

use std::sync::Arc;

use gargouille_engine::{Engine, Origin};
use gargouille_model::{
    Action, ChangeRange, ItemKey, NewReviewDraft, ReviewDraft, ReviewThread, Side, Timestamp, Verdict,
};
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use gargouille_ui::{
    Alert, AlertVariant, Button, ButtonVariant, Card, Checkbox, Comment, DiffStat, DropdownMenu, Empty, IconName,
    Input, InputState, Label, Menu, MenuItem, Popover, Progress, RadioGroup, Separator, Tab, TabBar, TabVariant, Tag,
    TagVariant, Textarea, TextareaState,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, ElementId, Entity, Role, SharedString, Subscription, Task, TestSupportExt as _,
    WeakEntity, Window, div,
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

/// A review's tab.
pub struct ReviewPage {
    engine: Arc<Engine>,
    model: Entity<ReviewModel>,
    /// The verdicts its source offers, in its order.
    verdicts: Vec<Verdict>,
    tree: bool,
    composing: Option<Composing>,
    editing: Option<(i64, Entity<TextareaState>)>,
    replying: Option<(String, Entity<TextareaState>)>,
    summary: Entity<TextareaState>,
    verdict: usize,
    /// The write under way (a draft, a review, a reply): one at a time.
    writing: Option<Task<()>>,
    /// How the last write went, when it failed.
    said: Option<SharedString>,
    _model: Subscription,
}

impl std::fmt::Debug for ReviewPage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewPage").finish_non_exhaustive()
    }
}

impl ReviewPage {
    /// The review of `key`, offering the verdicts its source offers (`actions`, as the item's).
    pub fn new(
        bridge: &Entity<Bridge>,
        key: ItemKey,
        actions: &[Action],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let engine = Arc::clone(bridge.read(cx).engine());
        let model = bridge.update(cx, |bridge, cx| bridge.open_review(key, cx));
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        let mut verdicts: Vec<Verdict> = actions
            .iter()
            .filter_map(|action| match action {
                Action::Review { verdict, .. } => Some(*verdict),
                _ => None,
            })
            .collect();
        verdicts.dedup();
        if verdicts.is_empty() {
            verdicts.push(Verdict::Comment);
        }
        let summary = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(text("review.summary.placeholder"))
                .rows(3)
        });
        Self {
            engine,
            model,
            verdicts,
            tree: true,
            composing: None,
            editing: None,
            replying: None,
            summary,
            verdict: 0,
            writing: None,
            said: None,
            _model: observe,
        }
    }

    /// The pull or merge request.
    #[must_use]
    pub fn key(&self, cx: &App) -> ItemKey {
        self.model.read(cx).key().clone()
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

    /// Submits the review: the verdict chosen, the summary, the drafts, on the head read.
    fn submit(&mut self, cx: &mut Context<Self>) {
        let ChangesRead::Read(files) = self.model.read(cx).changes() else {
            return;
        };
        let head = Some(files.changes.head.clone()).filter(|head| !head.is_empty());
        let verdict = self.verdicts.get(self.verdict).copied().unwrap_or(Verdict::Comment);
        let body = self.summary.read(cx).value().trim().to_owned();
        let submit = self.engine.submit_review(self.key(cx), verdict, body, head);
        let model = self.model.clone();
        self.write(
            submit,
            move |_, _, cx| {
                model.update(cx, ReviewModel::read_changes);
            },
            cx,
        );
    }

    /// Marks file `path` viewed in `version`, or not.
    fn set_viewed(&mut self, path: String, version: Option<String>, cx: &mut Context<Self>) {
        let set = self.engine.set_file_viewed(self.key(cx), path, version);
        self.write(set, |_, (), _| {}, cx);
    }

    /// What the head shows at its end: the commits covered, Finish review.
    pub fn head_trailing(page: &Entity<Self>, cx: &App) -> Vec<AnyElement> {
        let this = page.read(cx);
        let model = this.model.read(cx);
        let weak = page.downgrade();
        let mut trailing = Vec::new();
        if let ChangesRead::Read(files) = model.changes() {
            trailing.push(commits_menu(&weak, files, model.range()).into_any_element());
        }
        let pending = model.drafts().len();
        let finish = Button::new(
            "review-finish",
            rust_i18n::t!("review.finish", count = pending).into_owned(),
        )
        .variant(ButtonVariant::Primary)
        .size(ControlSize::Sm);
        let form = page.clone();
        trailing.push(
            Popover::new("review-finish-popover", finish, move |_, cx| {
                form.read(cx).finish_form(&form.downgrade(), cx).into_any_element()
            })
            .into_any_element(),
        );
        trailing
    }

    /// The review being written: its drafts, a summary, the verdict, Submit and Discard.
    fn finish_form(&self, weak: &WeakEntity<Self>, cx: &App) -> AnyElement {
        let drafts = self.model.read(cx).drafts();
        let listed = drafts.iter().map(|draft| {
            let at = format!("{}:{}", file_name(&draft.path), draft.line);
            div()
                .flex()
                .items_center()
                .gap(Space::Xs)
                .child(
                    Label::new(at)
                        .id(ElementId::Name(format!("review-pending-{}", draft.id).into()))
                        .typography(Typography::Mono),
                )
                .child(
                    Label::secondary(draft.body.clone())
                        .id(ElementId::Name(format!("review-pending-{}-text", draft.id).into()))
                        .truncate(),
                )
        });
        let verdicts = self.verdicts.iter().fold(
            RadioGroup::new("review-verdict", text("review.verdict")),
            |group, verdict| group.option(verdict_said(*verdict)),
        );
        let (submit, discard) = (weak.clone(), weak.clone());
        let pick = weak.clone();
        let key = self.model.read(cx).key().clone();
        let engine = Arc::clone(&self.engine);
        div()
            .id("review-finish-form")
            .test_support()
            .role(Role::Form)
            .aria_label(text("review.yours"))
            .w(Width::Margin)
            .p(Space::Md)
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        Label::new(text("review.yours"))
                            .id("review-yours")
                            .font_weight(gpui_kit::FontWeight::MEDIUM)
                            .flex_1(),
                    )
                    .child(
                        Tag::new(
                            "review-pending-count",
                            rust_i18n::t!("review.pending", count = drafts.len()).into_owned(),
                        )
                        .variant(TagVariant::Warning)
                        .size(ControlSize::Sm),
                    ),
            )
            .children(listed)
            .child(Textarea::new("review-summary", &self.summary, text("review.summary")))
            .child(
                verdicts
                    .selected(Some(self.verdict))
                    .on_change(move |index: &usize, _, cx| {
                        let _ = pick.update(cx, |page, cx| {
                            page.verdict = *index;
                            cx.notify();
                        });
                    }),
            )
            .children(
                self.said
                    .clone()
                    .map(|said| Alert::new("review-said", AlertVariant::Destructive, said)),
            )
            .child(
                div()
                    .flex()
                    .gap(Space::Sm)
                    .child(
                        Button::new("review-submit", text("review.submit"))
                            .variant(ButtonVariant::Primary)
                            .size(ControlSize::Sm)
                            .loading(self.writing.is_some())
                            .on_click(move |_, _, cx| {
                                let _ = submit.update(cx, |page, cx| page.submit(cx));
                            }),
                    )
                    .child(
                        Button::new("review-discard", text("review.discard"))
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm)
                            .disabled(drafts.is_empty())
                            .on_click(move |_, _, cx| {
                                let discarding = engine.discard_review_drafts(key.clone());
                                let _ = discard.update(cx, |page, cx| page.write(discarding, |_, _, _| {}, cx));
                            }),
                    ),
            )
            .into_any_element()
    }

    /// The files at the left: how many are viewed, a list or a tree, each with its counts.
    #[allow(clippy::too_many_lines, reason = "the files' part, top to bottom")]
    fn files_panel(&self, files: &ReviewFiles, cx: &mut Context<Self>) -> gpui_kit::Div {
        let model = self.model.read(cx);
        let total = files.changes.files.len();
        let viewed = files
            .changes
            .files
            .iter()
            .zip(&files.versions)
            .filter(|(file, version)| model.is_viewed(&file.path, version))
            .count();
        let threads = |path: &str| {
            files
                .changes
                .threads
                .iter()
                .filter(|thread| thread.path == path)
                .count()
        };
        let mut rows = div().flex().flex_col().gap(Space::Xxs).pt(Space::Xs);
        let mut folder: Option<&str> = None;
        for (index, file) in files.changes.files.iter().enumerate() {
            let (dir, name) = split_path(&file.path);
            if self.tree && folder != Some(dir) {
                folder = Some(dir);
                rows = rows.child(
                    div().flex().items_center().gap(Space::Xs).py(Space::Xxs).child(
                        Label::new(if dir.is_empty() { "/" } else { dir })
                            .id(ElementId::Name(format!("review-folder-{index}").into()))
                            .typography(Typography::Sm),
                    ),
                );
            }
            let version = files.versions.get(index).cloned().unwrap_or_default();
            let seen = model.is_viewed(&file.path, &version);
            let path = file.path.clone();
            let label = if self.tree { name.to_owned() } else { file.path.clone() };
            let weak = cx.entity().downgrade();
            let comments = threads(&file.path);
            let mut row = div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .when(self.tree, |row| row.pl(Space::Md))
                .child(
                    div().flex_1().min_w_0().child(
                        Checkbox::new(ElementId::Name(format!("review-viewed-{index}").into()), label)
                            .size(ControlSize::Sm)
                            .checked(seen)
                            .on_change(move |checked: &bool, _, cx| {
                                let version = checked.then(|| version.clone());
                                let path = path.clone();
                                let _ = weak.update(cx, |page, cx| page.set_viewed(path, version, cx));
                            }),
                    ),
                );
            if comments > 0 {
                row = row.child(
                    Label::secondary(comments.to_string())
                        .id(ElementId::Name(format!("review-file-{index}-threads").into()))
                        .typography(Typography::Xs),
                );
            }
            rows = rows.child(row);
        }
        let weak = cx.entity().downgrade();
        let percent = if total == 0 {
            0.
        } else {
            #[allow(clippy::cast_precision_loss, reason = "a count of files, far below 2^23")]
            let done = viewed as f32 / total as f32 * 100.;
            done
        };
        div()
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(
                        Label::new(text("review.files"))
                            .id("review-files")
                            .font_weight(gpui_kit::FontWeight::MEDIUM),
                    )
                    .child(
                        Label::secondary(rust_i18n::t!("review.viewed", viewed = viewed, total = total).into_owned())
                            .id("review-viewed")
                            .flex_1(),
                    )
                    .child(
                        TabBar::new("review-files-as")
                            .variant(TabVariant::Segmented)
                            .label(text("review.files.as"))
                            .tab(Tab::new(text("review.files.list")).icon(IconName::List))
                            .tab(Tab::new(text("review.files.tree")).icon(IconName::FolderTree))
                            .selected(usize::from(self.tree))
                            .on_select(move |index: &usize, _, cx| {
                                let _ = weak.update(cx, |page, cx| {
                                    page.tree = *index == 1;
                                    cx.notify();
                                });
                            }),
                    ),
            )
            .child(Progress::new("review-progress", text("review.progress")).value(percent))
            .child(rows)
    }

    /// File `index`: its diff (open unless viewed), its threads and drafts, where a line comment
    /// is written.
    #[allow(clippy::too_many_lines, reason = "one file's part, top to bottom")]
    fn file_part(&self, files: &ReviewFiles, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let model = self.model.read(cx);
        let file = &files.changes.files[index];
        let version = files.versions.get(index).map_or("", String::as_str);
        let seen = model.is_viewed(&file.path, version);
        let diff = match files.patches.get(index).cloned().flatten() {
            Some(patch) => div()
                .id(ElementId::Name(format!("review-diff-{index}").into()))
                .test_support()
                .role(Role::Group)
                .aria_label(text("review.changes"))
                .child(
                    DiffStat::counted(
                        ElementId::Name(format!("review-diffstat-{index}").into()),
                        file.path.clone(),
                        usize::try_from(file.added).unwrap_or(usize::MAX),
                        usize::try_from(file.removed).unwrap_or(usize::MAX),
                    )
                    .patch(patch)
                    .default_open(!seen),
                )
                .into_any_element(),
            None => div()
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
        div()
            .id(ElementId::Name(format!("review-thread-{id}").into()))
            .test_support()
            .role(Role::Group)
            .aria_label(lines_said(thread.side, thread.start_line, thread.line))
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
                                Label::secondary(lines_said(thread.side, thread.start_line, thread.line))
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
            {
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
            }
        };
        div()
            .id(ElementId::Name(format!("review-draft-{id}").into()))
            .test_support()
            .role(Role::Group)
            .aria_label(lines_said(draft.side, draft.start_line, Some(draft.line)))
            .mx(Space::Md)
            .child(
                Card::new(ElementId::Name(format!("review-draft-{id}-card").into()))
                    .label(text("review.draft"))
                    .flex()
                    .flex_col()
                    .gap(Space::Xxs)
                    .child(
                        Label::secondary(lines_said(draft.side, draft.start_line, Some(draft.line)))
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
        let side = TabBar::new("review-draft-side")
            .variant(TabVariant::Segmented)
            .label(text("review.draft.side"))
            .tab(Tab::new(text("review.side.old")))
            .tab(Tab::new(text("review.side.new")))
            .selected(usize::from(composing.side == Side::New))
            .on_select(move |index: &usize, _, cx| {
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
            .children(self.said.clone().map(|said| {
                Alert::new(
                    ElementId::Name(format!("{id}-said").into()),
                    AlertVariant::Destructive,
                    said,
                )
            }))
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

/// The picker of the commits covered: all of them, or one.
fn commits_menu(page: &WeakEntity<ReviewPage>, files: &ReviewFiles, range: &ChangeRange) -> DropdownMenu {
    let commits = files.changes.commits.clone();
    let label: SharedString = match range {
        ChangeRange::All => rust_i18n::t!("review.commits.all_count", count = commits.len())
            .into_owned()
            .into(),
        ChangeRange::Commits { first, .. } => commits.iter().find(|commit| commit.sha == *first).map_or_else(
            || text("review.commits.one"),
            |commit| commit.short_sha().to_owned().into(),
        ),
    };
    let (page, range) = (page.clone(), range.clone());
    DropdownMenu::new(
        Button::new("review-commits", label)
            .leading_icon(IconName::GitCommitHorizontal)
            .size(ControlSize::Sm),
        move |_, _| {
            let pick = |range: ChangeRange| {
                let page = page.clone();
                move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut App| {
                    let range = range.clone();
                    let _ = page.update(cx, |page, cx| {
                        page.model.update(cx, |model, cx| model.set_range(range, cx));
                    });
                }
            };
            let all = MenuItem::new(text("review.commits.all"))
                .checked(range == ChangeRange::All)
                .on_click(pick(ChangeRange::All));
            commits.iter().fold(Menu::new().item(all).separator(), |menu, commit| {
                let one = ChangeRange::Commits {
                    first: commit.sha.clone(),
                    last: commit.sha.clone(),
                };
                menu.item(
                    MenuItem::new(commit.title.clone())
                        .checked(range == one)
                        .on_click(pick(one)),
                )
            })
        },
    )
}

/// How a verdict is said.
fn verdict_said(verdict: Verdict) -> SharedString {
    text(match verdict {
        Verdict::Comment => "review.verdict.comment",
        Verdict::Approve => "review.verdict.approve",
        Verdict::RequestChanges => "review.verdict.request_changes",
    })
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

/// The folder of `path` and its name.
fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// The name of `path`'s file.
fn file_name(path: &str) -> &str {
    split_path(path).1
}

impl Render for ReviewPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                        .child(Alert::new("review-left-out-alert", AlertVariant::Warning, said))
                });
                let parts: Vec<_> = (0..files.changes.files.len())
                    .map(|index| self.file_part(&files, index, cx))
                    .collect();
                div()
                    .size_full()
                    .flex()
                    .child(
                        div()
                            .id("review-files-panel")
                            .w(Width::Side)
                            .flex_shrink_0()
                            .p(Space::Md)
                            .overflow_y_scroll()
                            .child(self.files_panel(&files, cx)),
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
                            .overflow_y_scroll()
                            .p(Space::Md)
                            .flex()
                            .flex_col()
                            .gap(Space::Sm)
                            .children(left_out)
                            .children(parts),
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
    fn a_path_is_its_folder_and_its_name() {
        assert_eq!(split_path("src/runtime/task.rs"), ("src/runtime", "task.rs"));
        assert_eq!(split_path("README.md"), ("", "README.md"));
    }
}
