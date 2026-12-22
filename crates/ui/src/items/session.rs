use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, FontWeight, SharedString, Window, div};

use super::row::Selection;
use super::{AgentState, AgentStatus};
use crate::overlays::MenuBuilder;
use crate::tokens::{ActiveDensity as _, Row, Space};
use crate::{Icon, IconName, Item, ItemSize, Label, ListOption, Menu};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One session with an agent in a list: what it is about, its name, what the agent is doing, and
/// what it said last. An [`Item`] of size `Xs`, an [`option`](Item::option) of its list.
#[derive(IntoElement)]
pub struct SessionRow {
    style: StyleRefinement,
    id: ElementId,
    about: Option<AnyElement>,
    title: SharedString,
    state: AgentState,
    state_label: SharedString,
    last: Option<SharedString>,
    selection: Selection,
    unread: bool,
    muted: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
    position: Option<(usize, usize)>,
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
            selection: Selection::None,
            unread: false,
            muted: false,
            on_click: None,
            menu: None,
            position: None,
        }
    }

    /// What it is about, before its name: the item's [`ItemMark`](crate::ItemMark). Without one, a
    /// session of the user's own, it shows a bot.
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

    /// Something new in it since the user last looked: its name in bold. Nothing else marks it.
    #[must_use]
    pub fn unread(mut self, unread: bool) -> Self {
        self.unread = unread;
        self
    }

    /// Nothing more to come from it (ended, closed): its name dimmed.
    #[must_use]
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// Whether it is the selected row.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selection = self.selection.selected(selected);
        self
    }

    /// Whether the keys of its list are on it while the list has the keyboard's focus: the focus
    /// ring (see [`ListBox::shows_focus`](crate::ListBox::shows_focus)).
    /// The keys are on the selected row: this selects it.
    #[must_use]
    pub fn highlighted(mut self, highlighted: bool) -> Self {
        self.selection = self.selection.highlighted(highlighted);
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
        let (fg, muted) = (theme.foreground, theme.muted_foreground);
        let id = self.id.clone();
        let name: SharedString = format!("{}, {}", self.title, self.state_label).into();
        // One slot for what it is about, whatever its mark, so names line up.
        let mark = self
            .about
            .unwrap_or_else(|| Icon::new(IconName::Bot).into_any_element());
        let about = div().w(Space::Lg).mr(Space::Xxs).flex().justify_center().child(mark);
        let title = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(
                Label::new(self.title)
                    .id((id.clone(), "title"))
                    .flex_1()
                    .truncate()
                    .text_color(if self.muted { muted } else { fg })
                    // Unread is bold; nothing else marks it.
                    .when(self.unread, |title| title.font_weight(FontWeight::SEMIBOLD)),
            )
            .child(AgentStatus::new((id.clone(), "state"), self.state, self.state_label));
        // An `Item` of a list, always the same height so virtual lists draw only what shows.
        let mut row = Item::new(id.clone())
            .size(ItemSize::Xs)
            .option()
            .label(name)
            .selected(self.selection.is_selected())
            .highlighted(self.selection.is_highlighted())
            .media(about)
            .title_element(title)
            .when_some(self.last, |row, last| {
                row.description_element(Label::secondary(last).id((id, "last")).truncate())
            })
            .when_some(self.on_click, |row, handler| {
                row.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .when_some(self.menu, |row, menu| {
                row.context_menu(move |window, cx| menu(window, cx))
            })
            .when_some(self.position, |row, (position, count)| {
                ListOption::position(row, position, count)
            })
            .h(height)
            .w_full();
        row.style().refine(&style);
        row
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

impl ListOption for SessionRow {
    fn position(mut self, position: usize, count: usize) -> Self {
        self.position = Some((position, count));
        self
    }
}
