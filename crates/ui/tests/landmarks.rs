//! The window's landmarks: the frame's centre is its main one, its right panel the complementary
//! one, each named.

use gargouille_ui::{AppFrame, SidePanel};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{Context, Role, TestAppContext, Window, div};

struct Frame;

impl Render for Frame {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        AppFrame::new("frame")
            .label("Gargouille")
            .left(SidePanel::new("list", "Inbox"))
            .center(div().child("acme/widget#42"))
            .center_label("acme/widget#42")
            .right(SidePanel::new("details", "Details"))
            .right_label("Details")
    }
}

/// The id of the frame's `name` part.
fn part(name: &'static str) -> gpui_kit::ElementId {
    (gpui_kit::ElementId::from("frame"), name).into()
}

#[gpui_kit::test]
fn the_centre_is_the_main_landmark_and_the_right_panel_the_complementary_one(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Frame);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let center = window.find(part("center"));
        assert_eq!(center.role(), Some(Role::Main));
        assert_eq!(center.label(), Some("acme/widget#42"));
        let right = window.find(part("right"));
        assert_eq!(right.role(), Some(Role::Complementary));
        assert_eq!(right.label(), Some("Details"));
    });
}
