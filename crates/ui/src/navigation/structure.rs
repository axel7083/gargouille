use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::breadcrumb::{Breadcrumb as KitBreadcrumb, BreadcrumbItem};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{ActiveTheme as _, Icon, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, FontWeight, Hsla, Role, SharedString, TestSupportExt as _, Window,
    div,
};

use crate::Label;
use crate::keyboard;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Row, Space, Typography, TypographyExt as _, Width};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;
/// What opening or closing a [`Collapsible`] does, whoever keeps its state.
type Flip = Rc<dyn Fn(&mut Window, &mut App)>;

/// Where the user is, as a path of places, each clickable but the last.
///
/// Follows [shadcn-svelte's breadcrumb](https://www.shadcn-svelte.com/docs/components/breadcrumb).
#[derive(IntoElement)]
pub struct Breadcrumb {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    items: Vec<(SharedString, Option<ClickHandler>)>,
}

impl Breadcrumb {
    /// An empty path; `label` names it ("Location").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            items: Vec::new(),
        }
    }

    /// Adds a place that leads back there; repeat for several.
    #[must_use]
    pub fn link(
        mut self,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push((label.into(), Some(Rc::new(on_click))));
        self
    }

    /// Adds the current place, last.
    #[must_use]
    pub fn current(mut self, label: impl Into<SharedString>) -> Self {
        self.items.push((label.into(), None));
        self
    }
}

impl RenderOnce for Breadcrumb {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = cx.density().size();
        let items = self.items.into_iter().map(|(label, handler)| {
            let item = BreadcrumbItem::new(label);
            match handler {
                Some(handler) => item.on_click(move |event, window, cx| handler(event, window, cx)),
                None => item,
            }
        });
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Navigation)
            .aria_label(self.label)
            .typography(size.typography())
            .child(KitBreadcrumb::new().children(items)))
        .refine_style(&style)
    }
}

impl Styled for Breadcrumb {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A titled part that opens and closes: a section of an item, a group of a list.
///
/// Follows [shadcn-svelte's collapsible](https://www.shadcn-svelte.com/docs/components/collapsible).
/// The chevron is before the title, where the eye starts.
#[derive(IntoElement)]
pub struct Collapsible {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    count: Option<usize>,
    after_count: Option<AnyElement>,
    description: Option<SharedString>,
    status: Option<AnyElement>,
    open: bool,
    show_focus: bool,
    trailing: Option<AnyElement>,
    content: Option<AnyElement>,
    on_toggle: Option<ToggleHandler>,
    columns: bool,
    end: Option<AnyElement>,
    folded: Option<SharedString>,
}

impl Collapsible {
    /// A closed part titled `title`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            count: None,
            after_count: None,
            description: None,
            open: false,
            show_focus: false,
            status: None,
            trailing: None,
            content: None,
            on_toggle: None,
            columns: false,
            end: None,
            folded: None,
        }
    }

    /// Its header on the columns of the rows under it (an [`Item`](crate::Item) with a mark
    /// [`Space::Lg`] wide): the chevron where their marks are, the title where theirs start, its
    /// end where theirs is.
    #[must_use]
    pub(crate) fn columns(mut self) -> Self {
        self.columns = true;
        self
    }

    /// Its description while it is folded only: what its content says once open.
    #[must_use]
    pub(crate) fn folded_description(mut self, description: impl Into<SharedString>) -> Self {
        self.folded = Some(description.into());
        self
    }

    /// Something at the end of the header, in its band: hovered and clicked with it.
    #[must_use]
    pub(crate) fn end(mut self, element: impl IntoElement) -> Self {
        self.end = Some(element.into_any_element());
        self
    }

    /// How many things it holds, after the title.
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    /// Something right after the count, its own control: an [`InfoTip`](crate::InfoTip) on what
    /// the count leaves out. A click or a key on it does not open or close the part.
    #[must_use]
    pub fn after_count(mut self, element: impl IntoElement) -> Self {
        self.after_count = Some(element.into_any_element());
        self
    }

    /// What it holds in a few words, after the count, quieter: "1 running, 11 passed".
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Whether it is open: with [`on_toggle`](Self::on_toggle), its owner's state; without, how
    /// it starts, then it keeps its own.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// Something right after the description, in the header: a spinner while it works.
    #[must_use]
    pub fn status(mut self, status: impl IntoElement) -> Self {
        self.status = Some(status.into_any_element());
        self
    }

    /// Shows its head's focus ring without the focus: for a story.
    #[must_use]
    pub fn show_focus(mut self, show: bool) -> Self {
        self.show_focus = show;
        self
    }

    /// Something at the end of the title: actions on the part.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    /// What it holds when open.
    #[must_use]
    pub fn content(mut self, content: impl IntoElement) -> Self {
        self.content = Some(content.into_any_element());
        self
    }

    /// What opening or closing does, given the new state.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Collapsible {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let height = cx.density().row_height(Row::OneLine);
        let theme = cx.theme();
        let (muted, hover) = (theme.muted_foreground, theme.list_hover);
        let on_toggle = self.on_toggle;
        // Its owner's state when it gives a handler; its own otherwise, from `open`.
        let own = on_toggle.is_none().then(|| {
            let default = self.open;
            window.use_keyed_state((self.id.clone(), "open"), cx, move |_, _| default)
        });
        let open = own.as_ref().map_or(self.open, |own| *own.read(cx));
        let header_id = ElementId::from((self.id.clone(), "header"));
        let toggle = head(
            &self.id,
            &header_id,
            self.title,
            self.count,
            (open, self.columns),
            muted,
            cx,
        );
        let flip = flip(own.as_ref(), on_toggle, open);
        let toggle = toggle.when(self.show_focus, |toggle| toggle.focus_ring_style(window, cx));
        // A disclosure: a tab stop, Enter or Space opens or closes it; its click is the band's.
        let toggle = match &flip {
            Some(flip) => {
                let flip = flip.clone();
                keyboard::toggling(
                    toggle,
                    &header_id,
                    move |window, cx| {
                        flip(window, cx);
                        cx.stop_propagation();
                    },
                    window,
                    cx,
                )
                .into_any_element()
            }
            None => toggle.into_any_element(),
        };
        let description = self.description.or(self.folded.filter(|_| !open));
        let rest = rest(&self.id, description, self.status, self.end, self.columns);
        // One band, hovered and clicked as one: the disclosure, what follows the count (its own
        // click), the rest. No gaps between them: each part pads its own end.
        let band = div()
            .id((self.id.clone(), "band"))
            .test_support()
            .h_full()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .rounded(Radius::Md.get(cx))
            // As the border an item keeps for its outline.
            .when(self.columns, |band| {
                band.border_1().border_color(gpui_kit::transparent_black())
            })
            .cursor_pointer()
            .hover(move |band| band.bg(hover))
            .when_some(flip, |band, flip| band.on_click(move |_, window, cx| flip(window, cx)))
            .child(toggle)
            .children(
                self.after_count
                    .map(|after| div().flex_shrink_0().pr(Space::Xs).cursor_default().child(after)),
            )
            .child(rest);
        let header = div()
            .h(height)
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(band)
            .children(self.trailing);
        (div()
            .id(self.id)
            .flex()
            .flex_col()
            .child(header)
            .when(open, |part| part.children(self.content)))
        .refine_style(&style)
    }
}

/// The rest of the title of the part `id`, up to its trailing actions: its description, its status
/// and, at its end, `end`; on the `columns` of the rows under it, or not.
fn rest(
    id: &ElementId,
    description: Option<SharedString>,
    status: Option<AnyElement>,
    end: Option<AnyElement>,
    columns: bool,
) -> impl IntoElement + use<> {
    let description = description.map(|description| {
        Label::secondary(description)
            .id((id.clone(), "description"))
            .truncate()
            .into_any_element()
    });
    let status = status.map(|status| div().flex_shrink_0().child(status).into_any_element());
    let about = description.into_iter().chain(status);
    let rest = div()
        .id((id.clone(), "rest"))
        .test_support()
        .h_full()
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .pr(if columns { Space::Sm } else { Space::Xs });
    match end {
        // The end has its width first, what is before it is cut: as in an item.
        Some(end) => rest
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(Space::Xs)
                    .children(about),
            )
            .child(div().flex_initial().min_w_0().child(end)),
        None => rest.children(about),
    }
}

/// The head of the part `id`: its chevron, its title and its count, the disclosure `header_id`;
/// on the `columns` of the rows under it, or not.
fn head(
    id: &ElementId,
    header_id: &ElementId,
    title: SharedString,
    count: Option<usize>,
    (open, columns): (bool, bool),
    muted: Hsla,
    cx: &App,
) -> impl StatefulInteractiveElement + ParentElement + IntoElement + Styled + FluentBuilder + use<> {
    div()
        .id(header_id.clone())
        .test_support()
        .role(Role::Button)
        .aria_label(title.clone())
        .aria_expanded(open)
        .h_full()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(if columns { Space::Sm } else { Space::Xs })
        .px(if columns { Space::Sm } else { Space::Xs })
        .rounded(Radius::Md.get(cx))
        .child(
            div()
                .when(columns, |slot| slot.w(Space::Lg).flex().justify_center())
                .child(
                    Icon::new(if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    })
                    .text_color(muted),
                ),
        )
        .child(
            Label::new(title)
                .id((id.clone(), "title"))
                .flex_shrink_0()
                .typography(Typography::Sm)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .children(count.map(|count| {
            Label::new(count.to_string())
                .id((id.clone(), "count"))
                .flex_shrink_0()
                .typography(Typography::Sm)
                .muted(true)
        }))
}

/// What opening or closing does: its owner's `handler`, else its `own` state.
fn flip(own: Option<&Entity<bool>>, handler: Option<ToggleHandler>, open: bool) -> Option<Flip> {
    match (own, handler) {
        (Some(own), _) => {
            let own = own.clone();
            Some(Rc::new(move |_, cx| {
                own.update(cx, |open, cx| {
                    *open = !*open;
                    cx.notify();
                });
            }))
        }
        (None, Some(handler)) => Some(Rc::new(move |window, cx| handler(&!open, window, cx))),
        (None, None) => None,
    }
}

impl Styled for Collapsible {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Controls side by side, at the top of a panel: filters, sort, actions.
///
/// Follows gpui-kit's toolbar; drawn here, so any element fits in it.
#[derive(IntoElement)]
pub struct Toolbar {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    start: Vec<AnyElement>,
    end: Vec<AnyElement>,
}

impl Toolbar {
    /// An empty toolbar; `label` names it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            start: Vec::new(),
            end: Vec::new(),
        }
    }

    /// Adds a control at the start; repeat for several.
    #[must_use]
    pub fn start(mut self, element: impl IntoElement) -> Self {
        self.start.push(element.into_any_element());
        self
    }

    /// Adds a control at the end; repeat for several.
    #[must_use]
    pub fn end(mut self, element: impl IntoElement) -> Self {
        self.end.push(element.into_any_element());
        self
    }
}

impl RenderOnce for Toolbar {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size: ControlSize = cx.density().size();
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.label)
            .flex_shrink_0()
            .h(Row::OneLine.toolbar(size))
            .w_full()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .px(Space::Sm)
            .children(self.start)
            .child(div().flex_1())
            .children(self.end))
        .refine_style(&style)
    }
}

impl Styled for Toolbar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The line at the bottom of the window: sync state, counts, background work.
///
/// Follows gpui-kit's status bar; drawn here, in the type scale, on the window's canvas without a
/// border, as in the Islands look.
#[derive(IntoElement)]
pub struct StatusBar {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    start: Vec<AnyElement>,
    end: Vec<AnyElement>,
}

impl StatusBar {
    /// An empty status bar; `label` names it.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            start: Vec::new(),
            end: Vec::new(),
        }
    }

    /// Adds something at the start; repeat for several.
    #[must_use]
    pub fn start(mut self, element: impl IntoElement) -> Self {
        self.start.push(element.into_any_element());
        self
    }

    /// Adds something at the end; repeat for several.
    #[must_use]
    pub fn end(mut self, element: impl IntoElement) -> Self {
        self.end.push(element.into_any_element());
        self
    }
}

impl RenderOnce for StatusBar {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (background, muted) = (cx.surfaces().canvas, theme.muted_foreground);
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Status)
            .aria_label(self.label)
            .flex_shrink_0()
            .h(ControlSize::Sm.height())
            .w_full()
            .flex()
            .items_center()
            .gap(Space::Md)
            .px(Space::Sm)
            .bg(background)
            .text_color(muted)
            .typography(Typography::Sm)
            .children(self.start)
            .child(div().flex_1())
            .children(self.end))
        .refine_style(&style)
    }
}

impl Styled for StatusBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Panels side by side (or one over the other) with handles between them to resize them.
///
/// Follows [shadcn-svelte's resizable](https://www.shadcn-svelte.com/docs/components/resizable)
/// on gpui-kit's resizable panels.
#[derive(IntoElement)]
pub struct Resizable {
    style: StyleRefinement,
    id: ElementId,
    label: Option<SharedString>,
    vertical: bool,
    panels: Vec<(Option<Width>, AnyElement)>,
}

impl Resizable {
    /// What the panels are, for assistive technology ("Inbox and item").
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Panels side by side.
    pub fn horizontal(id: impl Into<ElementId>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: None,
            vertical: false,
            panels: Vec::new(),
        }
    }

    /// Panels one over the other.
    pub fn vertical(id: impl Into<ElementId>) -> Self {
        Self {
            vertical: true,
            ..Self::horizontal(id)
        }
    }

    /// Adds a panel `size` wide (or high), or sharing what is left when `None`.
    #[must_use]
    pub fn panel(mut self, size: Option<Width>, content: impl IntoElement) -> Self {
        self.panels.push((size, content.into_any_element()));
        self
    }
}

impl RenderOnce for Resizable {
    fn render(mut self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let rem = window.rem_size();
        let group = if self.vertical {
            v_resizable((self.id.clone(), "panels"))
        } else {
            h_resizable((self.id.clone(), "panels"))
        };
        let group = self.panels.into_iter().fold(group, |group, (size, content)| {
            let panel = resizable_panel().child(content);
            group.child(match size {
                Some(size) => panel.size(size.rems().to_pixels(rem)),
                None => panel,
            })
        });
        (div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .when_some(self.label, StatefulInteractiveElement::aria_label)
            .size_full()
            .child(group))
        .refine_style(&style)
    }
}

impl Styled for Resizable {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Breadcrumb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Breadcrumb")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Collapsible {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Collapsible")
            .field("id", &self.id)
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Toolbar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Toolbar").field("id", &self.id).finish_non_exhaustive()
    }
}

impl std::fmt::Debug for StatusBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StatusBar")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Resizable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Resizable")
            .field("id", &self.id)
            .field("panels", &self.panels.len())
            .finish_non_exhaustive()
    }
}
