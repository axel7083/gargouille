use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::checkbox::Checkbox as KitCheckbox;
use gpui_kit::component::radio::{Radio, RadioGroup as KitRadioGroup};
use gpui_kit::component::switch::Switch as KitSwitch;
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ActiveDensity as _, ControlSize, Space, TypographyExt as _};

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// A yes or no, with its label beside it: an option among several that can all be on.
///
/// Follows [shadcn-svelte's checkbox](https://www.shadcn-svelte.com/docs/components/checkbox).
#[derive(IntoElement)]
pub struct Checkbox {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    checked: Option<bool>,
    disabled: bool,
    size: Option<ControlSize>,
    on_change: Option<ChangeHandler>,
}

impl Checkbox {
    /// An unchecked checkbox labelled `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            checked: Some(false),
            disabled: false,
            size: None,
            on_change: None,
        }
    }

    /// Whether it is checked.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    /// Neither checked nor unchecked: some of what it stands for is checked.
    #[must_use]
    pub fn indeterminate(mut self) -> Self {
        self.checked = None;
        self
    }

    /// Whether it can be changed.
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

    /// What a change does, given the new state.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let mut checkbox = KitCheckbox::new(self.id)
            .label(self.label.clone())
            .accessibility_label(self.label)
            .checked(self.checked.unwrap_or(false))
            .indeterminate(self.checked.is_none())
            .disabled(self.disabled)
            .with_size(size.content())
            .typography(size.typography());
        if let Some(handler) = self.on_change {
            checkbox = checkbox.on_change(move |checked, window, cx| handler(checked, window, cx));
        }
        (checkbox).refine_style(&style)
    }
}

impl Styled for Checkbox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// An on or off that takes effect at once: a setting.
///
/// Follows [shadcn-svelte's switch](https://www.shadcn-svelte.com/docs/components/switch).
#[derive(IntoElement)]
pub struct Switch {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    checked: bool,
    disabled: bool,
    size: Option<ControlSize>,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    /// A switch, off, labelled `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            checked: false,
            disabled: false,
            size: None,
            on_change: None,
        }
    }

    /// Whether it is on.
    #[must_use]
    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Whether it can be changed.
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

    /// What a change does, given the new state.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let mut switch = KitSwitch::new(self.id)
            .label(self.label.clone())
            .accessibility_label(self.label)
            .checked(self.checked)
            .disabled(self.disabled)
            .with_size(size.content())
            .typography(size.typography());
        if let Some(handler) = self.on_change {
            switch =
                switch.on_change(move |checked: &bool, window: &mut Window, cx: &mut App| handler(checked, window, cx));
        }
        (switch).refine_style(&style)
    }
}

impl Styled for Switch {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// One choice among a few, all visible.
///
/// Follows [shadcn-svelte's radio group](https://www.shadcn-svelte.com/docs/components/radio-group).
#[derive(IntoElement)]
pub struct RadioGroup {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    options: Vec<SharedString>,
    selected: Option<usize>,
    horizontal: bool,
    disabled: bool,
    size: Option<ControlSize>,
    on_change: Option<SelectHandler>,
}

impl RadioGroup {
    /// A group with no option; `label` says what is chosen.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            options: Vec::new(),
            selected: None,
            horizontal: false,
            disabled: false,
            size: None,
            on_change: None,
        }
    }

    /// Adds an option; repeat for several.
    #[must_use]
    pub fn option(mut self, label: impl Into<SharedString>) -> Self {
        self.options.push(label.into());
        self
    }

    /// The chosen option, by its index.
    #[must_use]
    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    /// Side by side instead of one under the other.
    #[must_use]
    pub fn horizontal(mut self, horizontal: bool) -> Self {
        self.horizontal = horizontal;
        self
    }

    /// Whether it can be changed.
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

    /// What a choice does, given the chosen index.
    #[must_use]
    pub fn on_change(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for RadioGroup {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let group = if self.horizontal {
            KitRadioGroup::horizontal((self.id.clone(), "radios"))
        } else {
            KitRadioGroup::vertical((self.id.clone(), "radios"))
        };
        let group_id = self.id.clone();
        let options = self.options.into_iter().enumerate().map(|(index, label)| {
            Radio::new(ElementId::Name(format!("{group_id}-{index}").into()))
                .label(label)
                .with_size(size.content())
                .typography(size.typography())
        });
        let mut group = group
            .children(options)
            .selected_index(self.selected)
            .disabled(self.disabled)
            .gap(Space::Sm);
        if let Some(handler) = self.on_change {
            group = group.on_change(move |index, window, cx| handler(index, window, cx));
        }
        (div()
            .id(self.id)
            .test_support()
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .child(group))
        .refine_style(&style)
    }
}

impl Styled for RadioGroup {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Checkbox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Checkbox")
            .field("id", &self.id)
            .field("checked", &self.checked)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Switch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Switch")
            .field("id", &self.id)
            .field("checked", &self.checked)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for RadioGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RadioGroup")
            .field("id", &self.id)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}
