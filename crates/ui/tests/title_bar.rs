//! The title bar: its buttons are named, the keyboard reaches them, and a press on one is the
//! button's (never the start of a window move). Each mode leaves the platform its room, and its
//! middle stays the window's middle.

use std::cell::Cell;
use std::rc::Rc;

use gargouille_ui::tokens::{ControlSize, Space, Typography};
use gargouille_ui::{TitleBar, TitleBarMode, WindowControlLabels};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, TestSupportExt as _, VisualTestContext, Window, div};
use gpui_kit::{Modifiers, MouseButton, point};

struct Window_ {
    closed: Rc<Cell<usize>>,
    title: String,
    center: bool,
    mode: Option<TitleBarMode>,
}

impl Render for Window_ {
    #[expect(clippy::disallowed_methods, reason = "a test's field, not a size drawn")]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let closed = self.closed.clone();
        let center = self.center;
        let mode = self.mode;
        div().size_full().child(
            TitleBar::new(
                "window-bar",
                self.title.clone(),
                WindowControlLabels {
                    minimize: "Minimise".into(),
                    maximize: "Maximise".into(),
                    restore: "Restore".into(),
                    close: "Close".into(),
                },
            )
            .on_close(move |_, _, _| closed.set(closed.get() + 1))
            .when_some(mode, TitleBar::mode)
            .when(center, |bar| {
                bar.center(
                    div()
                        .id("search")
                        .test_support()
                        .w(gpui_kit::rems(20.))
                        .h(gpui_kit::rems(1.5))
                        .on_click(|_, _, _| {}),
                )
            }),
        )
    }
}

fn window(cx: &mut TestAppContext) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
    window_titled(cx, "Gargouille")
}

fn window_titled<'a>(cx: &'a mut TestAppContext, title: &str) -> (Rc<Cell<usize>>, &'a mut VisualTestContext) {
    window_with(cx, title, false)
}

fn window_with<'a>(
    cx: &'a mut TestAppContext,
    title: &str,
    center: bool,
) -> (Rc<Cell<usize>>, &'a mut VisualTestContext) {
    window_in(cx, title, center, Some(TitleBarMode::ClientSide))
}

/// A window whose bar is drawn in `mode`, or in the window's own when `None`.
fn window_in<'a>(
    cx: &'a mut TestAppContext,
    title: &str,
    center: bool,
    mode: Option<TitleBarMode>,
) -> (Rc<Cell<usize>>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let closed = Rc::new(Cell::new(0));
    let (_, cx) = cx.add_window_view({
        let closed = closed.clone();
        let title = title.to_owned();
        move |_, _| Window_ {
            closed,
            title,
            center,
            mode,
        }
    });
    cx.update(|window, cx| window.render_frame(cx));
    (closed, cx)
}

/// The window's buttons, by name, in the order drawn.
const BUTTONS: [&str; 3] = ["Minimise", "Maximise", "Close"];

#[gpui_kit::test]
fn the_bar_is_a_title_bar_named_by_its_title(cx: &mut TestAppContext) {
    let (_, cx) = window(cx);
    cx.update(|window, _| {
        let bar = window.find("window-bar");
        assert_eq!(bar.role(), Some(Role::TitleBar));
        assert_eq!(bar.label(), Some("Gargouille"));
    });
}

#[gpui_kit::test]
fn the_window_buttons_are_named_buttons_in_order(cx: &mut TestAppContext) {
    let (_, cx) = window(cx);
    cx.update(|window, _| {
        let lefts: Vec<_> = BUTTONS
            .iter()
            .map(|name| {
                let button = window
                    .find_all_by_label(name)
                    .into_iter()
                    .find(|element| element.role() == Some(Role::Button))
                    .unwrap_or_else(|| panic!("a button {name}"));
                button.bounds().left()
            })
            .collect();
        assert!(lefts.is_sorted(), "minimise, maximise, close, from the left: {lefts:?}");
        assert!(
            window.try_find_by_label("Restore").is_none(),
            "maximise while not maximised"
        );
    });
}

#[gpui_kit::test]
fn tab_reaches_each_window_button_and_enter_closes(cx: &mut TestAppContext) {
    let (closed, cx) = window(cx);
    for name in BUTTONS {
        cx.update(|window, cx| {
            window.focus_next(cx);
            window.render_frame(cx);
            let focused = window
                .find_all_by_label(name)
                .into_iter()
                .find(|element| element.role() == Some(Role::Button))
                .and_then(|button| button.focused());
            assert_eq!(focused, Some(true), "{name} is the next tab stop");
        });
    }
    // gpui-kit's button acts as the key comes up.
    let enter = gpui_kit::Keystroke::parse("enter").expect("a keystroke");
    cx.simulate_event(gpui_kit::KeyDownEvent {
        keystroke: enter.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(gpui_kit::KeyUpEvent { keystroke: enter });
    cx.run_until_parked();
    assert_eq!(closed.get(), 1, "Enter on Close closes");
}

/// The test platform's `start_window_move` is `unimplemented!()`: a press on a button that
/// still started a move would panic here.
#[gpui_kit::test]
fn a_press_on_a_window_button_is_its_click_not_a_move(cx: &mut TestAppContext) {
    let (closed, cx) = window(cx);
    let at = cx.update(|window, _| {
        window
            .find_all_by_label("Close")
            .into_iter()
            .find(|element| element.role() == Some(Role::Button))
            .map(|button| button.bounds())
            .expect("Close is drawn")
            .center()
    });
    // Press, move one pixel, release, as a hand often does.
    let drift = point(at.x - gpui_kit::Pixels::from(1.0_f32), at.y);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::default());
    cx.simulate_mouse_move(drift, Some(MouseButton::Left), Modifiers::default());
    cx.simulate_mouse_up(drift, MouseButton::Left, Modifiers::default());
    assert_eq!(closed.get(), 1, "the click closes");
}

/// The bar maximises on a double click (`zoom`, `unimplemented!()` on the test platform): a
/// double click on a button is the button's two clicks, never the bar's.
#[gpui_kit::test]
fn a_double_click_on_a_window_button_is_not_the_bar_s(cx: &mut TestAppContext) {
    let (closed, cx) = window(cx);
    let at = cx.update(|window, _| {
        window
            .find_all_by_label("Close")
            .into_iter()
            .find(|element| element.role() == Some(Role::Button))
            .map(|button| button.bounds())
            .expect("Close is drawn")
            .center()
    });
    for click_count in 1..=2 {
        cx.simulate_event(gpui_kit::MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        cx.simulate_event(gpui_kit::MouseUpEvent {
            position: at,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count,
        });
    }
    assert_eq!(closed.get(), 2, "two clicks on Close");
}

/// A title longer than the bar truncates: the window's buttons stay in the window.
#[gpui_kit::test]
fn a_long_title_leaves_the_window_buttons_in_view(cx: &mut TestAppContext) {
    let title = "A very long window title ".repeat(40);
    let (_, cx) = window_titled(cx, &title);
    cx.update(|window, _| {
        let width = window.viewport_size().width;
        let close = window
            .find_all_by_label("Close")
            .into_iter()
            .find(|element| element.role() == Some(Role::Button))
            .map(|button| button.bounds())
            .expect("Close is drawn");
        assert!(
            close.right() <= width,
            "Close ends at {:?}, in a {width:?} window",
            close.right()
        );
    });
}

/// What is in the middle is in the window's middle, whatever the title's length.
#[gpui_kit::test]
#[expect(clippy::disallowed_methods, reason = "a test's positions, not sizes drawn")]
fn the_center_is_the_window_s_middle(cx: &mut TestAppContext) {
    let long = "A very long window title ".repeat(40);
    for title in ["Gargouille", long.as_str()] {
        let (_, cx) = window_with(cx, title, true);
        cx.update(|window, _| {
            let middle = window.viewport_size().width / 2.;
            let search = window.find("search").bounds();
            let off = (search.center().x - middle).abs();
            assert!(
                off < gpui_kit::px(1.),
                "centred: {:?} against {middle:?}",
                search.center().x
            );
        });
    }
}

/// The test platform's `start_window_move` is `unimplemented!()`: a press in the middle that
/// started a move would panic here. What is there takes its presses.
#[gpui_kit::test]
fn a_press_in_the_center_is_its_own_not_a_move(cx: &mut TestAppContext) {
    let (_, cx) = window_with(cx, "Gargouille", true);
    let at = cx.update(|window, _| window.find("search").bounds().center());
    let drift = gpui_kit::point(at.x - gpui_kit::Pixels::from(1.0_f32), at.y);
    cx.simulate_mouse_down(at, gpui_kit::MouseButton::Left, gpui_kit::Modifiers::default());
    cx.simulate_mouse_move(drift, Some(gpui_kit::MouseButton::Left), gpui_kit::Modifiers::default());
    cx.simulate_mouse_up(drift, gpui_kit::MouseButton::Left, gpui_kit::Modifiers::default());
}

/// In a narrow window the title gives way first: the middle keeps its width while the title can
/// still shrink.
#[gpui_kit::test]
#[expect(clippy::disallowed_methods, reason = "a test's window and sizes, not sizes drawn")]
fn the_title_gives_way_before_the_center(cx: &mut TestAppContext) {
    let (_, cx) = window_with(cx, &"A very long window title ".repeat(4), true);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(640.), gpui_kit::px(200.)));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let search = window.find("search").bounds();
        let own = gpui_kit::rems(20.).to_pixels(window.rem_size());
        assert!(
            (search.size.width - own).abs() < gpui_kit::px(0.5),
            "the middle keeps its width: {:?}",
            search.size.width
        );
    });
}

/// In a narrow window the title gives way, then the middle: it shrinks, never over the app's icon,
/// and the window's buttons stay in view.
#[gpui_kit::test]
#[expect(clippy::disallowed_methods, reason = "a test's window and sizes, not sizes drawn")]
fn a_narrow_window_shrinks_the_center_not_the_buttons(cx: &mut TestAppContext) {
    let (_, cx) = window_with(cx, "Gargouille", true);
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(300.), gpui_kit::px(200.)));
    cx.update(|window, cx| {
        window.render_frame(cx);
        let width = window.viewport_size().width;
        let close = window
            .find_all_by_label("Close")
            .into_iter()
            .find(|element| element.role() == Some(Role::Button))
            .map(|button| button.bounds())
            .expect("Close is drawn");
        assert!(
            close.right() <= width,
            "Close in view: {:?} in {width:?}",
            close.right()
        );
        let search = window.find("search").bounds();
        assert!(
            search.size.width < gpui_kit::rems(20.).to_pixels(window.rem_size()),
            "the middle shrinks"
        );
        let start = window.find((gpui_kit::ElementId::from("window-bar"), "start")).bounds();
        let icon = Typography::Md.line_height().to_pixels(window.rem_size());
        assert!(start.size.width >= icon, "the app's icon stays: {:?}", start.size.width);
        assert!(search.left() >= start.right(), "the middle never covers the start");
        let buttons = window
            .find((gpui_kit::ElementId::from("window-bar"), "end-controls"))
            .bounds();
        let gap = Space::Sm.rems().to_pixels(window.rem_size());
        assert!(
            buttons.left() - search.right() >= gap - gpui_kit::px(0.5),
            "a gap between the middle and the buttons: {:?}",
            buttons.left() - search.right()
        );
    });
}

/// `actual` is `expected`, but for the layout's rounding to whole pixels.
#[track_caller]
#[expect(clippy::disallowed_methods, reason = "a test's tolerance, not a size drawn")]
fn assert_near(actual: gpui_kit::Pixels, expected: gpui_kit::Pixels, what: &str) {
    assert!(
        (actual - expected).abs() < gpui_kit::px(1.),
        "{what}: {actual:?}, not {expected:?}"
    );
}

/// The bar's part named `name`, if drawn.
fn part(window: &Window, name: &'static str) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
    window
        .try_find((gpui_kit::ElementId::from("window-bar"), name))
        .map(|part| part.bounds())
}

/// Every mode: the bar is a title bar named by its title, and its middle is the window's middle,
/// whatever the platform draws at one end.
#[gpui_kit::test]
#[expect(clippy::disallowed_methods, reason = "a test's positions, not sizes drawn")]
fn in_every_mode_the_center_is_the_window_s_middle(cx: &mut TestAppContext) {
    for mode in [
        TitleBarMode::ClientSide,
        TitleBarMode::MacOs,
        TitleBarMode::Windows,
        TitleBarMode::Slim,
    ] {
        let (_, cx) = window_in(cx, "Gargouille", true, Some(mode));
        cx.update(|window, _| {
            let bar = window.find("window-bar");
            assert_eq!(bar.role(), Some(Role::TitleBar), "{mode:?}");
            assert_eq!(bar.label(), Some("Gargouille"), "{mode:?}: named by its title");
            let middle = window.viewport_size().width / 2.;
            let search = window.find("search").bounds();
            assert!(
                (search.center().x - middle).abs() < gpui_kit::px(1.),
                "{mode:?}: centred, {:?} against {middle:?}",
                search.center().x
            );
        });
    }
}

/// macOS: the system's traffic lights are over the bar's start, three 14-point lights 6 apart
/// from where gpui-kit puts them; the bar leaves them their room, draws no buttons and no icon,
/// and is as high as their strip.
#[gpui_kit::test]
#[expect(clippy::disallowed_methods, reason = "macOS's own metrics, not sizes drawn")]
fn on_macos_the_traffic_lights_have_their_room(cx: &mut TestAppContext) {
    let (_, cx) = window_in(cx, "Gargouille", true, Some(TitleBarMode::MacOs));
    cx.update(|window, _| {
        let lights = gpui_kit::component::TitleBar::title_bar_options()
            .traffic_light_position
            .expect("gpui-kit places the traffic lights");
        let room = part(window, "traffic-lights").expect("room for the traffic lights");
        assert_near(
            room.left(),
            Space::Xs.rems().to_pixels(window.rem_size()),
            "from the bar's inset",
        );
        assert_near(
            room.right(),
            lights.x + gpui_kit::px(3. * 14. + 2. * 6.),
            "up to the last light",
        );
        let title = part(window, "title").expect("the title");
        assert!(title.left() > room.right(), "the title after the lights");
        assert!(part(window, "icon").is_none(), "no app icon on macOS");
        for name in BUTTONS {
            assert!(window.try_find_by_label(name).is_none(), "no {name} of ours");
        }
        let bar = window.find("window-bar").bounds();
        assert!(
            bar.size.height >= lights.y * 2. + gpui_kit::px(16.),
            "the lights' strip fits: {:?}",
            bar.size.height
        );
    });
}

/// macOS in full screen: the traffic lights go with the menu bar, and so does their room.
#[gpui_kit::test]
fn on_macos_in_full_screen_the_room_goes(cx: &mut TestAppContext) {
    let (_, cx) = window_in(cx, "Gargouille", true, Some(TitleBarMode::MacOs));
    cx.update(|window, cx| {
        window.toggle_fullscreen();
        // The test window reports no resize: draw again, as a real one would.
        window.refresh();
        window.draw(cx).clear(cx);
        assert!(part(window, "traffic-lights").is_none(), "no room in full screen");
    });
}

/// Windows: the app's icon and the title at the start, the caption buttons (minimise, maximise,
/// close) at the end, the last against the window's edge but for the bar's inset.
#[gpui_kit::test]
fn on_windows_the_caption_buttons_are_at_the_end(cx: &mut TestAppContext) {
    let (_, cx) = window_in(cx, "Gargouille", true, Some(TitleBarMode::Windows));
    cx.update(|window, _| {
        assert!(part(window, "start-controls").is_none(), "nothing at the start");
        assert!(part(window, "icon").is_some() && part(window, "title").is_some());
        let buttons = part(window, "end-controls").expect("the caption buttons");
        let inset = Space::Xs.rems().to_pixels(window.rem_size());
        assert_near(buttons.right(), window.viewport_size().width - inset, "against the end");
        let lefts: Vec<_> = BUTTONS
            .iter()
            .map(|name| {
                window
                    .find_all_by_label(name)
                    .into_iter()
                    .find(|element| element.role() == Some(Role::Button))
                    .unwrap_or_else(|| panic!("a button {name}"))
                    .bounds()
                    .left()
            })
            .collect();
        assert!(lefts.is_sorted(), "minimise, maximise, close: {lefts:?}");
    });
}

/// The system decorates the window: a slim strip with neither title, icon nor buttons, still a
/// title bar named by its title, its middle still there.
#[gpui_kit::test]
fn where_the_system_decorates_the_bar_is_slim(cx: &mut TestAppContext) {
    let (_, cx) = window_in(cx, "Gargouille", true, Some(TitleBarMode::Slim));
    cx.update(|window, _| {
        for name in ["title", "icon", "start-controls", "end-controls", "traffic-lights"] {
            assert!(part(window, name).is_none(), "no {name}");
        }
        let bar = window.find("window-bar").bounds();
        assert_eq!(bar.size.height, ControlSize::Md.height().to_pixels(window.rem_size()));
        assert!(window.try_find("search").is_some(), "the middle stays");
    });
}

/// By default the bar is the window's: macOS's or Windows' there, and elsewhere as gpui says the
/// window is decorated (the test window is decorated by the system).
#[gpui_kit::test]
fn by_default_the_bar_follows_the_window(cx: &mut TestAppContext) {
    let (_, cx) = window_in(cx, "Gargouille", true, None);
    cx.update(|window, _| {
        let expected = if cfg!(target_os = "macos") {
            TitleBarMode::MacOs
        } else if cfg!(target_os = "windows") {
            TitleBarMode::Windows
        } else {
            TitleBarMode::Slim
        };
        assert_eq!(TitleBarMode::for_window(window), expected);
        assert_eq!(
            part(window, "title").is_none(),
            expected == TitleBarMode::Slim,
            "drawn as its mode"
        );
    });
}

/// The window's options: gpui-kit's, with the window's title for the system, and client-side
/// decorations asked for where the desktop may give them.
#[test]
fn the_window_options_are_gpui_kit_s_with_the_title() {
    let options = TitleBar::window_options("Gargouille");
    let kit = gpui_kit::component::TitleBar::title_bar_options();
    let titlebar = options.titlebar.expect("title bar options");
    assert_eq!(titlebar.title.as_deref(), Some("Gargouille"));
    assert!(titlebar.appears_transparent, "the bar draws over the system's");
    assert_eq!(titlebar.traffic_light_position, kit.traffic_light_position);
    assert!(options.app_owns_titlebar_drag, "the bar moves the window");
    assert_eq!(options.window_decorations, Some(gpui_kit::WindowDecorations::Client));
}
