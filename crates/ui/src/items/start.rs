use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::tokens::Space;
use crate::{Composer, Label};

/// Where a conversation starts, before its first message: the composer in the middle of the
/// reading column (as a new session starts in an IDE's agent), what the agent will read above
/// it (its [`ContextChip`](crate::ContextChip)s, each removable), the session's settings right
/// under it (the agent, where it runs, how), then a few things to ask.
/// The composer is three lines tall, unless given [`Composer::min_lines`](crate::Composer::min_lines).
/// Once a message is sent, the conversation takes its place and the composer moves to its foot.
///
/// To assistive technology it is a group named by `label` ("Start a conversation about
/// acme/infra#57").
#[derive(IntoElement)]
pub struct ConversationStart {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    composer: Composer,
    context_label: Option<SharedString>,
    context: Vec<AnyElement>,
    settings: Vec<AnyElement>,
    suggestions: Vec<AnyElement>,
}

impl ConversationStart {
    /// The start around `composer`; `label` names it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, composer: Composer) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            composer,
            context_label: None,
            context: Vec::new(),
            settings: Vec::new(),
            suggestions: Vec::new(),
        }
    }

    /// What says the chips are what the agent reads ("Claude reads"), before them.
    #[must_use]
    pub fn context_label(mut self, label: impl Into<SharedString>) -> Self {
        self.context_label = Some(label.into());
        self
    }

    /// Adds what the agent reads: a [`ContextChip`](crate::ContextChip); repeat for several.
    #[must_use]
    pub fn context(mut self, chip: impl IntoElement) -> Self {
        self.context.push(chip.into_any_element());
        self
    }

    /// Adds a setting of the session to be, in a row right under the composer, from its start
    /// edge: the agent, where it runs ("Scratch folder"), how ("New worktree"). Each a small
    /// ghost [`DropdownMenu`](crate::DropdownMenu) or a button opening a picker; repeat for
    /// several, in their order. Tab reaches them after the composer, before the suggestions.
    #[must_use]
    pub fn setting(mut self, setting: impl IntoElement) -> Self {
        self.settings.push(setting.into_any_element());
        self
    }

    /// Adds a thing to ask: a ghost [`Button`](crate::Button) that sends it; repeat for several.
    #[must_use]
    pub fn suggestion(mut self, suggestion: impl IntoElement) -> Self {
        self.suggestions.push(suggestion.into_any_element());
        self
    }
}

impl RenderOnce for ConversationStart {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id.clone();
        let context = (!self.context.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(Space::Sm)
                .children(
                    self.context_label
                        .map(|label| Label::secondary(label).id((id.clone(), "context-label"))),
                )
                .children(self.context)
        });
        let settings = (!self.settings.is_empty()).then(|| {
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(Space::Xs)
                .children(self.settings)
        });
        let suggestions =
            (!self.suggestions.is_empty()).then(|| div().flex().flex_wrap().gap(Space::Xs).children(self.suggestions));
        // Centred while there is room; taller than the column (a short window, a long prompt),
        // it scrolls from its top instead of spilling past both edges.
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .aria_label(self.label)
            .size_full()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .child(
                div()
                    .my_auto()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(Space::Sm)
                    .children(context)
                    .child(self.composer.min_lines_or(3))
                    .children(settings)
                    .children(suggestions),
            ))
        .refine_style(&style)
    }
}

impl Styled for ConversationStart {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ConversationStart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConversationStart")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
