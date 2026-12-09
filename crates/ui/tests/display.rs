//! What a user reads, as assistive technology reads it.

use gargouille_ui::{Icon, IconName, IconTone};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, Window, div};

struct Icons;

impl Render for Icons {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().child(Icon::new(IconName::Inbox).tone(IconTone::Muted)).child(
            Icon::new(IconName::Info)
                .tone(IconTone::Danger)
                .label("problem", "Problem"),
        )
    }
}

#[gpui_kit::test]
fn an_icon_is_decorative_unless_it_has_a_name(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Icons);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let images = window.find_all_by_role(Role::Image);
        assert_eq!(images.len(), 1, "only the named one is an image");
        assert_eq!(images[0].label(), Some("Problem"));
        assert_eq!(window.find("problem").role(), Some(Role::Image));
    });
}
