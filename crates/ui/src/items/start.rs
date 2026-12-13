use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::overlays::MenuBuilder;
use crate::tokens::{ControlSize, Space, Width};
use crate::{Button, ButtonVariant, Composer, DropdownMenu, IconName, Label, Menu};

/// One setting of a session not started yet, under its composer: what it sets, its icon, its
/// value, and a menu of the other values ("Worktree", a branch icon, "New worktree"). A small
/// ghost button showing the icon and the value, a caret after them; a value longer than
/// [`Width::RowTitle`] is cut in its middle (both ends of `owner/name` stay), whole in its
/// tooltip. To assistive technology it is named by what it sets and its value ("Worktree: New
/// worktree"): the value alone doesn't say what it sets. It doesn't shrink below that cut yet
/// ([#725](https://github.com/axel7083/gargouille/issues/725)): a column narrower than one
/// setting overflows.
///
/// Given to [`ConversationStart::setting`]; the agent is the first one.
#[derive(IntoElement)]
pub struct SessionSetting {
    id: ElementId,
    name: SharedString,
    icon: IconName,
    value: SharedString,
    menu: Option<MenuBuilder>,
}

impl SessionSetting {
    /// The setting `name` ("Worktree", translated), drawn as `icon` and its `value`.
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        icon: IconName,
        value: impl Into<SharedString>,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            icon,
            value: value.into(),
            menu: None,
        }
    }

    /// The menu it opens: its values, the current one checked; built each time it opens.
    #[must_use]
    pub fn menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(std::rc::Rc::new(menu));
        self
    }
}

impl RenderOnce for SessionSetting {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let trigger = Button::new(self.id, self.value.clone())
            .leading_icon(self.icon)
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .accessible_name(format!("{}: {}", self.name, self.value))
            .tooltip(self.value)
            .cut_in_middle(Width::RowTitle)
            .min_w_0();
        let menu = self.menu.unwrap_or_else(|| std::rc::Rc::new(|_, _| Menu::new()));
        // No wider than its row either: in a narrow column it shrinks, its value cut further.
        div()
            .flex()
            .min_w_0()
            .max_w_full()
            .child(DropdownMenu::new(trigger, move |window, cx| menu(window, cx)))
    }
}

impl std::fmt::Debug for SessionSetting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionSetting")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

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
    settings_label: Option<SharedString>,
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
            settings_label: None,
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

    /// Names its settings for assistive technology ("Session settings"): the row of
    /// [`ConversationStart::setting`]s is a group of that name.
    #[must_use]
    pub fn settings_label(mut self, label: impl Into<SharedString>) -> Self {
        self.settings_label = Some(label.into());
        self
    }

    /// Adds a setting of the session to be, in a row right under the composer, from its start
    /// edge: the agent first, then where it runs ("Scratch folder"), how ("New worktree"); repeat
    /// for several, in their order. On a start the agent is here, not in the composer's toolbar
    /// (give the composer no [`Composer::agent`](crate::Composer::agent)). Tab reaches them after
    /// the composer, before the suggestions; the row wraps when narrow.
    #[must_use]
    pub fn setting(mut self, setting: SessionSetting) -> Self {
        self.settings.push(setting.into_any_element());
        self
    }

    /// Adds a thing to ask: a ghost [`Button`] that sends it; repeat for several.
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
        let settings_label = self.settings_label;
        let settings = (!self.settings.is_empty()).then(|| {
            div()
                .id((id.clone(), "settings"))
                .test_support()
                .when_some(settings_label, |row, label| row.role(Role::Group).aria_label(label))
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
