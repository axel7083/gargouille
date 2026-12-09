//! Forms as assistive technology reads them, and as they lay out.

use gargouille_ui::{FormSection, Label};
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::prelude::*;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use gpui_kit::{Context, Role, TestAppContext, Window};

fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gargouille_ui::theme::set_mode(ThemeMode::Light, cx);
    });
}

struct Section;

impl Render for Section {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        FormSection::new("account", "Account")
            .child(Label::new("Signed in as octocat").id("who"))
            .child(gargouille_ui::Switch::new("login", "Start at login").label_hidden(true))
    }
}

#[gpui_kit::test]
fn a_section_is_a_group_named_by_its_label(cx: &mut TestAppContext) {
    init(cx);
    let (_, cx) = cx.add_window_view(|_, _| Section);
    cx.update(|window, cx| {
        window.render_frame(cx);
        let section = window.find("account");
        assert_eq!(section.role(), Some(Role::Group));
        assert_eq!(section.label(), Some("Account"));
        assert_eq!(window.find_all_by_role(Role::Group).len(), 1);
        assert_eq!(
            window.find_all_by_label("Start at login").len(),
            1,
            "a switch whose label is hidden is still named, once"
        );
    });
}
