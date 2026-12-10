//! Reactions on a comment, where the source has them (GitHub, GitLab): each with its count, yours
//! marked, and a button opening the choice of them. The choice is the source's own
//! ([`SourceIdentity::reactions`](gargouille_model::SourceIdentity)), drawn as colour emoji.

use std::rc::Rc;

use gargouille_model::Reaction;
use gpui_kit::component::{ActiveTheme as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Toggled, Window, div};

use super::child;
use crate::keyboard::{self, Roving};
use crate::theme::EMOJI_FAMILY;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};
use crate::{Button, ButtonVariant, IconName, Label, Popover, PopoverDismiss};

type ReactHandler = Rc<dyn Fn(&Reaction, &mut Window, &mut App)>;
/// What a reaction is called, for its emoji.
type NameLabel = Rc<dyn Fn(&Reaction) -> SharedString>;
/// What a reaction given is called, from its name, its count and whether it is yours.
type GivenLabel = Rc<dyn Fn(&str, usize, bool) -> SharedString>;

/// A reaction's emoji, in the bundled colour emoji font.
fn emoji(reaction: &Reaction, step: Typography) -> gpui_kit::Div {
    div()
        .flex_shrink_0()
        .typography(step)
        .font_family(EMOJI_FAMILY)
        .child(reaction.emoji)
}

/// The words of [`Reactions`], translated by its owner: a reaction's name and its count too, so
/// each language says them its own way.
#[derive(Clone)]
pub struct ReactionsLabels {
    /// The reactions' name, and their choice's: "Reactions".
    pub reactions: SharedString,
    /// The button opening the choice: "Add a reaction".
    pub add: SharedString,
    /// A reaction's name, said for its emoji: "Thumbs up". In English, its source's
    /// [`Reaction::name`](gargouille_model::Reaction). In another language, the name of its
    /// emoji ([`Reaction::emoji`](gargouille_model::Reaction), `👍`), the same on every source:
    /// not its key, which is each source's own word (`+1` on GitHub, `thumbsup` on GitLab).
    pub name: NameLabel,
    /// A reaction given, from its name (as `name` says it), how many gave it and whether you
    /// are one: "Thumbs up, 2, yours".
    pub given: GivenLabel,
}

impl std::fmt::Debug for ReactionsLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReactionsLabels")
            .field("reactions", &self.reactions)
            .finish_non_exhaustive()
    }
}

/// How many gave a reaction, and whether you are one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReactionCount {
    /// The reaction.
    pub reaction: Reaction,
    /// How many gave it.
    pub count: usize,
    /// Whether you gave it.
    pub mine: bool,
}

impl ReactionCount {
    /// `count` gave `reaction`, `mine` if you are one.
    #[must_use]
    pub fn new(reaction: Reaction, count: usize, mine: bool) -> Self {
        Self { reaction, count, mine }
    }
}

/// The reactions on a comment: one pill per reaction given (its emoji and count, yours
/// highlighted; a click gives or takes back yours), then a button opening the choice of the
/// source's reactions, anchored at it. A reaction chosen closes the choice.
///
/// Its pills are toggle buttons, each a tab stop; the choice is a menu, the four arrows going
/// through it. A source with
/// no reactions offers none: nothing is drawn.
#[derive(IntoElement)]
pub struct Reactions {
    id: ElementId,
    choices: &'static [Reaction],
    labels: ReactionsLabels,
    counts: Vec<ReactionCount>,
    default_open: bool,
    on_react: Option<ReactHandler>,
}

impl Reactions {
    /// The reactions of a comment, `choices` those its source offers
    /// ([`SourceIdentity::reactions`](gargouille_model::SourceIdentity)), in the words of
    /// `labels`; none given yet: the button alone.
    pub fn new(id: impl Into<ElementId>, choices: &'static [Reaction], labels: ReactionsLabels) -> Self {
        Self {
            id: id.into(),
            choices,
            labels,
            counts: Vec::new(),
            default_open: false,
            on_react: None,
        }
    }

    /// The reactions given; those at 0 are not shown.
    #[must_use]
    pub fn counts(mut self, counts: impl IntoIterator<Item = ReactionCount>) -> Self {
        self.counts = counts.into_iter().filter(|count| count.count > 0).collect();
        self
    }

    /// The choice of reactions open when first drawn.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// What giving or taking back your reaction does.
    #[must_use]
    pub fn on_react(mut self, handler: impl Fn(&Reaction, &mut Window, &mut App) + 'static) -> Self {
        self.on_react = Some(Rc::new(handler));
        self
    }
}

impl std::fmt::Debug for Reactions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reactions")
            .field("id", &self.id)
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

/// A reaction given: its emoji and count, a toggle of yours.
fn pill(
    id: &ElementId,
    count: ReactionCount,
    labels: &ReactionsLabels,
    handler: Option<ReactHandler>,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let pill_id = child(id, count.reaction.key);
    // A tab stop: a click, Enter or Space gives or takes back yours.
    let (focus, ring) = keyboard::tab_stop(&pill_id, window, cx);
    let theme = cx.theme();
    let reaction = count.reaction;
    let said = (labels.given)(&(labels.name)(&reaction), count.count, count.mine);
    let (border, fill) = if count.mine {
        (theme.primary, theme.primary.opacity(0.12))
    } else {
        (theme.border, theme.transparent)
    };
    let hover = theme.list_hover;
    div()
        .id(pill_id)
        .test_support()
        .role(Role::Button)
        .track_focus(&focus)
        .when(ring, |pill| pill.focus_ring_style(window, cx))
        .aria_label(said)
        .aria_toggled(if count.mine { Toggled::True } else { Toggled::False })
        .flex()
        .items_center()
        .gap(Space::Xs)
        .px(Space::Sm)
        .rounded(Radius::Full.get(cx))
        .border_1()
        .border_color(border)
        .bg(fill)
        .cursor_pointer()
        .hover(move |pill| pill.bg(hover))
        .child(emoji(&reaction, Typography::Sm))
        .child(
            Label::new(count.count.to_string())
                .id(child(id, format!("{}-count", reaction.key)))
                .typography(Typography::Xs),
        )
        .on_click(move |_, window, cx| {
            if let Some(handler) = &handler {
                handler(&reaction, window, cx);
            }
        })
}

impl RenderOnce for Reactions {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        if self.choices.is_empty() {
            // The source has no reactions: nothing to show or give.
            return div().id(id).into_any_element();
        }
        let pills: Vec<_> = self
            .counts
            .iter()
            .map(|count| pill(&id, *count, &self.labels, self.on_react.clone(), window, cx).into_any_element())
            .collect();
        let mine: Vec<Reaction> = self
            .counts
            .iter()
            .filter(|count| count.mine)
            .map(|count| count.reaction)
            .collect();
        let (menu_id, handler, choices, labels) =
            (id.clone(), self.on_react.clone(), self.choices, self.labels.clone());
        let menu = move |dismiss: &PopoverDismiss, window: &mut Window, cx: &mut App| {
            let ids: Vec<ElementId> = choices
                .iter()
                .map(|reaction| child(&menu_id, format!("{}-choice", reaction.key)))
                .collect();
            let roving = Roving::group(&ids, None, window, cx);
            let hover = cx.theme().list_hover;
            let active = cx.theme().primary.opacity(0.12);
            let buttons = choices.iter().zip(roving).enumerate().map(|(at, (reaction, roving))| {
                let (reaction, handler, dismiss) = (*reaction, handler.clone(), dismiss.clone());
                let given = mine.contains(&reaction);
                let button = div()
                    .id(ids[at].clone())
                    .test_support()
                    .role(Role::MenuItemCheckBox)
                    .aria_label((labels.name)(&reaction))
                    .aria_toggled(if given { Toggled::True } else { Toggled::False })
                    .size(ControlSize::Md.height())
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(Radius::Md.get(cx))
                    .when(given, |button| button.bg(active))
                    .hover(move |button| button.bg(hover))
                    .cursor_pointer()
                    .child(emoji(&reaction, Typography::Lg))
                    .on_click(move |_, window, cx| {
                        if let Some(handler) = &handler {
                            handler(&reaction, window, cx);
                        }
                        dismiss.dismiss(window, cx);
                    });
                roving.across().apply(button, window, cx)
            });
            div()
                .id(child(&menu_id, "choices"))
                .test_support()
                .role(Role::Menu)
                .aria_label(labels.reactions.clone())
                // A source with many wraps them in rows.
                .max_w(Width::Dock)
                .flex()
                .flex_wrap()
                .gap(Space::Xxs)
                .children(buttons)
                .into_any_element()
        };
        let add = Button::icon(
            child(&id, "add"),
            IconName::FaceSlightlySmilingPlus,
            self.labels.add.clone(),
        )
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .tooltip(self.labels.add.clone());
        div()
            .id(id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.labels.reactions.clone())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(Space::Xs)
            .children(pills)
            .child(Popover::dismissable(child(&id, "picker"), add, menu).default_open(self.default_open))
            .into_any_element()
    }
}
