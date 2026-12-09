use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::base::TestTextExt as _;
use gpui_kit::component::{ActiveTheme as _, Colorize as _, Icon, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, ElementId, FontWeight, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div,
    transparent_white,
};

use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant};

type CloseHandler = (SharedString, Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>);

/// What an [`Alert`] is about.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AlertVariant {
    /// Something to know.
    #[default]
    Info,
    /// Something went well.
    Success,
    /// Something may go wrong.
    Warning,
    /// Something went wrong.
    Destructive,
}

/// A message that stays on the page until it no longer applies: a failed sync, an expired token.
///
/// Follows [shadcn-svelte's alert](https://www.shadcn-svelte.com/docs/components/alert), drawn as
/// gpui-kit's. For assistive technology and tests, one element of its id, named by its title and
/// message: role `Alert` when something may go or went wrong (said at once), `Status` otherwise
/// (said when the user is free). Its title and message are painted text.
#[derive(IntoElement)]
pub struct Alert {
    style: StyleRefinement,
    id: ElementId,
    variant: AlertVariant,
    title: Option<SharedString>,
    message: SharedString,
    banner: bool,
    size: Option<ControlSize>,
    on_close: Option<CloseHandler>,
}

impl Alert {
    /// An alert saying `message`.
    pub fn new(id: impl Into<ElementId>, variant: AlertVariant, message: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            variant,
            title: None,
            message: message.into(),
            banner: false,
            size: None,
            on_close: None,
        }
    }

    /// A title above the message.
    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// Across the whole width, without rounded corners: at the top of a window or panel.
    #[must_use]
    pub fn banner(mut self, banner: bool) -> Self {
        self.banner = banner;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// A close button named `label` ("Dismiss"), `{id}-close`, and what it does.
    #[must_use]
    pub fn on_close(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_close = Some((label.into(), Rc::new(handler)));
        self
    }
}

impl RenderOnce for Alert {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let theme = cx.theme();
        let (color, icon) = match self.variant {
            AlertVariant::Info => (theme.info, IconName::Info),
            AlertVariant::Success => (theme.success, IconName::CircleCheck),
            AlertVariant::Warning => (theme.warning, IconName::TriangleAlert),
            AlertVariant::Destructive => (theme.danger, IconName::CircleX),
        };
        // gpui-kit's alert: a wash of the colour, a border of it.
        let (bg, border) = (
            color.mix_oklab(transparent_white(), 0.04),
            color.mix_oklab(transparent_white(), 0.3),
        );
        let (padding_x, padding_y, gap) = match size {
            ControlSize::Sm => (Space::Md, Space::Sm, Space::Sm),
            ControlSize::Md | ControlSize::Lg => (Space::Lg, Space::Md, Space::Md),
        };
        let radius = Radius::Lg.get(cx);
        // What went wrong is said at once; what is to know or went well, when the user is free.
        let role = match self.variant {
            AlertVariant::Warning | AlertVariant::Destructive => Role::Alert,
            AlertVariant::Info | AlertVariant::Success => Role::Status,
        };
        let name: SharedString = match (&self.title, self.banner) {
            (Some(title), false) => format!("{title}: {}", self.message).into(),
            _ => self.message.clone(),
        };
        let id = self.id;
        div()
            .id(id.clone())
            .test_support()
            .role(role)
            .aria_label(name)
            .flex()
            .w_full()
            .justify_between()
            .gap(gap)
            .px(padding_x)
            .py(padding_y)
            // gpui-kit's alert's text: small; the icon sits on the first line.
            .typography(Typography::Sm)
            .text_color(color)
            .bg(bg)
            .border_1()
            .border_color(border)
            // A banner is one line: its close button centred on it.
            .map(|alert| {
                if self.banner {
                    alert.items_center()
                } else {
                    alert.rounded(radius).items_start()
                }
            })
            .refine_style(&style)
            .child(
                div()
                    .flex()
                    .flex_1()
                    .when(self.banner, |content| content.items_center())
                    .overflow_hidden()
                    .gap(gap)
                    .child(
                        div()
                            .when(!self.banner, |slot| slot.mt(Space::Xxs))
                            .child(Icon::new(icon)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap(Space::Xxs)
                            .overflow_hidden()
                            .when_some(self.title.filter(|_| !self.banner), |text, title| {
                                text.child(
                                    div()
                                        .w_full()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(title.clone())
                                        .test_text(title),
                                )
                            })
                            .child(div().child(self.message.clone()).test_text(self.message)),
                    ),
            )
            .when_some(self.on_close, |alert, (label, handler)| {
                // A button as any other: reached with Tab, named, Enter and Space close.
                alert.child(
                    Button::icon(ElementId::Name(format!("{id}-close").into()), IconName::Close, label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .on_click(move |event, window, cx| handler(event, window, cx)),
                )
            })
    }
}

impl Styled for Alert {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Alert {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Alert")
            .field("id", &self.id)
            .field("variant", &self.variant)
            .field("message", &self.message)
            .finish_non_exhaustive()
    }
}
