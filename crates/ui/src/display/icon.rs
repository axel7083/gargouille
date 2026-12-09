//! An icon on its own: before a row's text, in a message.

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon as KitIcon, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::Space;

/// How big an [`Icon`] is, by the text beside it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IconSize {
    /// 12 px: in small text, a count, a meta line.
    Sm,
    /// 16 px: beside body text, the default.
    #[default]
    Md,
    /// 24 px: alone, above a title (an empty state).
    Lg,
}

impl IconSize {
    fn space(self) -> Space {
        match self {
            Self::Sm => Space::Md,
            Self::Md => Space::Lg,
            Self::Lg => Space::Xl,
        }
    }
}

/// The colour of an [`Icon`], by what it says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum IconTone {
    /// The text's colour.
    #[default]
    Default,
    /// Says less: beside secondary text.
    Muted,
    /// The accent.
    Primary,
    /// Something done or passing.
    Success,
    /// Something to watch.
    Warning,
    /// Something wrong.
    Danger,
    /// Something to know.
    Info,
}

/// An icon on its own, at a size from the tokens and in a colour that says something: the ⓘ before
/// a connection's problem, a feed's kind on its row.
///
/// Decorative by default: hidden from assistive technology, the text beside it says it all. With
/// [`Icon::label`], it carries meaning (a warning with no text) and is an image with that name.
#[derive(IntoElement)]
pub struct Icon {
    style: StyleRefinement,
    name: IconName,
    size: IconSize,
    tone: IconTone,
    label: Option<(ElementId, SharedString)>,
}

impl Icon {
    /// The icon `icon`, decorative, at the body text's size and colour.
    #[must_use]
    pub fn new(icon: IconName) -> Self {
        Self {
            style: StyleRefinement::default(),
            name: icon,
            size: IconSize::default(),
            tone: IconTone::default(),
            label: None,
        }
    }

    /// Its size.
    #[must_use]
    pub fn size(mut self, size: IconSize) -> Self {
        self.size = size;
        self
    }

    /// Its colour.
    #[must_use]
    pub fn tone(mut self, tone: IconTone) -> Self {
        self.tone = tone;
        self
    }

    /// What it means, read by assistive technology: it is no longer decorative, but an image
    /// named `label`, found by `id`.
    #[must_use]
    pub fn label(mut self, id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        self.label = Some((id.into(), label.into()));
        self
    }
}

impl RenderOnce for Icon {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let theme = cx.theme();
        let color = match self.tone {
            IconTone::Default => theme.foreground,
            IconTone::Muted => theme.muted_foreground,
            IconTone::Primary => theme.primary,
            IconTone::Success => theme.success,
            IconTone::Warning => theme.warning,
            IconTone::Danger => theme.danger,
            IconTone::Info => theme.info,
        };
        let side = self.size.space();
        let icon = div()
            .flex_shrink_0()
            .size(side)
            .flex()
            .items_center()
            .justify_center()
            .child(KitIcon::new(self.name).size(side).text_color(color))
            .refine_style(&style);
        // Without a name, no role: assistive technology passes it by.
        match self.label {
            Some((id, label)) => icon
                .id(id)
                .test_support()
                .role(Role::Image)
                .aria_label(label)
                .into_any_element(),
            None => icon.into_any_element(),
        }
    }
}

impl Styled for Icon {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Icon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Icon")
            .field("name", &self.name)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
