use gargouille_model::{ItemState, ItemType};
use gpui_kit::StyleRefinement;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use gargouille_model::SourceIdentity;

use super::ItemIcon;
use crate::Label;
use crate::assets::source_mark;
use crate::theme::ActiveSurfaces as _;
use crate::theme::source_color;
use crate::tokens::{ActiveDensity as _, Radius, Row, Space, Typography, TypographyExt as _};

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
/// its mark, its reference, how it relates, its title.
#[derive(IntoElement)]
pub struct LinkedItem {
    style: StyleRefinement,
    id: ElementId,
    mark: ItemMark,
    reference: SharedString,
    title: SharedString,
    relation: Option<SharedString>,
    on_click: Option<ClickHandler>,
}

type ClickHandler = std::rc::Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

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
            on_click: None,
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
}

impl RenderOnce for LinkedItem {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let height = cx.density().row_height(Row::OneLine);
        let hover = cx.theme().list_hover;
        let radius = Radius::Md.get(cx);
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Link)
            .aria_label(self.reference.clone())
            .h(height)
            .flex()
            .items_center()
            .gap(Space::Sm)
            .px(Space::Xs)
            .rounded(radius)
            .when_some(self.on_click, |row, handler| {
                row.cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .on_click(move |event, window, cx| handler(event, window, cx))
            })
            .child(self.mark)
            .child(
                Label::new(self.reference)
                    .id((self.id.clone(), "reference"))
                    .flex_shrink_0()
                    .typography(Typography::Sm),
            )
            .children(self.relation.map(|relation| {
                Label::secondary(relation)
                    .id((self.id.clone(), "relation"))
                    .flex_shrink_0()
            }))
            .child(Label::secondary(self.title).id((self.id, "title")).flex_1().truncate()))
        .refine_style(&style)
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
