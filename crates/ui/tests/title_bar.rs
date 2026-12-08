//! The title bar: its buttons are named, the keyboard reaches them, and a press on one is the
//! button's (never the start of a window move).

use std::cell::Cell;
use std::rc::Rc;

use gargouille_ui::{TitleBar, WindowControlLabels};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, VisualTestContext, Window, div};
#[cfg(not(target_os = "macos"))]
use gpui_kit::{Modifiers, MouseButton, point};

struct Window_ {
    closed: Rc<Cell<usize>>,
    title: String,
}

impl Render for Window_ {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let closed = self.closed.clone();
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
            .on_close(move |_, _, _| closed.set(closed.get() + 1)),
        )
    }
}

fn window(cx: &mut TestAppContext) -> (Rc<Cell<usize>>, &mut VisualTestContext) {
    window_titled(cx, "Gargouille")
}

fn window_titled<'a>(cx: &'a mut TestAppContext, title: &str) -> (Rc<Cell<usize>>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let closed = Rc::new(Cell::new(0));
    let (_, cx) = cx.add_window_view({
        let closed = closed.clone();
        let title = title.to_owned();
        |_, _| Window_ { closed, title }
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
