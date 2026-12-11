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

#[gpui_kit::test]
fn the_focus_ring_is_a_soft_accent_in_both_modes(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            set_mode(mode, cx);
            let theme = cx.theme();
            // gpui-kit draws it as a focused control's border and, at half strength, a band
            // outside it: in the full accent, that read as a double border (#500).
            let from_background = |color: gpui_kit::Hsla| (color.l - theme.background.l).abs();
            assert!(
                from_background(theme.ring) < from_background(theme.primary),
                "{mode:?}: the ring is softer than the accent"
            );
            assert!(
                (theme.ring.h - theme.primary.h).abs() < 0.02,
                "{mode:?}: the ring is the accent's hue"
            );
            assert!(
                from_background(theme.ring) > from_background(theme.input),
                "{mode:?}: the ring still stands out from a field's border at rest"
            );
        }
    });
}
