use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::label::Label as KitLabel;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, IconName, Label};

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// What a hidden value shows, masked: always as long, so its length is not told either.
const MASK_LENGTH: usize = 8;

/// What a secret's controls say, translated: its button while the value is hidden (`show`) and
/// while it shows (`hide`), and what assistive technology hears of a hidden value (`hidden`).
#[derive(Debug, Clone)]
pub struct SecretLabels {
    /// The button's name while the value is hidden: "Show the value".
    pub show: SharedString,
    /// The button's name while the value shows: "Hide the value".
    pub hide: SharedString,
    /// What a hidden value is said to be: "Hidden".
    pub hidden: SharedString,
}

impl SecretLabels {
    /// The labels of a secret's controls.
    pub fn new(show: impl Into<SharedString>, hide: impl Into<SharedString>, hidden: impl Into<SharedString>) -> Self {
        Self {
            show: show.into(),
            hide: hide.into(),
            hidden: hidden.into(),
        }
    }
}

/// A value kept from sight until asked for: a key, a token. Dots of a fixed length, then a button
/// that asks to show it (an eye) and to hide it again.
///
/// Follows the reveal button of shadcn-svelte's password input. Its owner keeps the state and the
/// value: it gives the value ([`SecretValue::value`]) only once it was asked for, so a secret is
/// read (from the keychain) only when the user asks to see it, and dropped when hidden again. A
/// group named by its value's name; hidden, the dots stay out of the accessibility tree and the
/// group says it is hidden; the button is a tab stop named by what it does.
#[derive(IntoElement)]
pub struct SecretValue {
    style: StyleRefinement,
    id: ElementId,
    labels: SecretLabels,
    label: Option<SharedString>,
    value: Option<SharedString>,
    on_toggle: Option<ToggleHandler>,
}

impl SecretValue {
    /// A hidden value, its controls saying `labels`.
    pub fn new(id: impl Into<ElementId>, labels: SecretLabels) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            labels,
            label: None,
            value: None,
            on_toggle: None,
        }
    }

    /// What the value is (`ANTHROPIC_API_KEY`): its group's name.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The value, given only once the user asked to see it: it shows while given.
    #[must_use]
    pub fn value(mut self, value: Option<SharedString>) -> Self {
        self.value = value;
        self
    }

    /// Its button, and what it does, given whether the value is asked to show: its owner reads the
    /// value then, and drops it when asked to hide it. Without it, no button.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for SecretValue {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id;
        let shown = self.value.is_some();
        let toggle = self.on_toggle.map(|handler| {
            Button::icon(
                (id.clone(), "toggle"),
                if shown { IconName::EyeOff } else { IconName::Eye },
                if shown {
                    self.labels.hide.clone()
                } else {
                    self.labels.show.clone()
                },
            )
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| handler(&!shown, window, cx))
        });
        let value = match self.value {
            Some(value) => Label::new(value)
                .id((id.clone(), "value"))
                .typography(Typography::Mono)
                .truncate()
                .into_any_element(),
            // Masked, the dots are kept out of the accessibility tree: the group says it is hidden.
            None => div()
                .typography(Typography::Mono)
                .child(
                    KitLabel::new("x".repeat(MASK_LENGTH))
                        .id((id.clone(), "value"))
                        .masked(true),
                )
                .into_any_element(),
        };
        (div()
            .id(id)
            .test_support()
            .role(Role::Group)
            .when_some(self.label, |group, label| group.aria_label(label))
            .when(!shown, |group| group.aria_description(self.labels.hidden))
            .flex()
            .items_center()
            .gap(Space::Xs)
            .min_w_0()
            .child(value)
            .children(toggle))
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
            .field("shown", &self.value.is_some())
            .finish_non_exhaustive()
    }
}
