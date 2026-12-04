use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use super::{AgentState, AgentStatus};
use crate::tokens::{ActiveDensity as _, Radius, Row, Space};
use crate::{ContextMenu, Label, Menu};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One session with an agent in a list: what it is about, its name, what the agent is doing, and
/// what it said last.
#[derive(IntoElement)]
pub struct SessionRow {
    style: StyleRefinement,
    id: ElementId,
    about: Option<AnyElement>,
    title: SharedString,
    state: AgentState,
    state_label: SharedString,
    last: Option<SharedString>,
    selected: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
}

impl SessionRow {
    /// The session `title`, its agent in `state` (`state_label`, translated).
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        state: AgentState,
        state_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            about: None,
            title: title.into(),
            state,
            state_label: state_label.into(),
            last: None,
            selected: false,
            on_click: None,
            menu: None,
        }
    }

    /// What it is about, before its name: the item's [`ItemMark`](crate::ItemMark), or a bot for a
    /// session of the user's own.
    #[must_use]
    pub fn about(mut self, mark: impl IntoElement) -> Self {
        self.about = Some(mark.into_any_element());
        self
    }

    /// What the agent said or did last, under the name.
    #[must_use]
    pub fn last(mut self, last: impl Into<SharedString>) -> Self {
        self.last = Some(last.into());
        self
    }

    /// Whether it is the selected row.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// What a click does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// The menu of a right click.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(menu));
        self
    }
}

impl RenderOnce for SessionRow {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let height = cx.density().row_height(Row::TwoLines);
        let theme = cx.theme();
        let (active, hover) = (theme.list_active, theme.list_hover);
        let id = self.id.clone();
        let name: SharedString = format!("{}, {}", self.title, self.state_label).into();
        let on_click = self.on_click;
        let row = div()
            .id(id.clone())
            .test_support()
            .role(Role::ListItem)
            .aria_label(name.clone())
            .aria_selected(self.selected)
            .h(height)
            .w_full()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .pl(Space::Xs)
            .pr(Space::Sm)
            .rounded(Radius::Md.get(cx))
            .when(self.selected, |row| row.bg(active))
            .when(!self.selected, |row| row.hover(move |row| row.bg(hover)))
            .when_some(on_click, |row, handler| {
                row.on_click(move |event, window, cx| handler(event, window, cx))
            })
            // One slot for what it is about, whatever its mark, so names line up.
            .child(
                div()
                    .w(Space::Lg)
                    .mr(Space::Xxs)
                    .flex_shrink_0()
                    .flex()
                    .justify_center()
                    .children(self.about),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Sm)
                            .child(Label::new(self.title).id((id.clone(), "title")).flex_1().truncate())
                            .child(AgentStatus::new((id.clone(), "state"), self.state, self.state_label)),
                    )
                    .children(
                        self.last
                            .map(|last| Label::secondary(last).id((id.clone(), "last")).truncate()),
                    ),
            );
        let row = row.refine_style(&style);
        match self.menu {
            Some(menu) => {
                ContextMenu::new((id, "menu"), name, row, move |window, cx| menu(window, cx)).into_any_element()
            }
            None => row.into_any_element(),
        }
    }
}

impl Styled for SessionRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for SessionRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionRow")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
