use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::tag::Tag as KitTag;
use gpui_kit::prelude::*;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::{App, ClickEvent, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize, Space};
use crate::{Button, ButtonVariant, keyboard};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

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
#[derive(IntoElement)]
pub struct Tag {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    variant: TagVariant,
    size: Option<ControlSize>,
    on_remove: Option<(SharedString, ClickHandler)>,
}

impl std::fmt::Debug for Tag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tag")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("variant", &self.variant)
            .finish_non_exhaustive()
    }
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
            on_remove: None,
        }
    }

    /// A × button at its end, `{id}-remove`, named `label` (its tooltip too: "Remove the filter:
    /// state is open"), and what removing it does. Reached with Tab; Enter, Space, Backspace or
    /// Delete on it removes the tag.
    #[must_use]
    pub fn on_remove(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_remove = Some((label.into(), Rc::new(handler)));
        self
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
        // The ×: in the tag's own colour, as tall as its text, so the tag keeps its height.
        let theme = cx.theme();
        let fg = match self.variant {
            TagVariant::Primary => theme.primary_foreground,
            TagVariant::Secondary => theme.secondary_foreground,
            TagVariant::Outline => theme.muted_foreground,
            TagVariant::Destructive => theme.danger_foreground,
            TagVariant::Success => theme.success_foreground,
            TagVariant::Warning => theme.warning_foreground,
            TagVariant::Info => theme.info_foreground,
        };
        let line = size.typography().line_height();
        let remove = self.on_remove.map(|(label, handler)| {
            let on_key = handler.clone();
            div()
                // Backspace or Delete on the focused button removes it too, as in a field of tags.
                .on_key_down(move |event, window, cx| {
                    if keyboard::removes(event) {
                        cx.stop_propagation();
                        on_key(&ClickEvent::default(), window, cx);
                    }
                })
                .child(
                    Button::icon(
                        ElementId::Name(format!("{}-remove", self.id).into()),
                        IconName::Close,
                        label,
                    )
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .h(line)
                    .w(line)
                    .text_color(fg)
                    .on_click(move |event, window, cx| handler(event, window, cx)),
                )
        });
        let has_remove = remove.is_some();
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Label)
            .aria_label(self.label.clone())
            .flex()
            .child(
                tag.with_size(size)
                    .when(has_remove, |tag| tag.pr_0().gap(Space::Xxs))
                    .child(self.label)
                    .children(remove),
            ))
        .refine_style(&style)
    }
}

impl Styled for Tag {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
