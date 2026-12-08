use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::breadcrumb::{Breadcrumb as KitBreadcrumb, BreadcrumbItem};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::{ActiveTheme as _, Icon, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::Label;
use crate::keyboard;
use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Row, Space, Typography, TypographyExt as _, Width};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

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
    description: Option<SharedString>,
    status: Option<AnyElement>,
    open: bool,
    trailing: Option<AnyElement>,
    content: Option<AnyElement>,
    on_toggle: Option<ToggleHandler>,
}

impl Collapsible {
    /// A closed part titled `title`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            count: None,
            description: None,
            open: false,
            status: None,
            trailing: None,
            content: None,
            on_toggle: None,
        }
    }

    /// How many things it holds, after the title.
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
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
        // Only the chevron, the title and the count toggle: the trailing actions do not.
        let toggle = div()
            .id(header_id.clone())
            .test_support()
            .role(Role::Button)
            .aria_label(self.title.clone())
            .aria_expanded(open)
            .h_full()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .px(Space::Xs)
            .rounded(Radius::Md.get(cx))
            .cursor_pointer()
            .hover(move |row| row.bg(hover))
            .child(
                Icon::new(if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .text_color(muted),
            )
            .child(
                Label::new(self.title)
                    .id((self.id.clone(), "title"))
                    .flex_shrink_0()
                    .typography(Typography::Sm)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .children(self.count.map(|count| {
                Label::new(count.to_string())
                    .id((self.id.clone(), "count"))
                    .flex_shrink_0()
                    .typography(Typography::Sm)
                    .muted(true)
            }))
            .children(self.description.map(|description| {
                Label::secondary(description)
                    .id((self.id.clone(), "description"))
                    .truncate()
            }))
            .children(self.status.map(|status| div().flex_shrink_0().child(status)));
        // A disclosure: a click, a tab stop, Enter or Space opens or closes it.
        let toggle = match (own, on_toggle) {
            (Some(own), _) => keyboard::disclosure(toggle, &own, &header_id, window, cx).into_any_element(),
            (None, Some(handler)) => {
                let (focus, ring) = keyboard::tab_stop(&header_id, window, cx);
                toggle
                    .track_focus(&focus)
                    .on_click(move |_, window, cx| handler(&!open, window, cx))
                    .when(ring, |toggle| toggle.focus_ring_style(window, cx))
                    .into_any_element()
            }
            (None, None) => toggle.into_any_element(),
        };
        let header = div()
            .h(height)
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(toggle)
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
