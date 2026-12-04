use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::alert::{Alert as KitAlert, AlertVariant as KitVariant};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, SharedString, Window};

use crate::tokens::{ActiveDensity as _, ControlSize};

type CloseHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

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
/// Follows [shadcn-svelte's alert](https://www.shadcn-svelte.com/docs/components/alert). Role
/// `Alert`.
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

    /// A close button, and what it does.
    #[must_use]
    pub fn on_close(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Alert {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let (variant, icon) = match self.variant {
            AlertVariant::Info => (KitVariant::Info, IconName::Info),
            AlertVariant::Success => (KitVariant::Success, IconName::CircleCheck),
            AlertVariant::Warning => (KitVariant::Warning, IconName::TriangleAlert),
            AlertVariant::Destructive => (KitVariant::Error, IconName::CircleX),
        };
        let mut alert = KitAlert::new(self.id, self.message)
            .with_variant(variant)
            .icon(icon)
            .with_size(size);
        if let Some(title) = self.title {
            alert = alert.title(title);
        }
        if self.banner {
            alert = alert.banner();
        }
        if let Some(handler) = self.on_close {
            alert = alert.on_close(move |event, window, cx| handler(event, window, cx));
        }
        (alert).refine_style(&style)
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
