use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::actions::ClickHandler;
use crate::tokens::{ControlSize, Space, Tone, TypographyExt as _};
use crate::{Button, ButtonVariant};

/// A quiet line about something the user may want to know and can act on, not an error that
/// stops them: what is off and how to turn it on ("Sorted by your rules only: choose a model in
/// Settings › AI providers"), or work that failed and can be tried again (a brief, with its
/// icon in the warning [`tone`](Self::tone)); an action for it, and a close its owner remembers.
///
/// Quieter than an [`Alert`](crate::Alert): muted text, no colour wash, no border; an action
/// besides the close. Role `Status`, named by its text. Its text has the width it needs: the
/// action goes under it when both don't fit on one line, and the icon stays on its first line.
/// Placed by its owner: under a panel's header with [`SidePanel::notice`](crate::SidePanel::notice).
#[derive(IntoElement)]
pub struct Hint {
    id: ElementId,
    text: SharedString,
    icon: IconName,
    tone: Option<Tone>,
    action: Option<(SharedString, ClickHandler)>,
    close: Option<(SharedString, ClickHandler)>,
    style: StyleRefinement,
}

impl Hint {
    /// A hint saying `text`, translated by its owner.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            icon: IconName::Info,
            tone: None,
            action: None,
            close: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its icon, before the text: [`IconName::Info`] unless given.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = icon;
        self
    }

    /// Its icon's colour, from the tokens: muted as its text unless given ([`Tone::Warning`]
    /// for work that failed).
    #[must_use]
    pub fn tone(mut self, tone: Tone) -> Self {
        self.tone = Some(tone);
        self
    }

    /// A button named `label` ("Open settings"), `{id}-action`, and what it does.
    #[must_use]
    pub fn on_action(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.action = Some((label.into(), Rc::new(handler)));
        self
    }

    /// A × button named `label` ("Dismiss"), `{id}-close`, as on an [`Alert`](crate::Alert): the
    /// owner stops showing it, and remembers.
    #[must_use]
    pub fn on_close(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.close = Some((label.into(), Rc::new(handler)));
        self
    }

    /// Its line without an id, a role or a name, for an owner that is them: the icon on the
    /// first line of the text, the action after it (under it when they don't fit), the close at
    /// the end.
    pub(crate) fn into_line(self, cx: &App) -> gpui_kit::Div {
        let id = self.id;
        // The text and its icon centred on the buttons' line, whichever wraps.
        let inset = ControlSize::Sm.text_inset();
        div()
            .flex()
            .items_start()
            .gap(Space::Sm)
            .typography(ControlSize::Sm.typography())
            .text_color(cx.theme().muted_foreground)
            .child(
                div()
                    .id((id.clone(), "icon"))
                    .test_support()
                    .flex_shrink_0()
                    .mt(inset)
                    .child(Icon::new(self.icon).when_some(self.tone, |icon, tone| icon.text_color(tone.color(cx)))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap_x(Space::Sm)
                    // As wide as its text, down to the line's width: the action wraps first.
                    .child(
                        div()
                            .id((id.clone(), "text"))
                            .test_support()
                            .flex_grow(1.)
                            .flex_shrink(1.)
                            .min_w_0()
                            .mt(inset)
                            .child(self.text.clone())
                            .test_text(self.text),
                    )
                    .when_some(self.action, |line, (label, handler)| {
                        line.child(
                            Button::new(ElementId::Name(format!("{id}-action").into()), label)
                                .variant(ButtonVariant::Ghost)
                                .size(ControlSize::Sm)
                                .on_click(move |event, window, cx| handler(event, window, cx)),
                        )
                    }),
            )
            .when_some(self.close, |line, (label, handler)| {
                line.child(
                    Button::icon(ElementId::Name(format!("{id}-close").into()), IconName::Close, label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .on_click(move |event, window, cx| handler(event, window, cx)),
                )
            })
    }
}

impl Styled for Hint {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Hint {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id.clone();
        let text = self.text.clone();
        self.into_line(cx)
            .id(id)
            .test_support()
            .role(Role::Status)
            .aria_label(text)
            .refine_style(&style)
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
