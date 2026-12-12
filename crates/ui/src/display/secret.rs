use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, IconName, Label};

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// What a hidden value shows: always as long, so its length is not told either.
const MASK: &str = "\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}\u{2022}";

/// A value kept from sight until asked for: a key, a token. Dots of a fixed length, then a button
/// that shows it (an eye) and hides it again.
///
/// Follows the reveal button of shadcn-svelte's password input. A group named by its value's
/// name; the button is a tab stop, named by what it does ("Show the value", "Hide the value").
/// Without [`SecretValue::on_toggle`] it keeps its own state, starting from
/// [`SecretValue::revealed`]; with it, its owner keeps it.
#[derive(IntoElement)]
pub struct SecretValue {
    style: StyleRefinement,
    id: ElementId,
    value: SharedString,
    show: SharedString,
    hide: SharedString,
    label: Option<SharedString>,
    revealed: bool,
    on_toggle: Option<ToggleHandler>,
}

impl SecretValue {
    /// `value`, hidden; its button named `show` while hidden, `hide` while shown (translated).
    pub fn new(
        id: impl Into<ElementId>,
        value: impl Into<SharedString>,
        show: impl Into<SharedString>,
        hide: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            value: value.into(),
            show: show.into(),
            hide: hide.into(),
            label: None,
            revealed: false,
            on_toggle: None,
        }
    }

    /// What the value is (`ANTHROPIC_API_KEY`): its group's name.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Whether it shows: where its own state starts, or its owner's state.
    #[must_use]
    pub fn revealed(mut self, revealed: bool) -> Self {
        self.revealed = revealed;
        self
    }

    /// What its button does, given whether the value is to show: its owner keeps the state.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SecretValue {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id;
        let start = self.revealed;
        // Without an owner, its own state, kept with it.
        let own = self
            .on_toggle
            .is_none()
            .then(|| window.use_keyed_state((id.clone(), "revealed"), cx, move |_, _| start));
        let revealed = own.as_ref().map_or(self.revealed, |own| *own.read(cx));
        let handler = self.on_toggle;
        let toggle = Button::icon(
            (id.clone(), "toggle"),
            if revealed { IconName::EyeOff } else { IconName::Eye },
            if revealed { self.hide } else { self.show },
        )
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .on_click(move |_, window, cx| match (&handler, &own) {
            (Some(handler), _) => handler(&!revealed, window, cx),
            (None, Some(own)) => own.update(cx, |shown, cx| {
                *shown = !*shown;
                cx.notify();
            }),
            (None, None) => {}
        });
        (div()
            .id(id.clone())
            .test_support()
            .role(Role::Group)
            .when_some(self.label, |group, label| group.aria_label(label))
            .flex()
            .items_center()
            .gap(Space::Xs)
            .min_w_0()
            .child(
                Label::new(if revealed { self.value } else { MASK.into() })
                    .id((id, "value"))
                    .typography(Typography::Mono)
                    .truncate(),
            )
            .child(toggle))
        .refine_style(&style)
    }
}

impl Styled for SecretValue {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never the value.
        f.debug_struct("SecretValue")
            .field("id", &self.id)
            .field("revealed", &self.revealed)
            .finish_non_exhaustive()
    }
}
