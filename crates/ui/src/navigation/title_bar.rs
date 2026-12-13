use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::TitleBar as KitTitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Image, ImageFormat, MouseButton, Role, SharedString, StyleRefinement,
    TestSupportExt as _, Window, WindowButton, WindowButtonLayout, WindowControlArea, div, img,
};

use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant};

/// What closing the window does.
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The app's icon, decoded once.
static APP_ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Png,
        include_bytes!("../../../../assets/icon/dev.gargouille.Gargouille.png").to_vec(),
    ))
});

/// The names of the window's buttons, read by assistive technology and shown as tooltips.
#[derive(Debug, Clone)]
pub struct WindowControlLabels {
    /// "Minimise".
    pub minimize: SharedString,
    /// "Maximise".
    pub maximize: SharedString,
    /// "Restore", in place of maximise while the window is maximised.
    pub restore: SharedString,
    /// "Close".
    pub close: SharedString,
}

/// The top of a window the app decorates itself: the app's icon and the window's title at the
/// start, the window's buttons (minimise, maximise or restore, close) where the platform leaves
/// them to the app. On gpui-kit's title bar: dragging it moves the window, a double click
/// maximises it.
///
/// Draw it only where the window has client-side decorations: where the system draws its own,
/// it carries the title and the buttons. On macOS the system's buttons stay, and room is left
/// for them; on Linux the buttons follow the desktop's layout (which side, which buttons). The
/// buttons are named and are tab stops, as any button.
///
/// Something can sit in its middle ([`TitleBar::center`]): a search field. It stays centred
/// between the bar's ends while the window is wide enough, and gives way first when it is not.
#[derive(IntoElement)]
pub struct TitleBar {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    labels: WindowControlLabels,
    center: Option<AnyElement>,
    end: Vec<AnyElement>,
    on_close: Option<ClickHandler>,
}

impl TitleBar {
    /// A title bar showing `title`, its buttons named by `labels`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, labels: WindowControlLabels) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            labels,
            center: None,
            end: Vec::new(),
            on_close: None,
        }
    }

    /// What sits in the middle, centred between the bar's ends: a search field. It takes its own
    /// width, and shrinks when the window is too narrow for it and the ends (the title gives way
    /// first, then the middle; the window's buttons always stay). A press on it is its own,
    /// never the start of a window move.
    #[must_use]
    pub fn center(mut self, element: impl IntoElement) -> Self {
        self.center = Some(element.into_any_element());
        self
    }

    /// Adds something at the end, before the window's buttons; repeat for several.
    #[must_use]
    pub fn end(mut self, element: impl IntoElement) -> Self {
        self.end.push(element.into_any_element());
        self
    }

    /// What closing the window does: by default, it is removed.
    #[must_use]
    pub fn on_close(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_close = Some(Rc::new(handler));
        self
    }
}

/// The buttons the app draws, on each side: none on macOS (the system's stay), the desktop's
/// layout on Linux, minimise, maximise and close at the end on Windows. Only the ones the
/// window supports.
fn layout(window: &Window, cx: &App) -> (Vec<WindowButton>, Vec<WindowButton>) {
    if cfg!(target_os = "macos") {
        return (Vec::new(), Vec::new());
    }
    #[cfg(target_os = "linux")]
    let layout = cx.button_layout().unwrap_or_else(WindowButtonLayout::linux_default);
    #[cfg(not(target_os = "linux"))]
    let layout = {
        let _ = cx;
        WindowButtonLayout {
            left: [None; gpui_kit::MAX_BUTTONS_PER_SIDE],
            right: [
                Some(WindowButton::Minimize),
                Some(WindowButton::Maximize),
                Some(WindowButton::Close),
            ],
        }
    };
    let supported = window.window_controls();
    let keep = |buttons: [Option<WindowButton>; gpui_kit::MAX_BUTTONS_PER_SIDE]| -> Vec<WindowButton> {
        buttons
            .into_iter()
            .flatten()
            .filter(|button| match button {
                WindowButton::Minimize => supported.minimize,
                WindowButton::Maximize => supported.maximize,
                WindowButton::Close => true,
            })
            .collect()
    };
    (keep(layout.left), keep(layout.right))
}

/// The window's buttons on one side, in order.
fn controls(
    id: &ElementId,
    side: &'static str,
    buttons: Vec<WindowButton>,
    labels: &WindowControlLabels,
    on_close: Option<&ClickHandler>,
    window: &Window,
) -> Option<AnyElement> {
    if buttons.is_empty() {
        return None;
    }
    let maximized = window.is_maximized();
    let children = buttons.into_iter().map(|button| {
        let (name, icon, label, area) = match button {
            WindowButton::Minimize => (
                "minimize",
                IconName::WindowMinimize,
                &labels.minimize,
                WindowControlArea::Min,
            ),
            WindowButton::Maximize if maximized => (
                "maximize",
                IconName::WindowRestore,
                &labels.restore,
                WindowControlArea::Max,
            ),
            WindowButton::Maximize => (
                "maximize",
                IconName::WindowMaximize,
                &labels.maximize,
                WindowControlArea::Max,
            ),
            WindowButton::Close => ("close", IconName::WindowClose, &labels.close, WindowControlArea::Close),
        };
        let on_close = on_close.cloned();
        div()
            // On Windows the system's hit test names these areas (snap layouts show over
            // maximise); the press itself stops at the group, so the click still comes here.
            .when(cfg!(target_os = "windows"), |this| this.window_control_area(area))
            .child(
                Button::icon((id.clone(), name), icon, label.clone())
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .on_click(move |event, window, cx| match button {
                        WindowButton::Minimize => window.minimize_window(),
                        WindowButton::Maximize => window.zoom_window(),
                        WindowButton::Close => match &on_close {
                            Some(on_close) => on_close(event, window, cx),
                            None => window.remove_window(),
                        },
                    }),
            )
    });
    Some(
        div()
            .id((id.clone(), side))
            .test_support()
            .role(Role::Group)
            .flex()
            .items_center()
            .gap(Space::Xs)
            .flex_shrink_0()
            // Over the bar's drag area: the system's hit test finds the buttons' areas, not a
            // drag.
            .occlude()
            // A press here is a button's, never the start of a move or a double click.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(children)
            .into_any_element(),
    )
}

impl RenderOnce for TitleBar {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let (start, end) = layout(window, cx);
        let start = controls(
            &self.id,
            "start-controls",
            start,
            &self.labels,
            self.on_close.as_ref(),
            window,
        );
        let end = controls(
            &self.id,
            "end-controls",
            end,
            &self.labels,
            self.on_close.as_ref(),
            window,
        );
        let foreground = cx.theme().foreground;
        let has_center = self.center.is_some();

        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::TitleBar)
            .aria_label(self.title.clone())
            .w_full()
            .flex_shrink_0()
            .child(
                KitTitleBar::new()
                    .window_controls(false)
                    .h(ControlSize::Lg.height())
                    // The same inset at both ends, so the middle is the window's middle; macOS keeps
                    // the kit's, room for its traffic lights.
                    .when(cfg!(not(target_os = "macos")), |bar| bar.pl(Space::Xs))
                    .pr(Space::Xs)
                    .bg(cx.surfaces().canvas)
                    .border_color(cx.surfaces().canvas)
                    .child(
                        // Ours, in one row with no width of its own: gpui-kit's bar never shrinks
                        // below what it holds (it has no `min_w_0`), so what it holds must not ask
                        // for its text's or the middle's width, or the bar would widen past the
                        // window. Contained here, not fixed in the kit.
                        div()
                            .flex_1()
                            .w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .gap(Space::Sm)
                            .child(
                                // A long title shrinks and truncates; the buttons keep their place,
                                // and so does the icon: the middle never covers it.
                                div()
                                    .id((self.id.clone(), "start"))
                                    .test_support()
                                    .flex_1()
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .gap(Space::Sm)
                                    .children(start)
                                    .child(img(APP_ICON.clone()).size(Typography::Md.line_height()).flex_shrink_0())
                                    .child(
                                        // No width of its own: laid over the room left, its text never
                                        // keeps the middle from shrinking nor the bar from fitting.
                                        div().flex_1().h_full().relative().child(
                                            div()
                                                .absolute()
                                                .inset_0()
                                                .flex()
                                                .items_center()
                                                .text_color(foreground)
                                                .typography(Typography::Sm)
                                                .child(div().min_w_0().truncate().child(self.title)),
                                        ),
                                    ),
                            )
                            .when_some(self.center, |bar, center| {
                                bar.child(
                                    div()
                                        .id((self.id.clone(), "center"))
                                        .test_support()
                                        .min_w_0()
                                        .flex()
                                        .justify_center()
                                        // Over the bar's drag area: a press here is the middle's.
                                        .occlude()
                                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                        .child(center),
                                )
                            })
                            .child(
                                div()
                                    .id((self.id.clone(), "end"))
                                    .test_support()
                                    // With something in the middle, the ends share the room left
                                    // equally, so the middle is centred; the end never narrower than
                                    // what it holds.
                                    .when(has_center, |end| end.flex_1().justify_end())
                                    .flex_shrink_0()
                                    .flex()
                                    .items_center()
                                    .gap(Space::Sm)
                                    .children(self.end)
                                    .children(end),
                            ),
                    ),
            ))
        .refine_style(&style)
    }
}

impl Styled for TitleBar {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for TitleBar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TitleBar").field("id", &self.id).finish_non_exhaustive()
    }
}
