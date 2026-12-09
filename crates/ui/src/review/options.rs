//! The review's "⋯" menu, at the end of its head: what it shows of its threads.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, TestSupportExt as _, Window, div};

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
    const ALL: [(Self, &'static str, &'static str); 3] = [
        (Self::All, "show-all", "Show all"),
        (Self::None, "hide-all", "Hide all"),
        (Self::Unresolved, "hide-resolved", "Hide resolved"),
    ];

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

/// The review's "⋯" menu, opened from its button at the end of the review's head and anchored
/// at it: its Threads group shows all of them, hides all of them or hides the resolved ones,
/// the one chosen ticked. A choice closes it.
///
/// One tab stop in it: Up and Down go through its items, Enter or Space takes one.
#[derive(IntoElement)]
pub struct ReviewOptions {
    id: ElementId,
    threads: ThreadVisibility,
    default_open: bool,
    on_threads: Option<VisibilityHandler>,
}

impl ReviewOptions {
    /// The menu, every thread shown.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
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
        let trigger = Button::icon(child(&self.id, "trigger"), IconName::Ellipsis, "Review options")
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .tooltip("Review options");
        let (id, threads, handler) = (self.id.clone(), self.threads, self.on_threads);
        let menu =
            move |dismiss: &PopoverDismiss, window: &mut Window, cx: &mut App| {
                let ids: Vec<ElementId> = ThreadVisibility::ALL
                    .iter()
                    .map(|(_, key, _)| child(&id, *key))
                    .collect();
                let current = ThreadVisibility::ALL.iter().position(|(choice, ..)| *choice == threads);
                let roving = Roving::group(&ids, current, window, cx);
                let rows = ThreadVisibility::ALL.iter().zip(roving).enumerate().map(
                    |(at, ((visibility, _, label), roving))| {
                        let (visibility, handler, dismiss) = (*visibility, handler.clone(), dismiss.clone());
                        choice(
                            ChoiceRow {
                                id: ids[at].clone(),
                                role: Role::MenuItemRadio,
                                checked: visibility == threads,
                                label: (*label).into(),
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
                        .child(Label::new(*label).id(child(&ids[at], "label")))
                    },
                );
                div()
                    .id(child(&id, "menu"))
                    .test_support()
                    .role(Role::Menu)
                    .aria_label("Review options")
                    .w(Width::Field)
                    .flex()
                    .flex_col()
                    .gap(Space::Xxs)
                    .child(
                        div()
                            .id(child(&id, "threads"))
                            .test_support()
                            .role(Role::Group)
                            .aria_label("Threads")
                            .flex()
                            .flex_col()
                            .gap(Space::Xxs)
                            .child(
                                Label::secondary("Threads")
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
