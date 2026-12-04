use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Toggle as KitToggle, ToggleGroup as KitToggleGroup, ToggleVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use super::button::Icon;
use crate::tokens::{ActiveDensity as _, ControlSize, TypographyExt as _};

type ToggleHandler = Box<dyn Fn(&bool, &mut Window, &mut App)>;
type GroupHandler = Box<dyn Fn(&Vec<bool>, &mut Window, &mut App)>;

/// A button that stays pressed: a filter, a view option.
///
/// Follows [shadcn-svelte's toggle](https://www.shadcn-svelte.com/docs/components/toggle). Its
/// label is its accessible name; an icon-only toggle shows it as a tooltip.
#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    label: SharedString,
    icon: Icon,
    outline: bool,
    checked: bool,
    disabled: bool,
    size: Option<ControlSize>,
    on_click: Option<ToggleHandler>,
    style: StyleRefinement,
}

impl Toggle {
    /// A toggle showing `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: Icon::None,
            outline: false,
            checked: false,
            disabled: false,
            size: None,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// A toggle showing `icon` alone; `label` is its accessible name and its tooltip.
    pub fn icon(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        let mut toggle = Self::new(id, label);
        toggle.icon = Icon::Alone(icon);
        toggle
    }

    /// An icon before the label.
    #[must_use]
    pub fn leading_icon(mut self, icon: IconName) -> Self {
        self.icon = Icon::Leading(icon);
        self
    }

    /// With a border, for a toggle standing alone among other controls.
    #[must_use]
    pub fn outline(mut self, outline: bool) -> Self {
        self.outline = outline;
        self
    }

    /// Whether it is pressed.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Whether it can be pressed.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// What pressing it does, given its new state.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    fn into_kit(self, size: ControlSize) -> KitToggle {
        // gpui-kit takes a toggle's accessible name from its tooltip.
        let icon_only = matches!(self.icon, Icon::Alone(_));
        let mut toggle = KitToggle::new(self.id)
            .with_size(size.content())
            .checked(self.checked)
            .disabled(self.disabled)
            .tooltip(self.label.clone());
        if self.outline {
            toggle = toggle.outline();
        }
        match self.icon {
            Icon::None => toggle = toggle.child(self.label),
            Icon::Leading(icon) => toggle = toggle.child(gpui_kit::component::Icon::new(icon)).child(self.label),
            Icon::Alone(icon) => toggle = toggle.child(gpui_kit::component::Icon::new(icon)),
        }
        if let Some(handler) = self.on_click {
            toggle = toggle.on_click(handler);
        }
        toggle = toggle.h(size.height()).typography(size.typography());
        toggle = if icon_only {
            toggle.w(size.height()).px_0()
        } else {
            toggle.px(size.padding_x())
        };
        toggle.style().refine(&self.style);
        toggle
    }
}

impl Styled for Toggle {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Toggle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.unwrap_or_else(|| cx.density().size());
        self.into_kit(size)
    }
}

impl std::fmt::Debug for Toggle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Toggle")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("checked", &self.checked)
            .finish_non_exhaustive()
    }
}

/// [`Toggle`]s side by side: several filters, or one choice among a few.
///
/// Follows [shadcn-svelte's toggle group](https://www.shadcn-svelte.com/docs/components/toggle-group).
#[derive(IntoElement)]
pub struct ToggleGroup {
    id: ElementId,
    label: SharedString,
    toggles: Vec<Toggle>,
    single: bool,
    segmented: bool,
    outline: bool,
    size: Option<ControlSize>,
    on_click: Option<GroupHandler>,
    style: StyleRefinement,
}

impl ToggleGroup {
    /// An empty group; `label` says what its toggles choose ("View", "Show").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            toggles: Vec::new(),
            single: false,
            segmented: false,
            outline: false,
            size: None,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// Adds a toggle; repeat for several.
    #[must_use]
    pub fn child(mut self, toggle: Toggle) -> Self {
        self.toggles.push(toggle);
        self
    }

    /// At most one toggle pressed at a time.
    #[must_use]
    pub fn single(mut self, single: bool) -> Self {
        self.single = single;
        self
    }

    /// Joined into one control, without gaps.
    #[must_use]
    pub fn segmented(mut self, segmented: bool) -> Self {
        self.segmented = segmented;
        self
    }

    /// With borders.
    #[must_use]
    pub fn outline(mut self, outline: bool) -> Self {
        self.outline = outline;
        self
    }

    /// The toggles' size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// What a press does, given the new state of every toggle.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&Vec<bool>, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl Styled for ToggleGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ToggleGroup {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.unwrap_or_else(|| cx.density().size());
        let mut group = KitToggleGroup::new((self.id.clone(), "toggles"))
            .with_size(size)
            .children(self.toggles.into_iter().map(|toggle| toggle.into_kit(size)));
        if self.single {
            group = group.single();
        }
        if self.segmented {
            group = group.segmented();
        }
        if self.outline {
            group = group.outline();
        }
        if let Some(handler) = self.on_click {
            group = group.on_click(handler);
        }
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .aria_label(self.label)
            .flex()
            .child(group)
            .refine_style(&self.style)
    }
}

impl std::fmt::Debug for ToggleGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToggleGroup")
            .field("id", &self.id)
            .field("toggles", &self.toggles.len())
            .finish_non_exhaustive()
    }
}
