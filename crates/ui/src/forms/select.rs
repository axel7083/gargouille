use gpui_kit::StyleRefinement;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::combobox::{Combobox as KitCombobox, ComboboxState};
use gpui_kit::component::searchable_list::{SearchableListDelegate, SearchableListItem};
use gpui_kit::component::select::{Select as KitSelect, SelectState};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, Role, SharedString, TestSupportExt as _, Window, div};

use super::lazy_select::{LazyOptions, LazySelectState, Waiting, empty_list, no_options};
use crate::tokens::{ActiveDensity as _, ControlSize, TypographyExt as _, Width};

/// One choice among many, in a menu: a connection kind, a repository.
///
/// Follows [shadcn-svelte's select](https://www.shadcn-svelte.com/docs/components/select). Its
/// items and choice live in a [`SelectState`]; every choice in a menu of the app is this one, so
/// they all look and behave the same.
///
/// Grouped, its items are a [`SearchableVec`](crate::SearchableVec) of
/// [`SelectGroup`](crate::SelectGroup)s: each group's title heads its items and is never chosen,
/// the keyboard steps over it, and a search hides the items, and the groups, with no matching
/// item (a group's title alone doesn't match yet,
/// [#508](https://github.com/gargouille-dev/gargouille/issues/508)). Values must be unique across
/// groups (a provider and a model, not the model alone), and the closed select shows only the
/// item's title: put the group in it if it matters.
///
/// ```ignore
/// SelectState::new(
///     SearchableVec::new(vec![
///         SelectGroup::new("Acme LiteLLM").items(["claude-haiku-5-5", "gpt-5.4-mini"]),
///         SelectGroup::new("Ollama").items(["qwen3"]),
///     ]),
///     None,
///     window,
///     cx,
/// )
/// .searchable(true)
/// ```
///
/// Options that take a while to find come once it opens: see [`LazySelectState`] and
/// [`Select::lazy`].
#[derive(IntoElement)]
pub struct Select<D: SearchableListDelegate + 'static> {
    style: StyleRefinement,
    state: Entity<SelectState<D>>,
    id: ElementId,
    label: SharedString,
    placeholder: Option<SharedString>,
    disabled: bool,
    size: Option<ControlSize>,
    /// A lazy select's: whether its options are coming, for its list with none.
    waiting: Option<Waiting>,
    /// Its popup's width, when not its trigger's.
    popup_width: Option<Width>,
}

impl<D: SearchableListDelegate + 'static> Select<D> {
    /// A select showing `state`; `label` is its accessible name.
    pub fn new(id: impl Into<ElementId>, state: &Entity<SelectState<D>>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            state: state.clone(),
            id: id.into(),
            label: label.into(),
            placeholder: None,
            disabled: false,
            size: None,
            waiting: None,
            popup_width: None,
        }
    }

    /// What it shows with nothing chosen.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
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

    /// Its popup `width` wide rather than its trigger's: for a small trigger whose options (and
    /// a lazy select's loading row) need more room. Still anchored at the trigger, placed by
    /// gpui-kit's dropdown placement (flipped and shifted into the window, never narrowed).
    #[must_use]
    pub fn popup_width(mut self, width: Width) -> Self {
        self.popup_width = Some(width);
        self
    }
}

impl<D> Select<LazyOptions<D>>
where
    D: SearchableListDelegate + 'static,
    <D::Item as SearchableListItem>::Value: PartialEq + Clone,
{
    /// A select showing `state`, whose options come once it opens; `label` is its accessible
    /// name. While they come, its list shows a loading row, alone if it has no option yet.
    pub fn lazy(id: impl Into<ElementId>, state: &LazySelectState<D>, label: impl Into<SharedString>) -> Self {
        let mut select = Self::new(id, state.select(), label);
        select.waiting = Some(state.waiting().clone());
        select
    }
}

impl<D: SearchableListDelegate + 'static> RenderOnce for Select<D> {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.unwrap_or_else(|| cx.density().size());
        let style = self.style;
        let mut select = KitSelect::new(&self.state)
            .id(self.id)
            .accessibility_label(self.label)
            .disabled(self.disabled)
            .with_size(size.content())
            .h(size.height())
            .typography(size.typography());
        if let Some(placeholder) = self.placeholder {
            select = select.placeholder(placeholder);
        }
        if let Some(width) = self.popup_width {
            select = select.menu_width(width);
        }
        // One "nothing" for every select; a lazy one's says when its options are coming.
        select = match self.waiting {
            Some(waiting) => select.empty(move |_, cx| empty_list(&waiting, cx)),
            None => select.empty(|_, cx| no_options(cx)),
        };
        select.refine_style(&style)
    }
}

/// One or several choices among many, found by typing: labels, reviewers.
///
/// Follows [shadcn-svelte's combobox](https://www.shadcn-svelte.com/docs/components/combobox).
/// Its items and choices live in a [`ComboboxState`].
#[derive(IntoElement)]
pub struct Combobox<D: SearchableListDelegate + 'static> {
    style: StyleRefinement,
    state: Entity<ComboboxState<D>>,
    id: ElementId,
    label: SharedString,
    placeholder: Option<SharedString>,
    disabled: bool,
    size: Option<ControlSize>,
}

impl<D: SearchableListDelegate + 'static> Combobox<D> {
    /// A combobox showing `state`; `label` is its accessible name.
    pub fn new(id: impl Into<ElementId>, state: &Entity<ComboboxState<D>>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            state: state.clone(),
            id: id.into(),
            label: label.into(),
            placeholder: None,
            disabled: false,
            size: None,
        }
    }

    /// What it shows with nothing chosen.
    #[must_use]
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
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
}

impl<D: SearchableListDelegate + 'static> RenderOnce for Combobox<D> {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let size = self.size.unwrap_or_else(|| cx.density().size());
        let style = self.style;
        let mut combobox = KitCombobox::new(&self.state)
            .disabled(self.disabled)
            .with_size(size.content())
            .min_h(size.height())
            .typography(size.typography());
        if let Some(placeholder) = self.placeholder {
            combobox = combobox.placeholder(placeholder);
        }
        // gpui-kit's combobox takes neither an id nor a name.
        div()
            .id(self.id)
            .test_support()
            .role(Role::ComboBox)
            .aria_label(self.label)
            .w_full()
            .child(combobox)
            .refine_style(&style)
    }
}

impl<D: SearchableListDelegate + 'static> std::fmt::Debug for Select<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Select")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl<D: SearchableListDelegate + 'static> std::fmt::Debug for Combobox<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Combobox")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl<D: SearchableListDelegate + 'static> Styled for Select<D> {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl<D: SearchableListDelegate + 'static> Styled for Combobox<D> {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}
