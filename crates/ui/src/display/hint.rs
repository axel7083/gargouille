use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A quiet line (it wraps where it must) about something the user may want to know, not a problem: what is off and how to
/// turn it on ("Sorted by your rules only: choose a model in Settings › AI providers"), an action
/// for it, and a dismiss its owner remembers.
///
/// Quieter than an [`Alert`](crate::Alert): muted text, no colour wash. Role `Status`, named by
/// its text.
#[derive(IntoElement)]
pub struct Hint {
    id: ElementId,
    text: SharedString,
    icon: IconName,
    action: Option<(SharedString, ClickHandler)>,
    dismiss: Option<(SharedString, ClickHandler)>,
    style: StyleRefinement,
}

impl Hint {
    /// A hint saying `text`, translated by its owner.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            icon: IconName::Info,
            action: None,
            dismiss: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its icon, before the text: [`IconName::Info`] unless given.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = icon;
        self
    }

    /// A button named `label` ("Open settings"), `{id}-action`, and what it does.
    #[must_use]
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(handler)));
        self
    }

    /// A × button named `label` ("Dismiss"), `{id}-dismiss`: the owner stops showing it, and
    /// remembers.
    #[must_use]
    pub fn on_dismiss(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.dismiss = Some((label.into(), Rc::new(handler)));
        self
    }
}

impl Styled for Hint {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Hint {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let id = self.id;
        div()
            .id(id.clone())
            .test_support()
            .role(Role::Status)
            .aria_label(self.text.clone())
            .flex()
            .items_center()
            .gap(Space::Sm)
            .typography(Typography::Sm)
            .text_color(muted)
            .child(Icon::new(self.icon).flex_shrink_0())
            .child(div().flex_1().min_w_0().child(self.text.clone()).test_text(self.text))
            .when_some(self.action, |hint, (label, handler)| {
                hint.child(
                    Button::new(ElementId::Name(format!("{id}-action").into()), label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .on_click(move |event, window, cx| handler(event, window, cx)),
                )
            })
            .when_some(self.dismiss, |hint, (label, handler)| {
                hint.child(
                    Button::icon(ElementId::Name(format!("{id}-dismiss").into()), IconName::Close, label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .on_click(move |event, window, cx| handler(event, window, cx)),
                )
            })
            .refine_style(&self.style)
    }
}

impl std::fmt::Debug for Hint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hint")
            .field("id", &self.id)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}
