use std::rc::Rc;

use gargouille_model::{ItemState, ItemType};
use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use gargouille_model::SourceIdentity;

use super::{ItemIcon, ItemMark};
use crate::tokens::{ActiveDensity as _, Radius, Row, Space, Typography, TypographyExt as _};
use crate::{ContextMenu, Label, Menu};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One item in a list: what it is, its title, where it is from and why it is there; when it
/// changed and its labels at the end. Always the density's [`Row::TwoLines`] height, so virtual
/// lists can draw only what is visible.
///
/// Follows [shadcn-svelte's item](https://www.shadcn-svelte.com/docs/components/item).
#[derive(IntoElement)]
pub struct ItemRow {
    style: StyleRefinement,
    id: ElementId,
    item_type: ItemType,
    state: ItemState,
    title: SharedString,
    state_label: Option<SharedString>,
    source: Option<SourceIdentity>,
    reference: Option<SharedString>,
    meta: Option<SharedString>,
    brief: Option<SharedString>,
    time: Option<AnyElement>,
    trailing: Vec<AnyElement>,
    unread: bool,
    selected: bool,
    muted: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
}

impl ItemRow {
    /// The row of an item of `item_type` in `state`, titled `title`.
    pub fn new(
        id: impl Into<ElementId>,
        item_type: ItemType,
        state: ItemState,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            item_type,
            state,
            title: title.into(),
            state_label: None,
            source: None,
            reference: None,
            meta: None,
            brief: None,
            time: None,
            trailing: Vec::new(),
            unread: false,
            selected: false,
            muted: false,
            on_click: None,
            menu: None,
        }
    }

    /// Its kind and state in words ("Open pull request"), added to its accessible name.
    #[must_use]
    pub fn state_label(mut self, label: impl Into<SharedString>) -> Self {
        self.state_label = Some(label.into());
        self
    }

    /// Where it comes from: its source's mark sits at its icon's corner.
    #[must_use]
    pub fn source(mut self, source: SourceIdentity) -> Self {
        self.source = Some(source);
        self
    }

    /// What the agent made of it, in a line: replaces the reason on the second line.
    #[must_use]
    pub fn brief(mut self, headline: impl Into<SharedString>) -> Self {
        self.brief = Some(headline.into());
        self
    }

    /// Where it is: `acme/widget#42`, `KEY-7`.
    #[must_use]
    pub fn reference(mut self, reference: impl Into<SharedString>) -> Self {
        self.reference = Some(reference.into());
        self
    }

    /// Why it is there, after the reference: "review requested".
    #[must_use]
    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = Some(meta.into());
        self
    }

    /// When it changed, at the end of the first line: a [`RelativeTime`](crate::RelativeTime).
    #[must_use]
    pub fn time(mut self, time: impl IntoElement) -> Self {
        self.time = Some(time.into_any_element());
        self
    }

    /// Something at the end of the second line: labels, checks; repeat for several.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    /// Changed since the user last looked: its title in bold.
    #[must_use]
    pub fn unread(mut self, unread: bool) -> Self {
        self.unread = unread;
        self
    }

    /// Whether it is the selected row.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Already handled (done): its title dimmed.
    #[must_use]
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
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

impl RenderOnce for ItemRow {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let height = cx.density().row_height(Row::TwoLines);
        let theme = cx.theme();
        let (fg, muted, active, hover) = (
            theme.foreground,
            theme.muted_foreground,
            theme.list_active,
            theme.list_hover,
        );
        let radius = Radius::Md.get(cx);
        let id = self.id.clone();
        let name = self.title.clone();
        let reason = if self.brief.is_some() { None } else { self.meta };
        let second = [self.reference, reason]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let has_brief = self.brief.is_some();
        let on_click = self.on_click;
        let row = div()
            .id(id.clone())
            .test_support()
            .role(Role::ListItem)
            .aria_label(match &self.state_label {
                Some(state) => SharedString::from(format!("{}, {state}", self.title)),
                None => self.title.clone(),
            })
            .aria_selected(self.selected)
            .h(height)
            .w_full()
            .flex()
            .items_center()
            .gap(Space::Sm)
            // An Islands list: no lines between rows; the chosen one is a rounded pill, inset.
            .pl(Space::Xs)
            .pr(Space::Sm)
            .rounded(radius)
            .when(self.selected, |row| row.bg(active))
            .when(!self.selected, |row| row.hover(move |row| row.bg(hover)))
            .when_some(on_click, |row, handler| {
                row.on_click(move |event, window, cx| handler(event, window, cx))
            })
            // What it is and where it comes from in one mark, as on its tab: the second line is
            // left to what it says.
            .child(match self.source {
                Some(source) => ItemMark::new(self.item_type, self.state, source).into_any_element(),
                None => ItemIcon::new(self.item_type, self.state).into_any_element(),
            })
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
                            .child(
                                Label::new(self.title)
                                    .id((id.clone(), "title"))
                                    .flex_1()
                                    .truncate()
                                    .text_color(if self.muted { muted } else { fg })
                                    // Unread is bold; nothing else marks it.
                                    .when(self.unread, |title| title.font_weight(FontWeight::SEMIBOLD)),
                            )
                            .children(self.time),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .when(!second.is_empty(), |line| {
                                line.child(
                                    Label::new(second.clone())
                                        .id((id.clone(), "meta"))
                                        .flex_shrink_0()
                                        .typography(Typography::Sm)
                                        .muted(true),
                                )
                            })
                            .children(
                                self.brief
                                    .map(|brief| brief_line((id.clone(), "brief"), &brief, !second.is_empty())),
                            )
                            // The brief takes what is left; without one, a spacer pushes the trailing ones.
                            .when(!has_brief, |line| line.child(div().flex_1()))
                            .children(self.trailing),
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

impl Styled for ItemRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The agent's headline on a row, after the reference when there is one.
fn brief_line(id: impl Into<ElementId>, brief: &str, after: bool) -> gpui_kit::Div {
    let text = if after { format!("· {brief}") } else { brief.to_owned() };
    div().flex_1().min_w_0().child(
        Label::new(SharedString::from(text))
            .id(id)
            .truncate()
            .typography(Typography::Sm),
    )
}

impl std::fmt::Debug for ItemRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemRow")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
