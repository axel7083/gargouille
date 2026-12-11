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

/// WCAG 2's contrast ratio between two opaque colours.
fn contrast(a: gpui_kit::Rgba, b: gpui_kit::Rgba) -> f32 {
    let channel = |value: f32| {
        if value <= 0.040_45 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance =
        |color: gpui_kit::Rgba| 0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b);
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `color` at `alpha` over the opaque `under`.
fn over(under: gpui_kit::Rgba, color: gpui_kit::Hsla, alpha: f32) -> gpui_kit::Rgba {
    let color = gpui_kit::Rgba::from(color);
    let mix = |under: f32, color: f32| under * (1. - alpha) + color * alpha;
    gpui_kit::Rgba {
        r: mix(under.r, color.r),
        g: mix(under.g, color.g),
        b: mix(under.b, color.b),
        a: 1.,
    }
}

#[gpui_kit::test]
fn highlighted_code_reads_on_every_background_it_is_drawn_on(cx: &mut TestAppContext) {
    use gargouille_ui::theme::ActiveSurfaces as _;
    cx.update(|cx| {
        gpui_kit::init(cx);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            set_mode(mode, cx);
            let theme = cx.theme();
            let island = gpui_kit::Rgba::from(theme.background);
            // gpui-kit's diff: a changed line in its side's status colour at 12%, the words
            // changed in it at 30% more; a code block in Markdown: the inline surface.
            let added = over(island, theme.success, 0.12);
            let removed = over(island, theme.danger, 0.12);
            let backgrounds = [
                ("plain", island),
                ("code block", gpui_kit::Rgba::from(cx.surfaces().inline)),
                ("added", added),
                ("removed", removed),
                ("added words", over(added, theme.success, 0.3)),
                ("removed words", over(removed, theme.danger, 0.3)),
            ];
            let syntax = &theme.highlight_theme.style.syntax;
            let names = serde_json::to_value(syntax).expect("the syntax colours serialise");
            let names = names.as_object().expect("the syntax colours are a map");
            let colours: Vec<(String, gpui_kit::Hsla)> = names
                .keys()
                .filter_map(|name| Some((name.clone(), syntax.style(name)?.color?)))
                .chain([("foreground".to_owned(), theme.foreground)])
                .collect();
            assert!(colours.len() > 10, "{mode:?}: the theme sets its own syntax colours");
            for (name, colour) in &colours {
                for (background_name, background) in backgrounds {
                    let ratio = contrast(gpui_kit::Rgba::from(*colour), background);
                    assert!(
                        ratio >= 4.5,
                        "{mode:?}: {name} on {background_name} is {ratio:.2}:1, under 4.5:1"
                    );
                }
            }
            let comment = syntax
                .style("comment")
                .and_then(|style| style.color)
                .expect("comments have a colour");
            assert!(
                contrast(comment.into(), island) < contrast(theme.foreground.into(), island),
                "{mode:?}: comments are quieter than the code"
            );
        }
    });
}
