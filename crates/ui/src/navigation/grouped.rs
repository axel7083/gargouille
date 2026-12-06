use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, FocusHandle, SharedString, Window, div};

use crate::tokens::Space;
use crate::{Collapsible, ListBox};

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
type SelectHandler = Rc<dyn Fn(&(usize, usize), &mut Window, &mut App)>;

/// What a [`GroupedList`] needs to move a selection by the keyboard.
struct Keys {
    focus: FocusHandle,
    selected: Option<(usize, usize)>,
    on_select: SelectHandler,
}

/// A group of a [`GroupedList`]: a title that folds what is under it.
pub struct ListGroup {
    id: ElementId,
    title: SharedString,
    count: Option<usize>,
    open: bool,
    trailing: Option<AnyElement>,
    rows: Vec<AnyElement>,
    on_toggle: Option<ToggleHandler>,
}

impl ListGroup {
    /// A closed group titled `title`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            count: None,
            open: false,
            trailing: None,
            rows: Vec::new(),
            on_toggle: None,
        }
    }

    /// How many rows it holds, after its title (they may not all be drawn).
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    /// Whether it is open.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Something at the end of its title: "rules: 1".
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    /// Adds a row: an [`ItemRow`](crate::ItemRow), a [`SessionRow`](crate::SessionRow), a
    /// [`SidebarItem`](crate::SidebarItem); repeat for several.
    #[must_use]
    pub fn row(mut self, row: impl IntoElement) -> Self {
        self.rows.push(row.into_any_element());
        self
    }

    /// Adds rows.
    #[must_use]
    pub fn rows(mut self, rows: impl IntoIterator<Item = impl IntoElement>) -> Self {
        self.rows.extend(rows.into_iter().map(IntoElement::into_any_element));
        self
    }

    /// What opening or closing does, given the new state.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    fn into_collapsible(self) -> Collapsible {
        let mut part = Collapsible::new(self.id, self.title).open(self.open);
        if let Some(count) = self.count {
            part = part.count(count);
        }
        if let Some(trailing) = self.trailing {
            part = part.trailing(trailing);
        }
        if let Some(handler) = self.on_toggle {
            part = part.on_toggle(move |open, window, cx| handler(open, window, cx));
        }
        part.content(div().flex().flex_col().gap(Space::Xxs).children(self.rows))
    }
}

impl std::fmt::Debug for ListGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListGroup")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// A list in groups that fold: the agent's (Needs you, Handled by the agent, For your
/// information), a task's status, what a change waits on, views in Work and Personal. A
/// [`ListBox`] whose options are its rows: with [`GroupedList::keys`], the keyboard moves the
/// selection through the rows of the open groups.
#[derive(IntoElement)]
pub struct GroupedList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    groups: Vec<ListGroup>,
    keys: Option<Keys>,
}

impl GroupedList {
    /// An empty list; `label` names it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            groups: Vec::new(),
            keys: None,
        }
    }

    /// Adds a group; repeat for several.
    #[must_use]
    pub fn group(mut self, group: ListGroup) -> Self {
        self.groups.push(group);
        self
    }

    /// Makes the keyboard move the selection: `selected` is the row selected (its group's place,
    /// then its own), and `on_select` what selecting a row does (what a click on it does). The
    /// owner keeps `focus`, and highlights the selected row while [`ListBox::shows_focus`].
    #[must_use]
    pub fn keys(
        mut self,
        focus: &FocusHandle,
        selected: Option<(usize, usize)>,
        on_select: impl Fn(&(usize, usize), &mut Window, &mut App) + 'static,
    ) -> Self {
        self.keys = Some(Keys {
            focus: focus.clone(),
            selected,
            on_select: Rc::new(on_select),
        });
        self
    }
}

/// The rows the keyboard goes through, in order: those of the open groups.
fn places(groups: &[ListGroup]) -> Vec<(usize, usize)> {
    groups
        .iter()
        .enumerate()
        .filter(|(_, group)| group.open)
        .flat_map(|(at, group)| (0..group.rows.len()).map(move |row| (at, row)))
        .collect()
}

impl RenderOnce for GroupedList {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        // A group its owner does not open or close keeps its state here, not in its header: the
        // keys then go through what is open on screen.
        let opened: Entity<Vec<Option<bool>>> =
            window.use_keyed_state((self.id.clone(), "opened"), cx, |_, _| Vec::new());
        for (at, group) in self.groups.iter_mut().enumerate() {
            if group.on_toggle.is_some() {
                continue;
            }
            group.open = opened.read(cx).get(at).copied().flatten().unwrap_or(group.open);
            let opened = opened.clone();
            group.on_toggle = Some(Rc::new(move |open, _, cx| {
                opened.update(cx, |opened, cx| {
                    if opened.len() <= at {
                        opened.resize(at + 1, None);
                    }
                    opened[at] = Some(*open);
                    cx.notify();
                });
            }));
        }
        let places = places(&self.groups);
        let groups = self.groups.into_iter().map(ListGroup::into_collapsible);
        let mut list = ListBox::new(self.id, self.label)
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .px(Space::Xs)
            .children(groups);
        if let Some(keys) = self.keys {
            let on_select = keys.on_select;
            list = list
                .focus(&keys.focus)
                .count(places.len())
                .selected(
                    keys.selected
                        .and_then(|selected| places.iter().position(|&at| at == selected)),
                )
                .on_select(move |at, window, cx| {
                    if let Some(place) = places.get(*at) {
                        on_select(place, window, cx);
                    }
                });
        }
        list.style().refine(&style);
        list
    }
}

impl Styled for GroupedList {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for GroupedList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GroupedList")
            .field("id", &self.id)
            .field("groups", &self.groups.len())
            .finish_non_exhaustive()
    }
}
