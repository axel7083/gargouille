use gpui_kit::component::StyledExt as _;
use gpui_kit::component::button::ButtonGroup as KitButtonGroup;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, Axis, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::Button;
use crate::tokens::{ActiveDensity as _, ControlSize};

type GroupClickHandler = Box<dyn Fn(usize, &mut Window, &mut App)>;

/// [`Button`]s joined into one control: a choice among a few, or related actions.
///
/// Follows [shadcn-svelte's button group](https://www.shadcn-svelte.com/docs/components/button-group).
/// Each button keeps its label and variant; the group sets their size.
#[derive(IntoElement)]
pub struct ButtonGroup {
    id: ElementId,
    label: Option<SharedString>,
    buttons: Vec<Button>,
    vertical: bool,
    size: Option<ControlSize>,
    disabled: bool,
    on_click: Option<GroupClickHandler>,
    style: StyleRefinement,
}

impl ButtonGroup {
    /// An empty group.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            buttons: Vec::new(),
            vertical: false,
            size: None,
            disabled: false,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// What the group is for, for assistive technology ("Text size").
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Adds a button; repeat for several.
    #[must_use]
    pub fn child(mut self, button: Button) -> Self {
        self.buttons.push(button);
        self
    }

    /// Stacks the buttons instead of putting them side by side.
    #[must_use]
    pub fn vertical(mut self, vertical: bool) -> Self {
        self.vertical = vertical;
        self
    }

    /// The buttons' size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// Whether the whole group can be clicked.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// What a click does, given the index of the clicked button.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl Styled for ButtonGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ButtonGroup {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.unwrap_or_else(|| cx.density().size());
        let mut group = KitButtonGroup::new((self.id.clone(), "buttons"))
            .layout(if self.vertical {
                Axis::Vertical
            } else {
                Axis::Horizontal
            })
            .with_size(size)
            .disabled(self.disabled)
            .children(self.buttons.into_iter().map(|button| button.into_kit(size)));
        if let Some(handler) = self.on_click {
            // gpui-kit gives the clicked buttons; without a multiple choice, there is one.
            group = group.on_click(move |clicked, window, cx| {
                if let Some(&index) = clicked.first() {
                    handler(index, window, cx);
                }
            });
        }
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .when_some(self.label, StatefulInteractiveElement::aria_label)
            .flex()
            .child(group)
            .refine_style(&self.style)
    }
}

impl std::fmt::Debug for ButtonGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ButtonGroup")
            .field("id", &self.id)
            .field("buttons", &self.buttons.len())
            .finish_non_exhaustive()
    }
}
