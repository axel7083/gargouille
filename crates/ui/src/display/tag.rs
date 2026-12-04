use gpui_kit::StyleRefinement;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::tag::Tag as KitTag;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize};

/// What a [`Tag`] looks like, by what it says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TagVariant {
    /// Stands out.
    Primary,
    /// The default: a neutral fact.
    #[default]
    Secondary,
    /// Only a border: a fact among many, on a busy row.
    Outline,
    /// Something wrong or removed.
    Destructive,
    /// Something done or passing.
    Success,
    /// Something needing attention.
    Warning,
    /// Something to know.
    Info,
}

/// A short fact as a word in a pill: a state, a kind, a label.
///
/// Follows [shadcn-svelte's badge](https://www.shadcn-svelte.com/docs/components/badge); gpui-kit
/// calls it a tag, and its `Badge` is a count on top of something ([`Badge`](crate::Badge)).
#[derive(Debug, IntoElement)]
pub struct Tag {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    variant: TagVariant,
    size: Option<ControlSize>,
}

impl Tag {
    /// A tag showing `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            variant: TagVariant::default(),
            size: None,
        }
    }

    /// What it looks like.
    #[must_use]
    pub fn variant(mut self, variant: TagVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }
}

impl RenderOnce for Tag {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let tag = match self.variant {
            TagVariant::Primary => KitTag::primary(),
            TagVariant::Secondary => KitTag::secondary(),
            TagVariant::Outline => KitTag::secondary().outline(),
            TagVariant::Destructive => KitTag::danger(),
            TagVariant::Success => KitTag::success(),
            TagVariant::Warning => KitTag::warning(),
            TagVariant::Info => KitTag::info(),
        };
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Label)
            .aria_label(self.label.clone())
            .flex()
            .child(tag.with_size(size).child(self.label)))
        .refine_style(&style)
    }
}

impl Styled for Tag {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
