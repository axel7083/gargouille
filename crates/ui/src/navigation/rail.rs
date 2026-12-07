use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClickEvent, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::Label;
use crate::keyboard;
use crate::tokens::{Radius, Space, Typography, TypographyExt as _, Width};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One place of a [`Rail`]: its icon with its name under it, and a dot when something there
/// waits for the user.
#[derive(IntoElement)]
pub struct RailItem {
    style: StyleRefinement,
    id: ElementId,
    icon: IconName,
    label: SharedString,
    active: bool,
    dot: bool,
    on_click: Option<ClickHandler>,
}

impl RailItem {
    /// The place `label`, drawn as `icon`.
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            icon,
            label: label.into(),
            active: false,
            dot: false,
            on_click: None,
        }
    }

    /// Whether it is where the user is.
    #[must_use]
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// A dot at its icon's corner: something there waits for the user.
    #[must_use]
    pub fn dot(mut self, dot: bool) -> Self {
        self.dot = dot;
        self
    }

    /// What a click does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for RailItem {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        // A tab stop when it goes somewhere: Enter follows it, as a link.
        let stop = self
            .on_click
            .is_some()
            .then(|| keyboard::tab_stop(&self.id, window, cx));
        let ring = stop.as_ref().is_some_and(|(_, ring)| *ring);

        let theme = cx.theme();
        let (fg, muted, active, hover, accent) = (
            theme.foreground,
            theme.muted_foreground,
            theme.secondary_active,
            theme.list_hover,
            theme.primary,
        );
        let color = if self.active { fg } else { muted };
        let on_click = self.on_click;
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Link)
            .aria_label(self.label.clone())
            .aria_selected(self.active)
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(Space::Xxs)
            .py(Space::Sm)
            .rounded(Radius::Lg.get(cx))
            .when(self.active, |item| item.bg(active))
            .when(!self.active, |item| item.hover(move |item| item.bg(hover)))
            .when_some(on_click.zip(stop), |item, (handler, (focus, _))| {
                let key = handler.clone();
                item.track_focus(&focus)
                    .on_click(move |event, window, cx| handler(event, window, cx))
                    .on_key_down(move |event, window, cx| {
                        if keyboard::acts(Role::Link, event) {
                            cx.stop_propagation();
                            key(&ClickEvent::default(), window, cx);
                        }
                    })
            })
            .when(ring, |item| item.focus_ring_style(window, cx))
            .child(
                div()
                    .relative()
                    .child(Icon::new(self.icon).size(Space::Lg).text_color(color))
                    .when(self.dot, |icon| {
                        icon.child(
                            div()
                                .absolute()
                                .top(Space::Xxs.negative())
                                .right(Space::Xs.negative())
                                .size(Space::Sm)
                                .rounded(Radius::Full.get(cx))
                                .bg(accent),
                        )
                    }),
            )
            .child(
                Label::new(self.label)
                    .id((self.id, "label"))
                    .typography(Typography::Xs)
                    .text_color(color),
            ))
        .refine_style(&style)
    }
}

impl Styled for RailItem {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// The places of a window, as a column of icons with their names under them, at the window's
/// edge, on the canvas.
#[derive(IntoElement)]
pub struct Rail {
    id: ElementId,
    label: SharedString,
    top: Option<AnyElement>,
    items: Vec<AnyElement>,
    bottom: Vec<AnyElement>,
}

impl Rail {
    /// An empty rail; `label` names it ("Places").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            top: None,
            items: Vec::new(),
            bottom: Vec::new(),
        }
    }

    /// What comes first: the workspace.
    #[must_use]
    pub fn top(mut self, element: impl IntoElement) -> Self {
        self.top = Some(element.into_any_element());
        self
    }

    /// Adds a place; repeat for several.
    #[must_use]
    pub fn item(mut self, item: impl IntoElement) -> Self {
        self.items.push(item.into_any_element());
        self
    }

    /// Adds something at the bottom: settings.
    #[must_use]
    pub fn bottom(mut self, item: impl IntoElement) -> Self {
        self.bottom.push(item.into_any_element());
        self
    }
}

impl RenderOnce for Rail {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div()
            .id(self.id)
            .test_support()
            .role(Role::Navigation)
            .aria_label(self.label)
            .w(Width::Rail)
            .h_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .items_center()
            .gap(Space::Xs)
            .py(Space::Xs)
            .children(self.top)
            .children(self.items)
            .child(div().flex_1())
            .children(self.bottom)
    }
}

impl std::fmt::Debug for Rail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rail").field("id", &self.id).finish_non_exhaustive()
    }
}

impl std::fmt::Debug for RailItem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RailItem")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
