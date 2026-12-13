use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, ElementId, EmptyView, Global, Pixels, Rems, Role, SharedString, TestSupportExt as _, Window,
    div,
};

use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Space, Width};
use crate::{Island, Label, PanelHeader, Separator, StatusBar, TabBar, TitleBar};

/// The width of the side panel, one for the whole app, so switching places moves nothing:
/// dragging its edge resizes it. Save it with the app's settings and set it back at start.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SidePanelWidth(pub Rems);

impl Global for SidePanelWidth {}

impl Default for SidePanelWidth {
    fn default() -> Self {
        Self(Width::Side.rems())
    }
}

impl SidePanelWidth {
    /// The width in use: the default until the user resizes a panel.
    #[must_use]
    pub fn get(cx: &App) -> Rems {
        cx.try_global::<Self>().copied().unwrap_or_default().0
    }

    /// Sets the width, as saved.
    pub fn set(width: Rems, cx: &mut App) {
        cx.set_global(Self(width));
        cx.refresh_windows();
    }

    fn set_pixels(width: Pixels, window: &Window, cx: &mut App) {
        Self::set(Width::side_from_pixels(width, window.rem_size()), cx);
    }
}

/// What is dragged when the left panel's edge is.
struct LeftEdge;

/// The whole window: a rail of places, a side panel on the left (the list of the place), the
/// centre (what is open, in tabs), the status bar under them, the title bar over them where the
/// app draws it. The side panel's width is [`SidePanelWidth`]; it can be collapsed, by leaving it
/// out. What is chosen shows its facts in the margin of what is open ([`Document::margin`]).
///
/// To assistive technology the centre is the window's main landmark, named by
/// [`AppFrame::center_label`].
#[derive(IntoElement)]
pub struct AppFrame {
    style: StyleRefinement,
    id: ElementId,
    label: Option<SharedString>,
    title_bar: Option<TitleBar>,
    rail: Option<AnyElement>,
    left: Option<AnyElement>,
    center: Option<AnyElement>,
    center_label: Option<SharedString>,
    status: Option<StatusBar>,
}

impl AppFrame {
    /// An empty frame.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: None,
            title_bar: None,
            rail: None,
            left: None,
            center: None,
            center_label: None,
            status: None,
        }
    }

    /// What the window is, for assistive technology: the app's name.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The title bar, at the top: where the window has client-side decorations.
    #[must_use]
    pub fn title_bar(mut self, title_bar: TitleBar) -> Self {
        self.title_bar = Some(title_bar);
        self
    }

    /// The rail of places: a [`Rail`](crate::Rail).
    #[must_use]
    pub fn rail(mut self, rail: impl IntoElement) -> Self {
        self.rail = Some(rail.into_any_element());
        self
    }

    /// The left panel, the place's list: a [`SidePanel`]. Left out, it is collapsed.
    #[must_use]
    pub fn left(mut self, panel: impl IntoElement) -> Self {
        self.left = Some(panel.into_any_element());
        self
    }

    /// The centre: what is open, under a [`DocumentHead`].
    #[must_use]
    pub fn center(mut self, center: impl IntoElement) -> Self {
        self.center = Some(center.into_any_element());
        self
    }

    /// What the centre holds, naming its main landmark: the open item's title, "Inbox".
    #[must_use]
    pub fn center_label(mut self, label: impl Into<SharedString>) -> Self {
        self.center_label = Some(label.into());
        self
    }

    /// The status bar.
    #[must_use]
    pub fn status(mut self, status: StatusBar) -> Self {
        self.status = Some(status);
        self
    }
}

/// The edge between the side panel and the centre: the gap between them, dragged to resize.
fn edge(id: (ElementId, &'static str)) -> impl IntoElement {
    div()
        .id(id)
        .w(Space::Xs)
        .h_full()
        .flex_shrink_0()
        .cursor_col_resize()
        .on_drag(LeftEdge, |_, _, _, cx| cx.new(|_| EmptyView))
}

impl RenderOnce for AppFrame {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let width = SidePanelWidth::get(cx);
        let left = self.left.map(|panel| {
            div()
                .flex()
                .h_full()
                .flex_shrink_0()
                .on_drag_move::<LeftEdge>(|event, window, cx| {
                    SidePanelWidth::set_pixels(event.event.position.x - event.bounds.left(), window, cx);
                })
                .child(div().w(width).h_full().child(panel))
                .child(edge((self.id.clone(), "left-edge")))
        });
        let center_id = (self.id.clone(), "center");
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Application)
            .when_some(self.label, StatefulInteractiveElement::aria_label)
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.surfaces().canvas)
            .children(self.title_bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .p(Space::Xs)
                    .pb_0()
                    .children(self.rail.map(|rail| div().pr(Space::Xs).child(rail)))
                    .children(left)
                    .child(
                        div()
                            .id(center_id)
                            .test_support()
                            .role(Role::Main)
                            .when_some(self.center_label, StatefulInteractiveElement::aria_label)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .children(self.center),
                    ),
            )
            .children(self.status))
        .refine_style(&style)
    }
}

impl Styled for AppFrame {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for AppFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppFrame").field("id", &self.id).finish_non_exhaustive()
    }
}

/// What is open in the centre, in an [`Island`]: its head (the tabs, where it lives), then its
/// reading column, and its margin beside it, centred together as one page. The reading column
/// spreads to [`Width::Reading`] (a view's list or board takes the width: [`Document::wide`]);
/// the margin is [`Width::Margin`] wide: the items it links on top, always in the same place, so
/// that choosing one moves nothing, and the chosen one's facts under them, scrolling on their own.
/// The top keeps the room of the smallest list ([`LinkedItems`](crate::LinkedItems)' title and
/// two rows) even when it links nothing ([`Document::margin_item`]): the item stays where it is
/// when that list comes or goes. A taller top (an offer, "Also in", more rows) still moves it by
/// its extra height.
///
/// To assistive technology the margin is a complementary landmark, named by
/// [`Document::margin`] or [`Document::margin_item`].
#[derive(IntoElement)]
pub struct Document {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    head: Option<DocumentHead>,
    wide: bool,
    children: Vec<AnyElement>,
    margin: Option<Margin>,
}

/// A document's margin: what names it, the items it links on top (none when it links nothing),
/// the chosen one's facts.
struct Margin {
    label: SharedString,
    top: Option<AnyElement>,
    item: AnyElement,
}

impl Document {
    /// An empty document; `label` names its island (the open tab's title).
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            head: None,
            wide: false,
            children: Vec::new(),
            margin: None,
        }
    }

    /// Its head: the tabs, where it lives.
    #[must_use]
    pub fn head(mut self, head: DocumentHead) -> Self {
        self.head = Some(head);
        self
    }

    /// Its content takes the width the margin leaves: a view's list or board, not a
    /// conversation.
    #[must_use]
    pub fn wide(mut self, wide: bool) -> Self {
        self.wide = wide;
        self
    }

    /// Its margin, beside the reading column: `top` stays in place (the items it links: a
    /// [`LinkedItems`](crate::LinkedItems)), at least as tall as the smallest list of them;
    /// `item` scrolls under it (the chosen one's facts);
    /// `label` names it ("Linked to acme/infra!88").
    #[must_use]
    pub fn margin(mut self, label: impl Into<SharedString>, top: impl IntoElement, item: impl IntoElement) -> Self {
        self.margin = Some(Margin {
            label: label.into(),
            top: Some(top.into_any_element()),
            item: item.into_any_element(),
        });
        self
    }

    /// Its margin with nothing on top (an item that links nothing): `item` under the room the
    /// smallest list of linked items takes, left empty and without the rule under it, so the item
    /// stays where it is when a list comes; `label` names it.
    #[must_use]
    pub fn margin_item(mut self, label: impl Into<SharedString>, item: impl IntoElement) -> Self {
        self.margin = Some(Margin {
            label: label.into(),
            top: None,
            item: item.into_any_element(),
        });
        self
    }
}

impl ParentElement for Document {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for Document {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let id = self.id.clone();
        // The room of the smallest list on top (its title, the item's own row and one it links):
        // kept with nothing there, so the item under it doesn't move when that list comes or goes.
        let room = crate::LinkedItems::height(crate::LinkedItems::SMALLEST_ROWS, cx);
        let margin = self.margin.map(|Margin { label, top, item }| {
            let ruled = top.is_some();
            div()
                .id((id.clone(), "margin"))
                .test_support()
                .role(Role::Complementary)
                .aria_label(label)
                .w(Width::Margin)
                .h_full()
                .flex_shrink_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_shrink_0()
                        .pt(Space::Md)
                        .pb(Space::Sm)
                        .child(div().min_h(room).children(top)),
                )
                // The rule takes no room: without a list, nothing to set apart.
                .when(ruled, |margin| margin.child(Separator::horizontal()))
                .child(
                    div()
                        .id((id.clone(), "margin-item"))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .pt(Space::Md)
                        .pb(Space::Xl)
                        .child(item),
                )
        });
        let wide = self.wide;
        // A wide page's right gutter is the margin's room: none when there is no margin.
        let gutter = wide && margin.is_some();
        (Island::new(self.id, self.label).size_full().children(self.head).child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(!wide, |page| page.justify_center().px(Space::Xl))
                .when(gutter, |page| page.pr(Space::Xl))
                .gap(Space::Xl)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when(!wide, |column| column.max_w(Width::Reading))
                        .h_full()
                        .flex()
                        .flex_col()
                        .children(self.children),
                )
                .children(margin),
        ))
        .refine_style(&style)
    }
}

impl Styled for Document {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Document {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Document").field("id", &self.id).finish_non_exhaustive()
    }
}

/// A side panel: an [`Island`] under its [`PanelHeader`], whose actions show on hover and while
/// the focus is anywhere in the panel (its list).
#[derive(IntoElement)]
pub struct SidePanel {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    header: Option<PanelHeader>,
    notice: Option<AnyElement>,
    children: Vec<AnyElement>,
}

impl SidePanel {
    /// An empty panel; `label` names it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            header: None,
            notice: None,
            children: Vec::new(),
        }
    }

    /// Its header.
    #[must_use]
    pub fn header(mut self, header: PanelHeader) -> Self {
        self.header = Some(header);
        self
    }

    /// A line under its header, at the header's inset and outside the list's scroll: a
    /// [`Hint`](crate::Hint) about how the panel's list is shown.
    #[must_use]
    pub fn notice(mut self, notice: impl IntoElement) -> Self {
        self.notice = Some(notice.into_any_element());
        self
    }
}

impl ParentElement for SidePanel {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements);
    }
}

impl RenderOnce for SidePanel {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        // The panel's focus, around all of it: the focus in it, its header's actions show.
        let within = window.use_keyed_state((self.id.clone(), "within"), cx, |_, cx| cx.focus_handle());
        let within = within.read(cx).clone();
        let focused = within.contains_focused(window, cx);

        let content = (self.id.clone(), "content");
        let header = self
            .header
            .map(|header| if focused { header.show_actions(true) } else { header });
        let panel = (self.id.clone(), "panel");
        (div()
            .id(panel)
            .track_focus(&within)
            // Shrinks as the island does, in whatever flex row holds it.
            .min_w_0()
            .min_h_0()
            .child(
                Island::new(self.id, self.label)
                    .size_full()
                    .children(header)
                    // The header's inset, so the notice's icon lines up with its title.
                    .children(
                        self.notice
                            .map(|notice| div().px(super::panel::INSET).py(Space::Xs).child(notice)),
                    )
                    .child(
                        div()
                            .id(content)
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(self.children),
                    ),
            )
            .size_full())
        .refine_style(&style)
    }
}

impl Styled for SidePanel {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for SidePanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SidePanel")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

/// The head of what is open in the centre: the tabs, then where it lives (as an editor shows a
/// file's project and branch), then a rule: the content starts under it. Its second row keeps
/// its height with nothing in it (a Settings tab), so the content starts at the same place in
/// every tab.
#[derive(IntoElement)]
pub struct DocumentHead {
    style: StyleRefinement,
    id: ElementId,
    label: Option<SharedString>,
    tabs: TabBar,
    parts: Vec<(AnyElement, SharedString)>,
    status: Option<AnyElement>,
    trailing: Vec<AnyElement>,
}

impl DocumentHead {
    /// The head over `tabs`.
    pub fn new(id: impl Into<ElementId>, tabs: TabBar) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: None,
            tabs,
            parts: Vec::new(),
            status: None,
            trailing: Vec::new(),
        }
    }

    /// What is open, for assistive technology: the document's title.
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Adds a part of where it lives, after `mark` ("acme/infra" after GitLab's mark); repeat.
    #[must_use]
    pub fn part(mut self, mark: impl IntoElement, text: impl Into<SharedString>) -> Self {
        self.parts.push((mark.into_any_element(), text.into()));
        self
    }

    /// The agent's state about it, at the end: an [`AgentStatus`](crate::AgentStatus). The row is
    /// as tall as a small control ([`ControlSize::Sm`]) whatever it holds.
    #[must_use]
    pub fn status(mut self, status: impl IntoElement) -> Self {
        self.status = Some(status.into_any_element());
        self
    }

    /// Something after the state: the tab's actions, small controls ([`ControlSize::Sm`]), as the
    /// row is that tall whatever it holds; repeat for several.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }
}

impl RenderOnce for DocumentHead {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let id = self.id.clone();
        // As tall as a small control whatever it holds, even nothing: a tab's actions or state,
        // once there, move nothing under the head, nor does switching to a tab that has none.
        let context: Div = div().px(Space::Lg).py(Space::Sm).child(
            div()
                .h(ControlSize::Sm.height())
                .flex()
                .items_center()
                .gap(Space::Lg)
                .children(self.parts.into_iter().enumerate().map(|(index, (mark, text))| {
                    div()
                        .flex()
                        .items_center()
                        .gap(Space::Xs)
                        .child(mark)
                        .child(Label::secondary(text).id(ElementId::Name(format!("{id}-part-{index}").into())))
                }))
                .child(div().flex_1())
                .children(self.status)
                .children(self.trailing),
        );
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Banner)
            .when_some(self.label, StatefulInteractiveElement::aria_label)
            .flex_shrink_0()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(self.tabs)
            .child(context))
        .refine_style(&style)
    }
}

impl Styled for DocumentHead {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for DocumentHead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentHead")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
