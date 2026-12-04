use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::Collapsible;
use crate::tokens::Space;

type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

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
/// information), a task's status, what a change waits on, views in Work and Personal.
#[derive(IntoElement)]
pub struct GroupedList {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    groups: Vec<ListGroup>,
}

impl GroupedList {
    /// An empty list; `label` names it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            groups: Vec::new(),
        }
    }

    /// Adds a group; repeat for several.
    #[must_use]
    pub fn group(mut self, group: ListGroup) -> Self {
        self.groups.push(group);
        self
    }
}

impl RenderOnce for GroupedList {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        (div()
            .id(self.id)
            .test_support()
            .role(Role::ListBox)
            .aria_label(self.label)
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .px(Space::Xs)
            .children(self.groups.into_iter().map(ListGroup::into_collapsible)))
        .refine_style(&style)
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
