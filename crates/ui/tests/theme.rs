//! The theme's colours by role: the theme's own, following its mode.

use gargouille_ui::theme::{ActiveColors as _, set_mode};
use gpui_kit::TestAppContext;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::theme::ThemeMode;

#[gpui_kit::test]
fn the_colours_are_the_themes_and_follow_its_mode(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        set_mode(ThemeMode::Light, cx);
        let light = cx.colors();
        assert_eq!(light.danger, cx.theme().danger);
        assert_eq!(light.background, cx.theme().background);
        set_mode(ThemeMode::Dark, cx);
        let dark = cx.colors();
        assert_eq!(dark.foreground, cx.theme().foreground);
        assert_ne!(dark, light, "the dark mode's own");
        assert_ne!(dark.background, light.background);
    });
}
