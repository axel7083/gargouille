//! Every bundled font loads on this platform's own text system (Core Text, DirectWrite,
//! cosmic-text), and the emoji family draws a reaction (on macOS, through Core Text's cascade to
//! Apple Color Emoji).
//!
//! Its own `main`, not libtest's: macOS builds its platform only on the main thread, where libtest
//! runs no test. It answers a runner's listing (`--list`, as nextest asks) with its one test.

use std::borrow::Cow;

use gargouille_ui::theme::{EMOJI_FAMILY, FAMILY, FONTS, MONO_FAMILY};
use gpui_kit::{FontRun, Pixels, font};

/// The one test of this file, as runners name it.
const NAME: &str = "bundled_fonts_load_and_the_emoji_family_draws_a_reaction";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|arg| arg == name);
    if flag("--list") {
        if !flag("--ignored") {
            println!("{NAME}: test");
        }
        return;
    }
    // A filter naming another test runs nothing.
    let exact = flag("--exact");
    let filters: Vec<&String> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
    if !filters.is_empty()
        && !filters.iter().any(|filter| {
            if exact {
                *filter == NAME
            } else {
                NAME.contains(filter.as_str())
            }
        })
    {
        println!("running 0 tests");
        return;
    }
    println!("running 1 test");
    bundled_fonts_load_and_the_emoji_family_draws_a_reaction();
    println!("test {NAME} ... ok");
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
