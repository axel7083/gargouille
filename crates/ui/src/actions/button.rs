use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button as KitButton, ButtonVariant as KitVariant, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, FocusHandle, SharedString, StyleRefinement, Window, div};

use crate::Cut;
use crate::tokens::{ActiveDensity as _, ControlSize, Space, TypographyExt as _, Width};

pub(crate) type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// Where a button or toggle shows an icon.
#[derive(Clone, Copy)]
pub(crate) enum Icon {
    /// The label alone.
    None,
    /// An icon, then the label.
    Leading(IconName),
    /// The icon alone; the label is the accessible name and the tooltip.
    Alone(IconName),
}

/// What a [`Button`] looks like, by how much it stands out.
///
/// Follows [shadcn-svelte's button](https://www.shadcn-svelte.com/docs/components/button).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ButtonVariant {
    /// The one emphasised commitment of a place: Save, Merge.
    Primary,
    /// A second action beside a primary one.
    Secondary,
    /// The default: an action among others.
    #[default]
    Outline,
    /// Low emphasis: toolbars, actions repeated on every row.
    Ghost,
    /// Destroys or removes something: Delete, Remove.
    Destructive,
    /// Leaves the app: a web page, documentation.
    Link,
}

/// A button: a text, an icon and a text, or an icon alone.
///
/// Its label is its accessible name; an icon-only button shows it as a tooltip. Drawn at the
/// density's [`ControlSize`] unless given one.
///
/// ```ignore
/// Button::new("save", text("settings.save")).variant(ButtonVariant::Primary).on_click(|_, _, _| {})
/// Button::icon("refresh", IconName::Redo, text("inbox.refresh")).variant(ButtonVariant::Ghost)
/// ```
#[derive(Clone, IntoElement)]
pub struct Button {
    id: ElementId,
    label: SharedString,
    icon: Icon,
    /// What is drawn before the label instead of an icon, made anew each time it renders.
    leading: Option<Rc<dyn Fn() -> gpui_kit::AnyElement>>,
    variant: ButtonVariant,
    size: Option<ControlSize>,
    disabled: bool,
    loading: bool,
    selected: bool,
    tooltip: Option<SharedString>,
    shortcut: Option<Shortcut>,
    on_click: Option<ClickHandler>,
    tab_order: TabOrder,
    focus: Option<FocusHandle>,
    expanded: Option<bool>,
    /// Its accessible name, when its label alone doesn't say what it does.
    name: Option<SharedString>,
    /// What becomes of a label too long for it.
    label_fit: LabelFit,
    style: StyleRefinement,
}

/// The action a [`Button`]'s keys run, and the key context they are bound in: the keys its
/// tooltip shows.
#[derive(Clone)]
pub(crate) struct Shortcut {
    action: Rc<dyn gpui_kit::Action>,
    context: Option<SharedString>,
}

impl Shortcut {
    /// The keys bound to `action` in `context`.
    pub(crate) fn new(action: &dyn gpui_kit::Action, context: Option<&str>) -> Self {
        Self {
            action: Rc::from(action.boxed_clone()),
            context: context.map(|context| context.to_owned().into()),
        }
    }
}

/// What becomes of a [`Button`]'s label too long for the room it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LabelFit {
    /// One line, the button as wide as it.
    Line,
    /// One line, cut in its middle past this width.
    CutMiddle(Width),
    /// As many lines as it takes, the button as tall as them.
    Wrap,
}

impl LabelFit {
    /// `label` drawn so; `None` when gpui-kit's own label does it.
    fn apply(self, label: SharedString) -> Option<gpui_kit::Div> {
        match self {
            Self::Line => None,
            Self::CutMiddle(width) => Some(Cut::Middle.apply(div().max_w(width)).child(label)),
            Self::Wrap => Some(div().min_w_0().whitespace_normal().child(label)),
        }
    }
}

/// Whether Tab stops on a [`Button`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TabOrder {
    In,
    Out,
}

impl Button {
    /// A button showing `label`.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: Icon::None,
            leading: None,
            variant: ButtonVariant::default(),
            size: None,
            disabled: false,
            loading: false,
            selected: false,
            tooltip: None,
            shortcut: None,
            on_click: None,
            tab_order: TabOrder::In,
            expanded: None,
            focus: None,
            name: None,
            label_fit: LabelFit::Line,
            style: StyleRefinement::default(),
        }
    }

    /// A button showing `icon` alone; `label` is its accessible name and its tooltip.
    pub fn icon(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        let mut button = Self::new(id, label);
        button.icon = Icon::Alone(icon);
        button
    }

    /// An icon before the label.
    #[must_use]
    pub fn leading_icon(mut self, icon: IconName) -> Self {
        self.icon = Icon::Leading(icon);
        self
    }

    /// What `leading` makes before the label, in place of an icon: a picture the icon set does
    /// not have (a brand's mark, an avatar). Made anew each time the button renders; a spinner
    /// replaces it while [`loading`](Self::loading).
    #[must_use]
    pub fn leading<E: IntoElement>(mut self, leading: impl Fn() -> E + 'static) -> Self {
        self.leading = Some(Rc::new(move || leading().into_any_element()));
        self
    }

    /// How much it stands out.
    #[must_use]
    pub fn variant(mut self, variant: ButtonVariant) -> Self {
        self.variant = variant;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// Whether it can be clicked.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Whether its action is running: a spinner replaces the icon, and it cannot be clicked.
    #[must_use]
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    /// Whether it is the selected one of a set.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// A tooltip; an icon-only button has its label as tooltip already.
    #[must_use]
    pub fn tooltip(mut self, tooltip: impl Into<SharedString>) -> Self {
        self.tooltip = Some(tooltip.into());
        self
    }

    /// The keys that do what it does, shown after its tooltip ("Hide the inbox  Ctrl+B"): those
    /// the keymap binds to `action` in `context` (its key context, as bound), in each platform's
    /// own symbols. A rebinding shows without more. A button with a label shows it as its
    /// tooltip, then the keys.
    #[must_use]
    pub fn shortcut(mut self, action: &dyn gpui_kit::Action, context: Option<&str>) -> Self {
        self.shortcut = Some(Shortcut::new(action, context));
        self
    }

    /// [`Button::shortcut`], from a [`Shortcut`] its owner keeps.
    #[must_use]
    pub(crate) fn with_shortcut(mut self, shortcut: Option<Shortcut>) -> Self {
        self.shortcut = shortcut;
        self
    }

    /// What a click does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// Its size, or `default` when it was given none.
    pub(crate) fn size_or(&self, default: ControlSize) -> ControlSize {
        self.size.unwrap_or(default)
    }

    /// Its element id: what keeps the state of what it opens.
    pub(crate) fn id(&self) -> &ElementId {
        &self.id
    }

    /// Whether it shows an icon alone.
    pub(crate) fn is_icon_only(&self) -> bool {
        matches!(self.icon, Icon::Alone(_))
    }

    /// gpui-kit's button at `size`, for this one and for [`ButtonGroup`](crate::ButtonGroup).
    /// Whether Tab stops on it: not while it is hidden among a row's hover actions the
    /// keyboard is not on ([`Item::hover_action`](crate::Item::hover_action)).
    pub(crate) fn tab_stop(mut self, tab_stop: bool) -> Self {
        self.tab_order = if tab_stop { TabOrder::In } else { TabOrder::Out };
        self
    }

    /// Its label: its accessible name.
    pub(crate) fn label(&self) -> &SharedString {
        &self.label
    }

    /// How wide it is drawn at `size` with room for all of its label: whether a narrower one
    /// shortens it.
    pub(crate) fn natural_width(&self, size: ControlSize, window: &mut Window, cx: &mut App) -> gpui_kit::Pixels {
        // Its look, every part of it, without its handlers and focus, measured on its own.
        let mut twin = self.clone();
        twin.id = (self.id.clone(), "natural").into();
        twin.on_click = None;
        twin.focus = None;
        twin.into_kit(size)
            .into_any_element()
            .layout_as_root(
                gpui_kit::size(
                    gpui_kit::AvailableSpace::MaxContent,
                    gpui_kit::AvailableSpace::MaxContent,
                ),
                window,
                cx,
            )
            .width
    }

    /// Its accessible name, when what it shows doesn't say what it does: a setting showing its
    /// value ("New worktree") named with what it sets ("Worktree: New worktree").
    #[must_use]
    pub fn accessible_name(mut self, name: impl Into<SharedString>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Cuts its label in its middle past `width` (a reference, a repository's `owner/name`), or
    /// when the button is narrower than its label, so both ends stay.
    pub(crate) fn cut_in_middle(mut self, width: Width) -> Self {
        self.label_fit = LabelFit::CutMiddle(width);
        self
    }

    /// Wraps a label wider than the room it has, the button growing taller, for words that must
    /// be read whole before a click (what an agent is allowed to do). On one line it looks as
    /// any button.
    pub(crate) fn wrap_label(mut self) -> Self {
        self.label_fit = LabelFit::Wrap;
        self
    }

    /// Whether what it shows or hides is shown: a disclosure says so to assistive technologies.
    pub(crate) fn aria_expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// Tracks its focus with its owner's `focus` handle, so the owner can give it the focus
    /// (`window.focus(&focus, cx)`): the action of an empty place once what had the focus is
    /// gone. A tab stop as any button, its ring shown when the last input was a key. A handle
    /// the button alone tracks, kept in the owner's state: not one made per render (the focus
    /// goes with it), nor one another element tracks (both would seem focused).
    #[must_use]
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    pub(crate) fn into_kit(self, size: ControlSize) -> KitButton {
        let variant = match self.variant {
            ButtonVariant::Primary => KitVariant::Primary,
            ButtonVariant::Secondary => KitVariant::Secondary,
            ButtonVariant::Outline => KitVariant::Default,
            ButtonVariant::Ghost => KitVariant::Ghost,
            ButtonVariant::Destructive => KitVariant::Danger,
            ButtonVariant::Link => KitVariant::Link,
        };
        let icon_only = matches!(self.icon, Icon::Alone(_));
        let tooltip = self
            .tooltip
            .or_else(|| (icon_only || self.shortcut.is_some()).then(|| self.label.clone()));
        let mut button = KitButton::new(self.id)
            .with_variant(variant)
            .with_size(size.content())
            .accessibility_label(self.name.clone().unwrap_or_else(|| self.label.clone()))
            .disabled(self.disabled)
            .loading(self.loading)
            .selected(self.selected)
            .tab_stop(self.tab_order == TabOrder::In);
        if let Some(focus) = &self.focus {
            button = button.track_focus(focus);
        }
        if let Some(expanded) = self.expanded {
            button = button.aria_expanded(expanded);
        }
        if self.variant == ButtonVariant::Outline {
            button = button.outline();
        }
        let label = |button: KitButton, label: SharedString| match self.label_fit.apply(label.clone()) {
            Some(fitted) => button.child(fitted),
            None => button.label(label),
        };
        match (self.icon, self.leading) {
            (Icon::Alone(icon), _) => button = button.icon(icon),
            // gpui-kit draws its label after its children: the label is a child too, after it.
            // A spinner takes its place while loading, as it takes an icon's.
            (_, Some(leading)) if !self.loading => {
                let label = match self.label_fit.apply(self.label.clone()) {
                    Some(fitted) => fitted.into_any_element(),
                    None => self.label.into_any_element(),
                };
                button = button.child(leading()).child(label);
            }
            (Icon::None, _) => button = label(button, self.label),
            (Icon::Leading(icon), _) => button = label(button.icon(icon), self.label),
        }
        match (tooltip, &self.shortcut) {
            (Some(tooltip), Some(Shortcut { action, context })) => {
                button = button.tooltip_with_action(tooltip, action.as_ref(), context.as_deref());
            }
            (Some(tooltip), None) => button = button.tooltip(tooltip),
            (None, _) => {}
        }
        if let Some(handler) = self.on_click {
            button = button.on_click(move |event, window, cx| handler(event, window, cx));
        }
        // The control grows with its size, its icon does not (gpui-kit grows both).
        button = if self.label_fit == LabelFit::Wrap {
            button.h_auto().min_h(size.height()).max_w_full().py(Space::Xxs)
        } else {
            button.h(size.height())
        };
        button = button.typography(size.typography());
        button = if icon_only {
            button.w(size.height()).px_0()
        } else {
            button.px(size.padding_x())
        };
        button.style().refine(&self.style);
        button
    }
}

impl Styled for Button {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.unwrap_or_else(|| cx.density().size());
        self.into_kit(size)
    }
}

impl std::fmt::Debug for Button {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Button")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("variant", &self.variant)
            .finish_non_exhaustive()
    }
}
