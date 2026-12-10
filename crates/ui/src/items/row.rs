use std::rc::Rc;

use gargouille_model::{ItemState, ItemType};
use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, FontWeight, SharedString, Window, div};

use gargouille_model::SourceIdentity;

use super::{ItemIcon, ItemMark};
use crate::tokens::{ActiveDensity as _, Row, Space, Typography, TypographyExt as _};
use crate::{Item, ItemSize, Label, ListOption, Menu};

/// Whether a row is selected, and the keys of its list on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Selection {
    None,
    Selected,
    Highlighted,
}

impl Selection {
    /// Selected or not; a highlighted row stays highlighted while selected.
    pub(super) fn selected(self, selected: bool) -> Self {
        match (selected, self) {
            (false, _) => Self::None,
            (true, Self::None) => Self::Selected,
            (true, selection) => selection,
        }
    }

    /// Highlighted or not: the keys are on the selected row, so highlighted it is selected.
    pub(super) fn highlighted(self, highlighted: bool) -> Self {
        match (highlighted, self) {
            (true, _) => Self::Highlighted,
            (false, Self::Highlighted) => Self::Selected,
            (false, selection) => selection,
        }
    }
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// One item in a list: what it is, its title, where it is from and why it is there; when it
/// changed and its labels at the end. Always the density's [`Row::TwoLines`] height, so virtual
/// lists can draw only what is visible.
///
/// An [`Item`] of size `Xs`, an [`option`](Item::option) of its list: follows
/// [shadcn-svelte's item](https://www.shadcn-svelte.com/docs/components/item).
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
    selection: Selection,
    muted: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
    position: Option<(usize, usize)>,
    pending: Option<SharedString>,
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
            selection: Selection::None,
            muted: false,
            on_click: None,
            menu: None,
            position: None,
            pending: None,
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

    /// A quiet marker at the end of its second line that work on it is running (a brief being
    /// written): a small spinner, still with reduced motion. `label` names it ("Writing the
    /// brief") and joins the row's accessible name.
    #[must_use]
    pub fn pending(mut self, label: impl Into<SharedString>) -> Self {
        self.pending = Some(label.into());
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
        self.selection = self.selection.selected(selected);
        self
    }

    /// Already handled (done): its title dimmed.
    #[must_use]
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// Whether the keys of its list are on it while the list has the keyboard's focus: the focus
    /// ring (see [`ListBox::shows_focus`](crate::ListBox::shows_focus)). The keys are on the
    /// selected row: this selects it.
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

impl RenderOnce for ItemRow {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pending = self.pending.take();
        let style = std::mem::take(&mut self.style);

        let height = cx.density().row_height(Row::TwoLines);
        let theme = cx.theme();
        let (fg, muted) = (theme.foreground, theme.muted_foreground);
        let id = self.id.clone();
        // Its title, then its state and the work running on it in words: what the list says.
        let name = [Some(&self.title), self.state_label.as_ref(), pending.as_ref()]
            .into_iter()
            .flatten()
            .map(SharedString::as_ref)
            .collect::<Vec<&str>>()
            .join(", ");
        let name = SharedString::from(name);
        let pending = pending
            .map(|label| crate::Spinner::new((self.id.clone(), "pending"), label).size(crate::tokens::ControlSize::Sm));
        let reason = if self.brief.is_some() { None } else { self.meta };
        let second = [self.reference, reason]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let has_brief = self.brief.is_some();
        // What it is and where it comes from in one mark, as on its tab: the second line is left
        // to what it says.
        let mark = match self.source {
            Some(source) => ItemMark::new(self.item_type, self.state, source)
                .when(self.selection != Selection::None, |mark| {
                    mark.on(cx.theme().list_active)
                })
                .into_any_element(),
            None => ItemIcon::new(self.item_type, self.state).into_any_element(),
        };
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
            .children(self.time);
        let line = div()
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
            .children(self.trailing)
            .children(pending);
        // An `Item` of a list (an Islands list: no lines between rows, the chosen one a rounded
        // pill, inset), always the same height so virtual lists draw only what shows.
        let mut row = Item::new(id)
            .size(ItemSize::Xs)
            .option()
            .label(name)
            .selected(self.selection != Selection::None)
            .highlighted(self.selection == Selection::Highlighted)
            .media(mark)
            .title_element(title)
            .description_element(line)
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

impl ListOption for ItemRow {
    fn position(mut self, position: usize, count: usize) -> Self {
        self.position = Some((position, count));
        self
    }
}
