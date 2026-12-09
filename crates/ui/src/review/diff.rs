//! A change under review: its files side by side or in one column, threads and your pending
//! comments under their lines or their file's header, a box per file to mark it viewed and a
//! button to comment on it.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::StyledExt as _;
use gpui_kit::component::diff::{
    Diff as KitDiff, DiffAnnotation, DiffHoverHighlight, DiffLinePosition, DiffLineRange, DiffMode, DiffState,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ElementId, Entity, Focusable, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div,
};

use super::ReviewThread;
use super::child;
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, Checkbox, IconName};

type ThreadBuilder = Rc<dyn Fn(&mut Window, &mut App) -> ReviewThread>;
type ViewedHandler = Rc<dyn Fn(&SharedString, bool, &mut Window, &mut App)>;
type CommentHandler = Rc<dyn Fn(&DiffLineRange, &mut Window, &mut App)>;
type FileHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

/// Where a thread is: under a line, or under a file's header, on the whole file.
enum Place {
    Line(DiffLinePosition),
    File(SharedString),
}

/// A change under review: gpui-kit's diff in the app's tokens, filling its place. Under their
/// lines, the threads posted and your pending comments ([`ReviewThread`]), and under a file's
/// header those on the whole file; in each file's header, a button to comment on the file and a
/// box marking it viewed, which folds it (a forge folds a file marked viewed); beside the line
/// under the pointer, and at the end of the lines selected, a "+" to comment.
///
/// From the keyboard: the change is a tab stop whose arrows scroll and Shift+Up or Down select
/// lines; C comments on the lines selected. Its state, a [`DiffState`], is kept by its owner,
/// which folds the files already viewed when it first shows them ([`ReviewDiff::fold_viewed`]).
#[derive(IntoElement)]
pub struct ReviewDiff {
    id: ElementId,
    state: Entity<DiffState>,
    split: bool,
    threads: Vec<(Place, ThreadBuilder)>,
    viewed: Rc<HashSet<SharedString>>,
    on_viewed: Option<ViewedHandler>,
    on_comment: Option<CommentHandler>,
    on_comment_file: Option<FileHandler>,
    style: StyleRefinement,
}

impl ReviewDiff {
    /// The change `state` holds, in one column.
    pub fn new(id: impl Into<ElementId>, state: &Entity<DiffState>) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            split: false,
            threads: Vec::new(),
            viewed: Rc::default(),
            on_viewed: None,
            on_comment: None,
            on_comment_file: None,
            style: StyleRefinement::default(),
        }
    }

    /// The old and the new side by side, instead of one column.
    #[must_use]
    pub fn split(mut self, split: bool) -> Self {
        self.split = split;
        self
    }

    /// A thread under the line `at`, drawn when visible; repeat for several.
    #[must_use]
    pub fn thread(
        mut self,
        at: DiffLinePosition,
        thread: impl Fn(&mut Window, &mut App) -> ReviewThread + 'static,
    ) -> Self {
        self.threads.push((Place::Line(at), Rc::new(thread)));
        self
    }

    /// A thread on the whole file at `path`, under its header, before its first change; repeat
    /// for several.
    #[must_use]
    pub fn file_thread(
        mut self,
        path: impl Into<SharedString>,
        thread: impl Fn(&mut Window, &mut App) -> ReviewThread + 'static,
    ) -> Self {
        self.threads.push((Place::File(path.into()), Rc::new(thread)));
        self
    }

    /// The files marked viewed, by path; with [`ReviewDiff::on_viewed`], each header has its box.
    #[must_use]
    pub fn viewed(mut self, paths: impl IntoIterator<Item = SharedString>) -> Self {
        self.viewed = Rc::new(paths.into_iter().collect());
        self
    }

    /// What marking a file viewed or not does, given its path and whether it is viewed now; the
    /// file folds as it is marked viewed and unfolds as it is unmarked.
    #[must_use]
    pub fn on_viewed(mut self, handler: impl Fn(&SharedString, bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_viewed = Some(Rc::new(handler));
        self
    }

    /// What commenting does, given the lines: the "+" beside a line, or C on the lines
    /// selected. Without it, no "+".
    #[must_use]
    pub fn on_comment(mut self, handler: impl Fn(&DiffLineRange, &mut Window, &mut App) + 'static) -> Self {
        self.on_comment = Some(Rc::new(handler));
        self
    }

    /// What commenting on a whole file does, given its path: with it, each file's header has a
    /// button for it.
    #[must_use]
    pub fn on_comment_file(mut self, handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static) -> Self {
        self.on_comment_file = Some(Rc::new(handler));
        self
    }

    /// Folds the files of `state` marked viewed: as the review opens, so that what is left to
    /// read comes first.
    pub fn fold_viewed<'a>(
        state: &mut DiffState,
        viewed: impl IntoIterator<Item = &'a str>,
        cx: &mut gpui_kit::Context<DiffState>,
    ) {
        for path in viewed {
            state.set_file_collapsed(path, true, cx);
        }
    }
}

impl Styled for ReviewDiff {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ReviewDiff {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewDiff")
            .field("id", &self.id)
            .field("threads", &self.threads.len())
            .finish_non_exhaustive()
    }
}

impl RenderOnce for ReviewDiff {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mode = if self.split { DiffMode::Split } else { DiffMode::Unified };
        if self.state.read(cx).mode() != mode {
            self.state.update(cx, |state, cx| state.set_mode(mode, cx));
        }
        let id = self.id;
        let threads: Rc<Vec<ThreadBuilder>> = Rc::new(self.threads.iter().map(|(_, thread)| thread.clone()).collect());
        let annotations = self.threads.into_iter().enumerate().map(|(index, (place, _))| {
            let id = ElementId::named_usize("thread", index);
            match place {
                Place::Line(at) => DiffAnnotation::line(id, at),
                Place::File(path) => DiffAnnotation::file(id, path),
            }
        });
        let mut diff = KitDiff::new(&self.state)
            .typography(Typography::Mono)
            .hover_highlight(DiffHoverHighlight::Both)
            .annotations(annotations)
            .render_annotation(move |annotation, window, cx| {
                let index = match annotation.id() {
                    ElementId::NamedInteger(_, index) => usize::try_from(index.to_owned()).ok(),
                    _ => None,
                };
                index.and_then(|index| threads.get(index)).map_or_else(
                    || div().into_any_element(),
                    |thread| thread(window, cx).into_any_element(),
                )
            });
        if self.on_viewed.is_some() || self.on_comment_file.is_some() {
            let (on_viewed, on_file) = (self.on_viewed, self.on_comment_file);
            let (viewed, state, id) = (self.viewed, self.state.clone(), id.clone());
            diff = diff.header_suffix(move |file, _, _| {
                let path = file.path().clone();
                // A comment on the whole file, then the box marking it viewed.
                let comment = on_file.clone().map(|handler| {
                    let path = path.clone();
                    Button::icon(
                        child(&id, format!("comment-{path}")),
                        IconName::MessageSquarePlus,
                        format!("Comment on {path}"),
                    )
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .tooltip("Comment on this file")
                    .on_click(move |_, window, cx| handler(&path, window, cx))
                });
                let viewed = on_viewed.clone().map(|on_viewed| {
                    let (state, path) = (state.clone(), path.clone());
                    Checkbox::new(child(&id, format!("viewed-{path}")), "Viewed")
                        .accessible_label(format!("Viewed {path}"))
                        .size(ControlSize::Sm)
                        .checked(viewed.contains(&path))
                        .on_change(move |viewed, window, cx| {
                            state.update(cx, |state, cx| state.set_file_collapsed(&path, *viewed, cx));
                            on_viewed(&path, *viewed, window, cx);
                        })
                });
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .children(comment)
                    .children(viewed)
            });
        }
        let keys = self.on_comment.clone().map(|handler| (handler, self.state.clone()));
        if let Some(on_comment) = self.on_comment {
            diff = diff.on_add_annotation(move |range, window, cx| on_comment(range, window, cx));
        }
        div()
            .id(id)
            .test_support()
            .role(Role::Group)
            .aria_label("Changes")
            .when_some(keys, |wrapper, (handler, state)| {
                wrapper.aria_keyshortcuts("C").on_key_down(move |event, window, cx| {
                    let keystroke = &event.keystroke;
                    if keystroke.key != "c" || keystroke.modifiers.modified() || event.is_held {
                        return;
                    }
                    // The diff's own key: not a thread's, a header's or a reply's in it.
                    if !Focusable::focus_handle(state.read(cx), cx).is_focused(window) {
                        return;
                    }
                    if let Some(range) = state.read(cx).selected_lines() {
                        cx.stop_propagation();
                        handler(&range, window, cx);
                    }
                })
            })
            .size_full()
            .child(diff)
            .refine_style(&self.style)
    }
}
