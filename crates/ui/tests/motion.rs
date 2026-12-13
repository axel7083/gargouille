//! Reduced motion: what moves holds still, and says the same.
//!
//! The app follows the system's setting, or the user's choice over it
//! (`theme::set_reduce_motion_preference`); every animation of the kit reads
//! `App::reduce_motion` (docs/design.md, Motion).

use std::path::Path;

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

/// The golden image of `story` in `mode`.
fn golden(story: &str, mode: &str) -> image::RgbaImage {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/goldens/{story}-{mode}.png"));
    image::open(&path)
        .unwrap_or_else(|error| panic!("{}: {error}", path.display()))
        .into_rgba8()
}

#[test]
fn the_moving_spinners_are_drawn_turned() {
    for mode in ["light", "dark"] {
        let (still, moving) = (golden("spinners", mode), golden("spinners-moving", mode));
        assert_eq!(still.dimensions(), moving.dimensions());
        // A ray where there was none: far more than the anti-aliasing of a ray on itself.
        let moved = still
            .pixels()
            .zip(moving.pixels())
            .filter(|(a, b)| a.0.iter().zip(b.0).any(|(a, b)| a.abs_diff(b) > 128))
            .count();
        assert!(
            moved > 20,
            "{mode}: with motion on, the spinners are turned ({moved} pixels moved)"
        );
    }
}

#[gpui_kit::test]
fn the_choice_over_the_system_is_the_kits_switch(cx: &mut TestAppContext) {
    use gargouille_ui::theme::{ReduceMotionPreference, set_reduce_motion_preference};
    cx.update(|cx| {
        gpui_kit::init(cx);
        set_reduce_motion_preference(ReduceMotionPreference::Reduce, cx);
        assert!(cx.reduce_motion());
        set_reduce_motion_preference(ReduceMotionPreference::Allow, cx);
        assert!(!cx.reduce_motion());
        set_reduce_motion_preference(ReduceMotionPreference::Reduce, cx);
        assert!(cx.reduce_motion(), "a choice back, the same as before");
    });
}
