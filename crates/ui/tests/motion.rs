//! Reduced motion: what moves holds still, and says the same.
//!
//! The switch is gpui's [`App::set_reduce_motion`](gpui_kit::App::set_reduce_motion); every
//! moving part of the kit moves through gpui's animation element, which reads it
//! (docs/design.md, Motion).

use gargouille_ui::Spinner;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, Role, TestAppContext, Window, div};

struct Running;

impl Render for Running {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(Spinner::new("sync", "Syncing"))
    }
}

/// A spinner alone in a window: its role, its name, and how many frames it asks for next.
fn spinner(cx: &mut TestAppContext, reduce_motion: bool) -> (Option<Role>, Option<String>, usize) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
        cx.set_reduce_motion(reduce_motion);
    });
    let (_, cx) = cx.add_window_view(|_, _| Running);
    cx.run_until_parked();
    cx.update(|window, cx| {
        window.render_frame(cx);
        let spinner = window.find("sync");
        let said = (spinner.role(), spinner.label().map(str::to_owned));
        (said.0, said.1, window.simulate_next_frame(cx))
    })
}

#[gpui_kit::test]
fn a_spinner_turns_with_motion(cx: &mut TestAppContext) {
    let (role, name, frames) = spinner(cx, false);
    assert_eq!(role, Some(Role::ProgressIndicator));
    assert_eq!(name.as_deref(), Some("Syncing"));
    assert!(frames > 0, "it turns");
}

#[gpui_kit::test]
fn a_still_spinner_says_what_a_turning_one_does(cx: &mut TestAppContext) {
    let (role, name, frames) = spinner(cx, true);
    assert_eq!(role, Some(Role::ProgressIndicator), "the same role, still");
    assert_eq!(name.as_deref(), Some("Syncing"), "the same name, still");
    assert_eq!(frames, 0, "still: it asks for no frame");
}
