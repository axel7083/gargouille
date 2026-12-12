//! Every bundled font loads on this platform's own text system (Core Text, DirectWrite,
//! cosmic-text), and the emoji family draws a reaction (on macOS, through Core Text's cascade to
//! Apple Color Emoji). The code font: only installed monospace families are offered, and a
//! family the machine lacks is never used.
//!
//! Its own `main`, not libtest's: macOS builds its platform only on the main thread, where libtest
//! runs no test. It answers a runner's listing (`--list`, as nextest asks) with its tests.

use std::borrow::Cow;

use gargouille_ui::theme::{
    EMOJI_FAMILY, FAMILY, FONTS, MONO_FAMILY, code_font, monospace_families, register_fonts, set_code_font, set_mode,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::theme::ThemeMode;
use gpui_kit::{FontRun, Pixels, TestAppContext, TestDispatcher, font};

/// The tests of this file, as runners name them.
const TESTS: &[(&str, fn())] = &[
    (
        "bundled_fonts_load_and_the_emoji_family_draws_a_reaction",
        bundled_fonts_load_and_the_emoji_family_draws_a_reaction,
    ),
    (
        "the_code_font_is_an_installed_family_and_only_monospace_ones_are_offered",
        the_code_font_is_an_installed_family_and_only_monospace_ones_are_offered,
    ),
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    if flag("--list") {
        if !flag("--ignored") {
            for (name, _) in TESTS {
                println!("{name}: test");
            }
        }
        return;
    }
    // A filter naming another test runs nothing.
    let exact = flag("--exact");
    let filters: Vec<&String> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
    let chosen: Vec<_> = TESTS
        .iter()
        .filter(|(name, _)| {
            filters.is_empty()
                || filters.iter().any(|filter| {
                    if exact {
                        *filter == name
                    } else {
                        name.contains(filter.as_str())
                    }
                })
        })
        .collect();
    println!("running {} test(s)", chosen.len());
    for (name, test) in chosen {
        test();
        println!("test {name} ... ok");
    }
}

fn bundled_fonts_load_and_the_emoji_family_draws_a_reaction() {
    let text_system = gpui_kit::platform::current_platform(true).text_system();
    for &(name, bytes) in FONTS {
        assert!(
            text_system.add_fonts(vec![Cow::Borrowed(bytes)]).is_ok(),
            "{name} is rejected by the text system"
        );
    }
    for family in [FAMILY, MONO_FAMILY, EMOJI_FAMILY] {
        assert!(text_system.font_id(&font(family)).is_ok(), "{family} has no font");
    }
    let font_id = text_system
        .font_id(&font(EMOJI_FAMILY))
        .expect("the emoji family has a font");
    let emoji = "\u{1f44d}";
    let line = text_system.layout_line(
        emoji,
        Pixels::from(16.0_f32),
        &[FontRun {
            len: emoji.len(),
            font_id,
        }],
    );
    let glyphs: Vec<_> = line.runs.iter().flat_map(|run| run.glyphs.iter()).collect();
    assert!(!glyphs.is_empty(), "the thumbs up is shaped");
    assert!(
        glyphs.iter().all(|glyph| glyph.id.0 != 0),
        "the thumbs up has a glyph, not the missing one"
    );
}

fn the_code_font_is_an_installed_family_and_only_monospace_ones_are_offered() {
    let text_system = gpui_kit::platform::current_platform(true).text_system();
    let cx = TestAppContext::build_with_text_system(TestDispatcher::new(0), None, text_system);
    cx.update(|cx| {
        gpui_kit::init(cx);
        register_fonts(cx).expect("the bundled fonts load");
        set_mode(ThemeMode::Light, cx);
    });
    let families = cx.update(|cx| monospace_families(cx));
    let families = cx.foreground_executor().block_test(families);
    assert!(
        families.iter().any(|family| family.as_ref() == MONO_FAMILY),
        "the bundled monospace family is offered: {families:?}"
    );
    for proportional in [FAMILY, EMOJI_FAMILY] {
        assert!(
            !families.iter().any(|family| family.as_ref() == proportional),
            "{proportional} is not offered: {families:?}"
        );
    }
    cx.update(|cx| {
        assert_eq!(code_font(cx).as_ref(), MONO_FAMILY, "the bundled family by default");
        set_code_font(FAMILY, cx);
        assert_eq!(code_font(cx).as_ref(), FAMILY, "an installed family is taken");
        assert_eq!(cx.theme().mono_font_family.as_ref(), FAMILY, "and drawn");
        set_mode(ThemeMode::Dark, cx);
        assert_eq!(cx.theme().mono_font_family.as_ref(), FAMILY, "a theme change keeps it");
        set_code_font("A family no machine has", cx);
        assert_eq!(code_font(cx).as_ref(), MONO_FAMILY, "a missing family is not used");
        assert_eq!(cx.theme().mono_font_family.as_ref(), MONO_FAMILY);
    });
}
