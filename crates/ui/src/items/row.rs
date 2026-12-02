use std::rc::Rc;

use gargouille_model::{ItemState, ItemType};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use super::{ItemIcon, Source, SourceMark};
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ActiveDensity as _, Radius, Row, Space, Typography, TypographyExt as _};
use crate::{ContextMenu, Label, Menu};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One item in a list: what it is, its title, where it is from and why it is there; when it
/// changed and its labels at the end. Always the density's [`Row::TwoLines`] height, so virtual
/// lists can draw only what is visible.
///
/// Follows [shadcn-svelte's item](https://www.shadcn-svelte.com/docs/components/item).
#[derive(IntoElement)]
pub struct ItemRow {
    id: ElementId,
    item_type: ItemType,
    state: ItemState,
    title: SharedString,
    state_label: Option<SharedString>,
    source: Option<Source>,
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

    /// Where it comes from: its source's mark leads the second line.
    #[must_use]
    pub fn source(mut self, source: Source) -> Self {
        self.source = Some(source);
        self
    }

    /// What the agent made of it, in a line: replaces the reason on the second line, after a
    /// sparkle.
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

    /// Changed since the user last looked: a dot before it, its title in medium weight.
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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let height = cx.density().row_height(Row::TwoLines);
        let theme = cx.theme();
        let (fg, muted, accent, active, hover) = (
            theme.foreground,
            theme.muted_foreground,
            theme.blue,
            theme.list_active,
            theme.list_hover,
        );
        let agent = cx.surfaces().agent_border;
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
            // The unread dot keeps its place when read, so the icons stay aligned.
            .child(
                div()
                    .size(Space::Sm)
                    .flex_shrink_0()
                    .rounded_full()
                    .when(self.unread, |dot| dot.bg(accent)),
            )
            .child(ItemIcon::new(self.item_type, self.state))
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
                                    .when(self.unread, |title| title.font_weight(FontWeight::MEDIUM)),
                            )
                            .children(self.time),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .children(
                                self.source
                                    .map(|source| SourceMark::new((id.clone(), "source"), source)),
                            )
                            .child(
                                Label::new(second)
                                    .id((id.clone(), "meta"))
                                    .flex_shrink_0()
                                    .typography(Typography::Sm)
                                    .muted(true),
                            )
                            .children(self.brief.map(|brief| brief_line((id.clone(), "brief"), brief, agent)))
                            // The brief takes what is left; without one, a spacer pushes the trailing ones.
                            .when(!has_brief, |line| line.child(div().flex_1()))
                            .children(self.trailing),
                    ),
            );
        match self.menu {
            Some(menu) => {
                ContextMenu::new((id, "menu"), name, row, move |window, cx| menu(window, cx)).into_any_element()
            }
            None => row.into_any_element(),
        }
    }
}

/// The agent's headline on a row: a sparkle, then the line.
fn brief_line(id: impl Into<ElementId>, brief: SharedString, agent: gpui_kit::Hsla) -> gpui_kit::Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .child(Icon::new(IconName::Sparkles).text_color(agent))
        .child(Label::new(brief).id(id).flex_1().truncate().typography(Typography::Sm))
}

impl std::fmt::Debug for ItemRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemRow")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
