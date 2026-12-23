use std::rc::Rc;
use std::sync::{Arc, LazyLock};

use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::TitleBar as KitTitleBar;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, Decorations, ElementId, Image, ImageFormat, MouseButton, Pixels, Role, SharedString,
    StyleRefinement, TestSupportExt as _, TitlebarOptions, Window, WindowButton, WindowButtonLayout, WindowControlArea,
    WindowDecorations, WindowOptions, div, img, px,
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

/// Who draws what at the top of a window, so [`TitleBar`] draws the rest: the window's title
/// and buttons stay where the platform's users expect them.
///
/// [`TitleBarMode::for_window`] is the window's own; [`TitleBar::mode`] picks another, for a
/// story or a test (visual tests run on Linux).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleBarMode {
    /// The app decorates the window (Linux with client-side decorations): the app's icon, the
    /// title, and the window's buttons, on the sides the desktop puts them.
    ClientSide,
    /// macOS, over the system's transparent title bar ([`TitleBar::window_options`]): room at
    /// the left for the system's traffic lights, then the title. No app icon, no buttons of ours.
    MacOs,
    /// Windows, over the system's hidden title bar ([`TitleBar::window_options`]): the app's
    /// icon and the title at the left, the caption buttons (minimise, maximise, close) at the
    /// right, drawn by the bar and named to the system's hit test.
    Windows,
    /// The system decorates the window (Linux with server-side decorations: KDE, Sway, an X11
    /// session without a compositor): its own title bar has the title and the buttons, so this
    /// one is a slim strip with only what is in its middle and at its end.
    Slim,
}

impl TitleBarMode {
    /// The window's mode: macOS's and Windows' on those, and on Linux (or any other desktop)
    /// as gpui says the window is decorated, which can change while it is open: a compositor
    /// may refuse client-side decorations. Never guessed from the desktop's name.
    #[must_use]
    pub fn for_window(window: &Window) -> Self {
        Self::of(window.window_decorations())
    }

    fn of(decorations: Decorations) -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else if cfg!(target_os = "windows") {
            Self::Windows
        } else if matches!(decorations, Decorations::Client { .. }) {
            Self::ClientSide
        } else {
            Self::Slim
        }
    }

    /// The bar's height: a control's in the comfortable density, a compact one's when slim. On
    /// macOS the strip the traffic lights sit in, as the system's own title bar: gpui keeps them
    /// at a fixed height, so a bar growing with the text would leave them above its centre line.
    fn height(self, window: &Window) -> Pixels {
        let rem = window.rem_size();
        match self {
            Self::ClientSide | Self::Windows => ControlSize::Lg.height().to_pixels(rem),
            Self::MacOs => TrafficLights::strip_height(),
            Self::Slim => ControlSize::Md.height().to_pixels(rem),
        }
    }

    /// The inset at the bar's ends, the same at both so the middle is the window's middle. None
    /// on Windows, whose caption buttons are flush with the window's corner; its start keeps the
    /// inset inside it ([`start_part`]).
    fn inset(self) -> Option<Space> {
        (self != Self::Windows).then_some(INSET)
    }

    /// The buttons the bar draws, on each side: the desktop's layout when the app decorates the
    /// window, Windows' caption buttons at the end, none where the system draws them. Only the
    /// ones the window supports.
    fn buttons(self, window: &Window, cx: &App) -> (Vec<WindowButton>, Vec<WindowButton>) {
        let layout = match self {
            Self::MacOs | Self::Slim => return (Vec::new(), Vec::new()),
            // The desktop's layout, read from its settings on Linux.
            Self::ClientSide => cx.button_layout().unwrap_or_else(at_the_end),
            Self::Windows => at_the_end(),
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
}

/// Minimise, maximise and close, at the end: Windows' caption buttons, and the layout where the
/// desktop gives none (gpui's own default on Linux).
fn at_the_end() -> WindowButtonLayout {
    WindowButtonLayout {
        left: [None; gpui_kit::MAX_BUTTONS_PER_SIDE],
        right: [
            Some(WindowButton::Minimize),
            Some(WindowButton::Maximize),
            Some(WindowButton::Close),
        ],
    }
}

/// Windows' caption buttons, as Windows draws them: 46 effective pixels wide, the title bar's
/// height, flush with each other and the window's corner.
struct CaptionButton;

#[expect(
    clippy::disallowed_methods,
    reason = "Windows' own metric, in the window's pixels: not the app's sizes"
)]
impl CaptionButton {
    fn width() -> Pixels {
        px(46.)
    }
}

/// macOS's window buttons, the traffic lights, as `AppKit` draws them since macOS 11: each 14
/// points wide and 16 high, 6 apart. gpui moves them together to gpui-kit's
/// `traffic_light_position` and never says how big they are
/// ([#773](https://github.com/gargouille-dev/gargouille/issues/773)); points are the
/// window's pixels, whatever the app's text size.
struct TrafficLights;

#[expect(
    clippy::disallowed_methods,
    reason = "macOS's own metrics, in the window's points: not the app's sizes, not scaled with its text"
)]
impl TrafficLights {
    const COUNT: f32 = 3.;
    const WIDTH: f32 = 14.;
    const HEIGHT: f32 = 16.;
    const GAP: f32 = 6.;

    /// Where gpui puts the first light, from the window's top left corner.
    fn position() -> gpui_kit::Point<Pixels> {
        KitTitleBar::title_bar_options()
            .traffic_light_position
            .unwrap_or_default()
    }

    /// Where the last light ends, from the window's left edge.
    fn right() -> Pixels {
        Self::position().x + px(Self::COUNT * Self::WIDTH + (Self::COUNT - 1.) * Self::GAP)
    }

    /// The strip the lights sit in, as high above them as below: gpui sizes the system's title
    /// bar so.
    fn strip_height() -> Pixels {
        px(Self::HEIGHT) + Self::position().y * 2.
    }
}

/// The top of a window, on every platform: the window's title and buttons where the platform
/// puts them ([`TitleBarMode`]), and maybe something in its middle. On gpui-kit's title bar:
/// dragging it moves the window, a double click maximises it.
///
/// Open the window with [`TitleBar::window_options`] and draw the bar in every window: it finds
/// its mode itself ([`TitleBarMode::for_window`]). Where the app decorates the window (Linux
/// with client-side decorations) it has the app's icon, the title and the window's buttons, on
/// the desktop's sides; on macOS it leaves room for the system's traffic lights; on Windows it
/// draws the caption buttons at the right; where the system decorates the window it is a slim
/// strip with neither title nor buttons. The buttons are named and are tab stops, as any
/// button. The bar is a title bar named by the title, but when slim: under the system's own
/// title bar it is a group, named so.
///
/// Something can sit in its middle ([`TitleBar::center`]): a search field. It stays centred on
/// the window while the window is wide enough, and gives way first when it is not.
#[derive(IntoElement)]
pub struct TitleBar {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    labels: WindowControlLabels,
    mode: Option<TitleBarMode>,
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
            mode: None,
            center: None,
            end: Vec::new(),
            on_close: None,
        }
    }

    /// The options to open a window with, for the bar to draw its top: `title` names the window
    /// to the system (its task bar, its window list). gpui-kit's
    /// [`window_options`](KitTitleBar::window_options): the system's title bar transparent on
    /// macOS, its traffic lights where the bar leaves them room, the bar moving the window; hidden
    /// on Windows; client-side decorations asked for on Linux, which the desktop may refuse
    /// ([`TitleBarMode::Slim`]). Set the window's other options over them.
    #[must_use]
    pub fn window_options(title: impl Into<SharedString>) -> WindowOptions {
        let options = KitTitleBar::window_options();
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                ..options.titlebar.unwrap_or_else(KitTitleBar::title_bar_options)
            }),
            window_decorations: Some(WindowDecorations::Client),
            ..options
        }
    }

    /// Draws the bar as on another platform, or as decorated otherwise: for a story or a test.
    /// By default the bar is the window's ([`TitleBarMode::for_window`]).
    #[must_use]
    pub fn mode(mut self, mode: TitleBarMode) -> Self {
        self.mode = Some(mode);
        self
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

/// The window's buttons on one side, in order.
fn controls(
    id: &ElementId,
    side: &'static str,
    buttons: Vec<WindowButton>,
    labels: &WindowControlLabels,
    on_close: Option<&ClickHandler>,
    mode: TitleBarMode,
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
        let caption = mode == TitleBarMode::Windows;
        div()
            // On Windows the system's hit test names these areas (snap layouts show over
            // maximise); the press itself stops at the group, so the click still comes here.
            .when(caption, |this| this.window_control_area(area).h_full())
            .child(
                Button::icon((id.clone(), name), icon, label.clone())
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    // Windows' caption buttons: the bar's height, Windows' width, square, so the
                    // window's corner is Close.
                    .when(caption, |button| {
                        button.w(CaptionButton::width()).h_full().rounded_none()
                    })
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
            .when(mode == TitleBarMode::Windows, |group| group.h_full())
            .when(mode != TitleBarMode::Windows, |group| group.gap(Space::Xs))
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

/// The same inset at both ends of the bar, so its middle is the window's middle: what the
/// platform draws at one end is room inside that end, not padding.
const INSET: Space = Space::Xs;

/// The bar's start: the window's buttons on that side, the traffic lights' room on macOS (but
/// for in full screen, where they go with the menu bar), the app's icon and the title, as `mode`
/// has them. A long title shrinks and truncates; the buttons keep their place, and so do the icon
/// and the lights' room: the middle never covers them.
fn start_part(
    id: &ElementId,
    title: SharedString,
    mode: TitleBarMode,
    controls: Option<AnyElement>,
    window: &Window,
    cx: &App,
) -> impl IntoElement {
    let lights = (mode == TitleBarMode::MacOs && !window.is_fullscreen())
        .then(|| (TrafficLights::right() - INSET.rems().to_pixels(window.rem_size())).max(Pixels::ZERO));
    // Windows' bar has no inset at its ends (the caption buttons are in the corner): the icon,
    // first at the start there, keeps it as a margin. A margin, not the start's padding: the
    // ends' equal shares leave padding out, so the middle stays the window's.
    let own_inset = mode.inset().is_none();
    let icon = matches!(mode, TitleBarMode::ClientSide | TitleBarMode::Windows);
    let title = (mode != TitleBarMode::Slim).then_some(title);
    div()
        .id((id.clone(), "start"))
        .test_support()
        .flex_1()
        .h_full()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .children(controls)
        .when_some(lights, |start, room| {
            start.child(
                div()
                    .id((id.clone(), "traffic-lights"))
                    .test_support()
                    .w(room)
                    .h_full()
                    .flex_shrink_0(),
            )
        })
        .when(icon, |start| {
            start.child(
                div()
                    .id((id.clone(), "icon"))
                    .test_support()
                    .when(own_inset, |icon| icon.ml(INSET))
                    .flex_shrink_0()
                    .child(img(APP_ICON.clone()).size(Typography::Md.line_height())),
            )
        })
        .when_some(title, |start, title| {
            start.child(
                // No width of its own: laid over the room left, its text never keeps the middle
                // from shrinking nor the bar from fitting.
                div()
                    .id((id.clone(), "title"))
                    .test_support()
                    .flex_1()
                    .h_full()
                    .relative()
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .flex()
                            .items_center()
                            .text_color(cx.theme().foreground)
                            .typography(Typography::Sm)
                            .child(div().min_w_0().truncate().child(title)),
                    ),
            )
        })
}

impl RenderOnce for TitleBar {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let mode = self.mode.unwrap_or_else(|| TitleBarMode::for_window(window));
        let (start, end) = mode.buttons(window, cx);
        let start = controls(
            &self.id,
            "start-controls",
            start,
            &self.labels,
            self.on_close.as_ref(),
            mode,
            window,
        );
        let end = controls(
            &self.id,
            "end-controls",
            end,
            &self.labels,
            self.on_close.as_ref(),
            mode,
            window,
        );
        let start = start_part(&self.id, self.title.clone(), mode, start, window, cx);
        let has_center = self.center.is_some();

        (div()
            .id(self.id.clone())
            .test_support()
            // Under the system's own title bar, the slim strip is not a second one.
            .role(if mode == TitleBarMode::Slim {
                Role::Group
            } else {
                Role::TitleBar
            })
            .aria_label(self.title)
            .w_full()
            .flex_shrink_0()
            .child(
                KitTitleBar::new()
                    .window_controls(false)
                    .h(mode.height(window))
                    .map(|bar| match mode.inset() {
                        Some(inset) => bar.pl(inset).pr(inset),
                        None => bar.pl_0().pr_0(),
                    })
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
                            .child(start)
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
                                    // The bar's height: Windows' caption buttons fill it.
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .gap(Space::Sm)
                                    .children(self.end.into_iter().map(|element| {
                                        // Over the bar's drag area (the system's caption on
                                        // Windows): a press here is the element's, never a move.
                                        div()
                                            .occlude()
                                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                            .child(element)
                                    }))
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
