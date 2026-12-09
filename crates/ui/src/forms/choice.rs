use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::checkbox::Checkbox as KitCheckbox;
use gpui_kit::component::radio::{Radio, RadioGroup as KitRadioGroup};
use gpui_kit::component::switch::Switch as KitSwitch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, Icon, IconName, Sizable as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div};

use crate::keyboard;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Space, TypographyExt as _};
use crate::{Kbd, Label};

type ChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// A yes or no, with its label beside it: an option among several that can all be on.
///
/// Follows [shadcn-svelte's checkbox](https://www.shadcn-svelte.com/docs/components/checkbox).
#[derive(IntoElement)]
pub struct Checkbox {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    accessible_label: Option<SharedString>,
    checked: Option<bool>,
    disabled: bool,
    tab_stop: bool,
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
            accessible_label: None,
            checked: Some(false),
            disabled: false,
            tab_stop: true,
            size: None,
            on_change: None,
        }
    }

    /// What assistive technology reads instead of its label, when the label alone is not enough:
    /// "Viewed tokio/src/lib.rs" for a "Viewed" box repeated per file.
    #[must_use]
    pub fn accessible_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessible_label = Some(label.into());
        self
    }

    /// Whether Tab reaches it: off in a row of a list or tree, whose keys reach it instead.
    #[must_use]
    pub fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_stop = tab_stop;
        self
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
        // No label drawn when it has none (its name then comes from `accessible_label`).
        let mut checkbox = KitCheckbox::new(self.id)
            .when(!self.label.is_empty(), |checkbox| checkbox.label(self.label.clone()))
            .accessibility_label(self.accessible_label.unwrap_or(self.label))
            .checked(self.checked.unwrap_or(false))
            .indeterminate(self.checked.is_none())
            .disabled(self.disabled)
            .tab_stop(self.tab_stop)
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
    label_hidden: bool,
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
            label_hidden: false,
            size: None,
            on_change: None,
        }
    }

    /// Its label named for assistive technology only, not drawn: the row it ends already
    /// says what it switches.
    #[must_use]
    pub fn label_hidden(mut self, hidden: bool) -> Self {
        self.label_hidden = hidden;
        self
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
        let mut switch = KitSwitch::new(self.id);
        if !self.label_hidden {
            switch = switch.label(self.label.clone());
        }
        let mut switch = switch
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
    options: Vec<(SharedString, Option<SharedString>)>,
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

    /// Adds an option; repeat for several. Its radio is `{id}-{index}`: `theme-0`, `theme-1`…
    #[must_use]
    pub fn option(mut self, label: impl Into<SharedString>) -> Self {
        self.options.push((label.into(), None));
        self
    }

    /// Adds an option with a line under its label saying what it means, also its accessible
    /// description; repeat for several.
    #[must_use]
    pub fn option_with_description(
        mut self,
        label: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        self.options.push((label.into(), Some(description.into())));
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
        let options = self
            .options
            .into_iter()
            .enumerate()
            .map(|(index, (label, description))| {
                let id = ElementId::Name(format!("{group_id}-{index}").into());
                let radio = Radio::new(id.clone())
                    .label(label)
                    .with_size(size.content())
                    .typography(size.typography());
                match description {
                    Some(description) => radio
                        .aria_description(description.clone())
                        .child(Label::secondary(description).id((id, "description"))),
                    None => radio,
                }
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

type CardClickHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// One choice drawn as a card: its mark (a dot for one choice, a box for several), its label,
/// what it means, and the key that picks it. For a question an agent asks, a plan to choose.
/// A tab stop: Enter or Space picks it as a click does.
///
/// Follows the choices of [shadcn-svelte's questionnaire](https://www.shadcn-svelte.com/docs/components/questionnaire).
#[derive(IntoElement)]
pub struct ChoiceCard {
    id: ElementId,
    label: SharedString,
    description: Option<SharedString>,
    selected: bool,
    multiple: bool,
    key: Option<&'static str>,
    on_click: Option<CardClickHandler>,
    style: StyleRefinement,
}

impl ChoiceCard {
    /// A choice labelled `label`, among others of which one is picked.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            description: None,
            selected: false,
            multiple: false,
            key: None,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// What it means, under its label.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Whether it is picked.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// One of several that may all be picked: a box instead of a dot.
    #[must_use]
    pub fn multiple(mut self, multiple: bool) -> Self {
        self.multiple = multiple;
        self
    }

    /// The key that picks it, shown at its end ("a").
    #[must_use]
    pub fn key(mut self, key: &'static str) -> Self {
        self.key = Some(key);
        self
    }

    /// What picking it does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Styled for ChoiceCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ChoiceCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (border, accent, active, muted, on_accent) = (
            theme.border,
            theme.primary,
            theme.list_active,
            theme.muted_foreground,
            theme.primary_foreground,
        );
        let radius = Radius::Lg.get(cx);
        // Only a choice that can be picked takes the focus.
        let stop = self.on_click.as_ref().map(|_| keyboard::tab_stop(&self.id, window, cx));
        let ring = stop.as_ref().is_some_and(|(_, ring)| *ring);
        let selected = self.selected;
        let mark = if self.multiple {
            div()
                .mt(Space::Xxs)
                .size(Space::Lg)
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(Radius::Sm.get(cx))
                .border_1()
                .border_color(if selected { accent } else { muted })
                .when(selected, |mark| {
                    mark.bg(accent)
                        .child(Icon::new(IconName::Check).size(Space::Md).text_color(on_accent))
                })
        } else {
            div()
                .mt(Space::Xxs)
                .size(Space::Lg)
                .flex_shrink_0()
                .rounded_full()
                .border_1()
                .border_color(if selected { accent } else { muted })
                .when(selected, |dot| dot.border_4())
        };
        let click = self.on_click;
        div()
            .id(self.id.clone())
            .test_support()
            .role(if self.multiple {
                Role::CheckBox
            } else {
                Role::RadioButton
            })
            .aria_label(self.label.clone())
            .aria_selected(selected)
            .when_some(stop.map(|(focus, _)| focus), |card, focus| card.track_focus(&focus))
            .flex()
            .items_start()
            .gap(Space::Md)
            .p(Space::Md)
            .rounded(radius)
            .border_1()
            .border_color(if selected { accent } else { border })
            .when(ring, |card| card.focus_ring_style(window, cx))
            .when(selected, |card| card.bg(active))
            .when_some(click, |card, handler| {
                card.cursor_pointer().on_click(move |_, window, cx| handler(window, cx))
            })
            .child(mark)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(
                        Label::new(self.label)
                            .id((self.id.clone(), "label"))
                            .font_weight(FontWeight::MEDIUM),
                    )
                    .children(
                        self.description
                            .map(|description| Label::secondary(description).id((self.id.clone(), "description"))),
                    ),
            )
            .children(
                self.key
                    .and_then(|key| gpui_kit::Keystroke::parse(key).ok())
                    .map(|keystroke| Kbd::new((self.id.clone(), "key"), keystroke)),
            )
            .refine_style(&self.style)
    }
}

impl std::fmt::Debug for ChoiceCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChoiceCard")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
