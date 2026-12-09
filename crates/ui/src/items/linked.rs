use gargouille_model::{ItemState, ItemType};
use gpui_kit::StyleRefinement;
use gpui_kit::component::Icon;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, FontWeight, SharedString, Window, div};

use gargouille_model::SourceIdentity;

use super::ItemIcon;
use crate::assets::source_mark;
use crate::theme::ActiveSurfaces as _;
use crate::theme::source_color;
use crate::tokens::ControlSize;
use crate::tokens::{Radius, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, Item, ItemSize, Label, Menu};
use gpui_kit::assets::IconName;

/// What an item is and where it comes from at once: its icon, with its source's mark at the
/// corner. On tabs, linked items, chips.
#[derive(Debug, Clone, IntoElement)]
pub struct ItemMark {
    item_type: ItemType,
    state: ItemState,
    source: SourceIdentity,
}

impl ItemMark {
    /// The mark of an item of `item_type` in `state`, from `source`.
    #[must_use]
    pub fn new(item_type: ItemType, state: ItemState, source: SourceIdentity) -> Self {
        Self {
            item_type,
            state,
            source,
        }
    }
}

impl RenderOnce for ItemMark {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let surfaces = cx.surfaces();
        let color = source_color(&self.source, cx);
        div()
            .relative()
            .flex_shrink_0()
            .size(Space::Lg)
            // Room for the mark, which sits over the corner.
            .mr(Space::Xxs)
            .flex()
            .items_center()
            .justify_center()
            .child(ItemIcon::new(self.item_type, self.state))
            // The mark sits on a disc of the island's colour, so it stays readable over the icon.
            .child(
                div()
                    .absolute()
                    .bottom(Space::Xs.negative())
                    .right(Space::Xs.negative())
                    .size(Space::Md)
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(Radius::Full.get(cx))
                    .bg(surfaces.island)
                    .child(
                        Icon::new(super::source::Mark(source_mark(&self.source)))
                            .size(Space::Sm)
                            .text_color(color),
                    ),
            )
    }
}

/// An item linked to the one on screen: a fix, a backport, the ticket it closes. On one line:
/// its mark, its reference, how it relates, its title; at its end, what to know about it now
/// (its checks, the agent's state). An [`Item`] of size [`ItemSize::Xs`], a link: in an
/// [`ItemGroup`](crate::ItemGroup), linked items are one tab stop, the arrows moving among them.
#[derive(IntoElement)]
pub struct LinkedItem {
    style: StyleRefinement,
    id: ElementId,
    mark: ItemMark,
    reference: SharedString,
    title: SharedString,
    relation: Option<SharedString>,
    actions: Vec<AnyElement>,
    selected: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
}

type ClickHandler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

impl LinkedItem {
    /// The item `reference` ("acme/widget#42"), titled `title`.
    pub fn new(
        id: impl Into<ElementId>,
        mark: ItemMark,
        reference: impl Into<SharedString>,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            mark,
            reference: reference.into(),
            title: title.into(),
            relation: None,
            actions: Vec::new(),
            selected: false,
            on_click: None,
            menu: None,
        }
    }

    /// What clicking it does: open the item, show it in the panel.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }

    /// How it relates ("fixes", "backport of"), translated.
    #[must_use]
    pub fn relation(mut self, relation: impl Into<SharedString>) -> Self {
        self.relation = Some(relation.into());
        self
    }

    /// Something at its end: its checks' state, the agent's; repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Whether it is the one shown beside or under the list.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Makes it a suggestion: an item found (by the agent, in a session) and not linked yet, with
    /// a button that links it and one that dismisses it at its end. `link` and `dismiss` name
    /// them ("Link acme/widget#42"); they are icons, the names their tooltips. Its buttons take
    /// Enter and Space as theirs: the row does not open.
    #[must_use]
    pub fn suggestion(
        self,
        link: impl Into<SharedString>,
        on_link: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
        dismiss: impl Into<SharedString>,
        on_dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        let id = self.id.clone();
        self.action(
            Button::icon((id.clone(), "link"), IconName::Link, link)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(on_link),
        )
        .action(
            Button::icon((id, "dismiss"), IconName::Close, dismiss)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(on_dismiss),
        )
    }

    /// The menu of a right click: the item's, the same everywhere.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(std::rc::Rc::new(menu));
        self
    }
}

impl From<LinkedItem> for Item {
    fn from(mut linked: LinkedItem) -> Self {
        let style = std::mem::take(&mut linked.style);
        let id = linked.id.clone();
        let name: SharedString = match &linked.relation {
            Some(relation) => format!("{}, {relation}, {}", linked.reference, linked.title).into(),
            None => format!("{}, {}", linked.reference, linked.title).into(),
        };
        let title = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(
                Label::new(linked.reference)
                    .id((id.clone(), "reference"))
                    .flex_shrink_0()
                    .typography(Typography::Sm)
                    .font_weight(FontWeight::MEDIUM),
            )
            .children(
                linked
                    .relation
                    .map(|relation| Label::secondary(relation).id((id.clone(), "relation")).flex_shrink_0()),
            )
            .child(
                Label::secondary(linked.title)
                    .id((id.clone(), "title"))
                    .flex_1()
                    .truncate(),
            );
        let mut item = Item::new(id)
            .size(ItemSize::Xs)
            .label(name)
            .media(linked.mark)
            .title_element(title)
            .selected(linked.selected)
            .link(true);
        for action in linked.actions {
            item = item.action(action);
        }
        if let Some(handler) = linked.on_click {
            item = item.on_click(move |event, window, cx| handler(event, window, cx));
        }
        if let Some(menu) = linked.menu {
            item = item.context_menu(move |window, cx| menu(window, cx));
        }
        *item.style() = style;
        item
    }
}

impl RenderOnce for LinkedItem {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        Item::from(self)
    }
}

impl Styled for LinkedItem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for LinkedItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkedItem")
            .field("id", &self.id)
            .field("reference", &self.reference)
            .finish_non_exhaustive()
    }
}
