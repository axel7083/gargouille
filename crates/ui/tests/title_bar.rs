//! The title bar: its buttons are named, the keyboard reaches them, and a press on one is the
//! button's (never the start of a window move).

use std::cell::Cell;
use std::rc::Rc;

#[cfg(not(target_os = "macos"))]
use gargouille_ui::tokens::{Space, Typography};
use gargouille_ui::{TitleBar, WindowControlLabels};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, TestSupportExt as _, VisualTestContext, Window, div};
#[cfg(not(target_os = "macos"))]
use gpui_kit::{Modifiers, MouseButton, point};

struct Window_ {
    closed: Rc<Cell<usize>>,
    title: String,
    center: bool,
}

impl Render for Window_ {
    #[expect(clippy::disallowed_methods, reason = "a test's field, not a size drawn")]
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let closed = self.closed.clone();
        let center = self.center;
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
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let closed = Rc::new(Cell::new(0));
    let (_, cx) = cx.add_window_view({
        let closed = closed.clone();
        let title = title.to_owned();
        move |_, _| Window_ { closed, title, center }
    });
    cx.update(|window, cx| window.render_frame(cx));
    (closed, cx)
}

/// The window's buttons, by name, in the order drawn.
#[cfg(not(target_os = "macos"))]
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

#[cfg(not(target_os = "macos"))]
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

#[cfg(target_os = "macos")]
#[gpui_kit::test]
fn on_macos_the_system_buttons_stay(cx: &mut TestAppContext) {
    let (_, cx) = window(cx);
    cx.update(|window, _| {
        for name in ["Minimise", "Maximise", "Close"] {
            assert!(window.try_find_by_label(name).is_none(), "no {name} of ours");
        }
    });
}

#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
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
#[cfg(not(target_os = "macos"))]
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
