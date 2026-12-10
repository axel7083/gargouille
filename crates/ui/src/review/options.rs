//! The review's "⋯" menu, at the end of its head: what it shows of its threads.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use super::child;
use super::commits::{ChoiceRow, choice, mark};
use crate::keyboard::Roving;
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _, Width};
use crate::{Button, ButtonVariant, IconName, Label, Popover, PopoverDismiss, PopoverSide};

type VisibilityHandler = Rc<dyn Fn(&ThreadVisibility, &mut Window, &mut App)>;

/// Which threads of a review are open; the others are folded to one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThreadVisibility {
    /// Every thread open: the default.
    #[default]
    All,
    /// The resolved ones folded.
    Unresolved,
    /// Every thread folded.
    None,
}

impl ThreadVisibility {
    /// The choices, in the menu's order, each with its part of the menu's id.
    const ALL: [(Self, &'static str); 3] = [
        (Self::All, "show-all"),
        (Self::None, "hide-all"),
        (Self::Unresolved, "hide-resolved"),
    ];

    /// What the menu calls it, in its owner's words.
    #[must_use]
    pub fn label(self, labels: &ReviewOptionsLabels) -> SharedString {
        match self {
            Self::All => labels.show_all.clone(),
            Self::None => labels.hide_all.clone(),
            Self::Unresolved => labels.hide_resolved.clone(),
        }
    }

    /// Whether a thread, resolved or not, is folded, until it is opened or folded by hand.
    #[must_use]
    pub fn folds(self, resolved: bool) -> bool {
        match self {
            Self::All => false,
            Self::Unresolved => resolved,
            Self::None => true,
        }
    }
}

/// The words of a [`ReviewOptions`], translated by its owner.
#[derive(Debug, Clone)]
pub struct ReviewOptionsLabels {
    /// Its button, and the menu's name: "Review options".
    pub button: SharedString,
    /// The group of choices of which threads are open: "Threads".
    pub threads: SharedString,
    /// [`ThreadVisibility::All`]: "Show all".
    pub show_all: SharedString,
    /// [`ThreadVisibility::None`]: "Hide all".
    pub hide_all: SharedString,
    /// [`ThreadVisibility::Unresolved`]: "Hide resolved".
    pub hide_resolved: SharedString,
}

/// The review's "⋯" menu, opened from its button at the end of the review's head and anchored
/// at it: its Threads group shows all of them, hides all of them or hides the resolved ones,
/// the one chosen ticked. A choice closes it.
///
/// One tab stop in it: Up and Down go through its items, Enter or Space takes one.
#[derive(IntoElement)]
pub struct ReviewOptions {
    id: ElementId,
    labels: ReviewOptionsLabels,
    threads: ThreadVisibility,
    default_open: bool,
    on_threads: Option<VisibilityHandler>,
}

impl ReviewOptions {
    /// The menu, every thread shown, in the words of `labels`.
    pub fn new(id: impl Into<ElementId>, labels: ReviewOptionsLabels) -> Self {
        Self {
            id: id.into(),
            labels,
            threads: ThreadVisibility::All,
            default_open: false,
            on_threads: None,
        }
    }

    /// Which threads are open.
    #[must_use]
    pub fn threads(mut self, threads: ThreadVisibility) -> Self {
        self.threads = threads;
        self
    }

    /// Open when first drawn.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// What choosing which threads are open does.
    #[must_use]
    pub fn on_threads(mut self, handler: impl Fn(&ThreadVisibility, &mut Window, &mut App) + 'static) -> Self {
        self.on_threads = Some(Rc::new(handler));
        self
    }
}

impl std::fmt::Debug for ReviewOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReviewOptions")
            .field("id", &self.id)
            .field("threads", &self.threads)
            .finish_non_exhaustive()
    }
}

impl RenderOnce for ReviewOptions {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let labels = self.labels;
        let trigger = Button::icon(child(&self.id, "trigger"), IconName::Ellipsis, labels.button.clone())
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .tooltip(labels.button.clone());
        let (id, threads, handler) = (self.id.clone(), self.threads, self.on_threads);
        let menu = move |dismiss: &PopoverDismiss, window: &mut Window, cx: &mut App| {
            let ids: Vec<ElementId> = ThreadVisibility::ALL.iter().map(|(_, key)| child(&id, *key)).collect();
            let current = ThreadVisibility::ALL.iter().position(|(choice, ..)| *choice == threads);
            let roving = Roving::group(&ids, current, window, cx);
            let rows = ThreadVisibility::ALL
                .iter()
                .zip(roving)
                .enumerate()
                .map(|(at, ((visibility, _), roving))| {
                    let (visibility, handler, dismiss) = (*visibility, handler.clone(), dismiss.clone());
                    let label = visibility.label(&labels);
                    choice(
                        ChoiceRow {
                            id: ids[at].clone(),
                            role: Role::MenuItemRadio,
                            checked: visibility == threads,
                            label: label.clone(),
                        },
                        roving,
                        move |window, cx| {
                            if let Some(handler) = &handler {
                                handler(&visibility, window, cx);
                            }
                            dismiss.dismiss(window, cx);
                        },
                        window,
                        cx,
                    )
                    .child(mark(visibility == threads))
                    .child(Label::new(label).id(child(&ids[at], "label")))
                });
            div()
                .id(child(&id, "menu"))
                .test_support()
                .role(Role::Menu)
                .aria_label(labels.button.clone())
                .w(Width::Field)
                .flex()
                .flex_col()
                .gap(Space::Xxs)
                .child(
                    div()
                        .id(child(&id, "threads"))
                        .test_support()
                        .role(Role::Group)
                        .aria_label(labels.threads.clone())
                        .flex()
                        .flex_col()
                        .gap(Space::Xxs)
                        .child(
                            Label::secondary(labels.threads.clone())
                                .id(child(&id, "threads-label"))
                                .typography(Typography::Xs)
                                .px(Space::Sm)
                                .pt(Space::Xs),
                        )
                        .children(rows),
                )
                .into_any_element()
        };
        Popover::dismissable(child(&self.id, "popover"), trigger, menu)
            .side(PopoverSide::BelowEnd)
            .default_open(self.default_open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hide_resolved_folds_only_the_resolved_threads() {
        assert!(!ThreadVisibility::All.folds(true));
        assert!(ThreadVisibility::Unresolved.folds(true));
        assert!(!ThreadVisibility::Unresolved.folds(false));
        assert!(ThreadVisibility::None.folds(false));
    }
}
