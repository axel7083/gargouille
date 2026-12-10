//! The theme: gpui-kit's, in the colours of the Islands look, with the bundled fonts and the base
//! font size of the tokens.
//!
//! Islands: the window is a canvas, and every region (the list, an item, a dock) is an island on
//! it, rounded, without a border, a small gap apart. The colours are those of the Islands Dark and
//! Islands Light themes of [intellij-community](https://github.com/JetBrains/intellij-community)
//! (`platform/platform-resources/src/themes/islands`, Apache-2.0).

#![expect(
    clippy::disallowed_methods,
    reason = "the theme is the one place colours are written"
)]

use std::borrow::Cow;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::{App, Global, Hsla, rgb, rgba};

use crate::tokens::{self, Radius};

/// The family of the interface font: [Inter](https://rsms.me/inter/), under the SIL Open Font
/// License (`assets/fonts/Inter-LICENSE.txt`).
pub const FAMILY: &str = "Inter";

/// The family of the monospace font: [JetBrains Mono](https://www.jetbrains.com/lp/mono/), under
/// the SIL Open Font License (`assets/fonts/JetBrainsMono-LICENSE.txt`).
pub const MONO_FAMILY: &str = "JetBrains Mono";

/// The family of the emoji drawn by the interface (reactions): a subset of [Noto Color
/// Emoji](https://github.com/googlefonts/noto-emoji) 2.051 cut to the reactions the sources offer
/// and renamed, under the SIL Open Font License (`assets/fonts/NotoColorEmoji-LICENSE.txt`). Its
/// colour bitmaps draw the same everywhere, the golden images too. It maps `m` to an empty glyph:
/// gpui takes as a family only a font that has one.
///
/// On macOS, the interface font: Core Text refuses a font of colour bitmaps only (`CBDT`), and
/// draws every emoji the interface font lacks in the system's Apple Color Emoji.
#[cfg(not(target_os = "macos"))]
pub const EMOJI_FAMILY: &str = "Gargouille Emoji";

/// The family of the emoji drawn by the interface (reactions): on macOS, the interface font.
/// Core Text refuses the bundled emoji font, colour bitmaps only (`CBDT`), and draws every emoji
/// the interface font lacks in the system's Apple Color Emoji.
#[cfg(target_os = "macos")]
pub const EMOJI_FAMILY: &str = FAMILY;

/// A bundled font file: its name, for the log, and its bytes.
type Bundled = (&'static str, &'static [u8]);

/// Every bundled font file: the weights the type scale uses, so no system font changes how the
/// interface looks, and the emoji where the text system takes them.
const FONTS: &[Bundled] = &[
    ("Inter-Regular.ttf", include_bytes!("../assets/fonts/Inter-Regular.ttf")),
    ("Inter-Medium.ttf", include_bytes!("../assets/fonts/Inter-Medium.ttf")),
    (
        "Inter-SemiBold.ttf",
        include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    ),
    (
        "JetBrainsMono-Regular.ttf",
        include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    ),
    #[cfg(not(target_os = "macos"))]
    (
        "GargouilleEmoji.ttf",
        include_bytes!("../assets/fonts/GargouilleEmoji.ttf"),
    ),
];

/// Registers the bundled fonts. Call once, before the first window.
///
/// A font the text system rejects is skipped and logged, never the end of the app: its text
/// falls back to a system font.
///
/// # Errors
///
/// None today: kept so a font the app cannot do without may stop it one day.
pub fn register_fonts(cx: &mut App) -> gpui_kit::Result<()> {
    add_fonts(FONTS, |font| cx.text_system().add_fonts(vec![Cow::Borrowed(font)]));
    Ok(())
}

/// Adds each font of `fonts` on its own with `add`, so one rejected skips only itself; returns
/// how many were added.
fn add_fonts<E: std::fmt::Display>(fonts: &[Bundled], mut add: impl FnMut(&'static [u8]) -> Result<(), E>) -> usize {
    let mut added = 0;
    for &(name, bytes) in fonts {
        match add(bytes) {
            Ok(()) => added += 1,
            Err(error) => tracing::warn!("the bundled font {name} is skipped: {error}"),
        }
    }
    added
}

/// The surfaces of the Islands look that gpui-kit's theme has no role for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Surfaces {
    /// The window behind the islands; the status bar and the window's own toolbars sit on it.
    pub canvas: Hsla,
    /// An island: the list, an item, a dock.
    pub island: Hsla,
    /// Something set into an island: a code block, a quiet field.
    pub inline: Hsla,
    /// What an agent wrote: a brief, a draft.
    pub agent: Hsla,
    /// The border of what an agent wrote.
    pub agent_border: Hsla,
}

impl Global for Surfaces {}

/// The surfaces in use.
pub trait ActiveSurfaces {
    /// The surfaces of the current theme mode.
    fn surfaces(&self) -> Surfaces;
}

impl ActiveSurfaces for App {
    fn surfaces(&self) -> Surfaces {
        // Before `set_mode`, the surfaces of the theme's mode: like the density, never a panic.
        self.try_global::<Surfaces>()
            .copied()
            .unwrap_or_else(|| Surfaces::of(self.theme().mode.is_dark()))
    }
}

impl Surfaces {
    /// The surfaces of the dark or the light mode.
    fn of(dark: bool) -> Self {
        let pick = |dark_color: u32, light_color: u32| Hsla::from(rgb(if dark { dark_color } else { light_color }));
        Self {
            canvas: pick(0x26_28_2C, 0xE9_EA_EE),
            island: pick(0x19_1A_1C, 0xFF_FF_FF),
            inline: pick(0x21_23_26, 0xF7_F8_F9),
            agent: pick(0x26_1E_3C, 0xED_E8_FD),
            agent_border: pick(0x4A_38_7B, 0xA8_94_F6),
        }
    }
}

/// The colours of the theme by role, for what the app draws itself (a status line, a failure's
/// text): the components take theirs from the theme already.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colors {
    /// Behind everything: the window.
    pub background: Hsla,
    /// Text.
    pub foreground: Hsla,
    /// Text that says less: a count, a date, a hint.
    pub muted_foreground: Hsla,
    /// A line between parts.
    pub border: Hsla,
    /// The accent: what is chosen, what to do.
    pub primary: Hsla,
    /// Success: a check passed, something done.
    pub success: Hsla,
    /// Something to watch: a quota running low, a connection retrying.
    pub warning: Hsla,
    /// Something wrong: a failure, an error.
    pub danger: Hsla,
    /// A neutral notice.
    pub info: Hsla,
}

/// The colours in use.
pub trait ActiveColors {
    /// The colours of the current theme, by role.
    fn colors(&self) -> Colors;
}

impl ActiveColors for App {
    fn colors(&self) -> Colors {
        let theme = self.theme();
        Colors {
            background: theme.background,
            foreground: theme.foreground,
            muted_foreground: theme.muted_foreground,
            border: theme.border,
            primary: theme.primary,
            success: theme.success,
            warning: theme.warning,
            danger: theme.danger,
            info: theme.info,
        }
    }
}

/// Switches the theme to `mode`, in the Islands colours, then sets what a theme change resets: the
/// bundled fonts and the base font size.
pub fn set_mode(mode: ThemeMode, cx: &mut App) {
    Theme::change(mode, None, cx);
    let dark = mode.is_dark();
    let pick = |dark_color: u32, light_color: u32| Hsla::from(rgb(if dark { dark_color } else { light_color }));
    let pick_alpha = |dark_color: u32, light_color: u32| Hsla::from(rgba(if dark { dark_color } else { light_color }));
    let surfaces = Surfaces::of(dark);
    cx.set_global(surfaces);
    let base = tokens::base_font_size();
    Theme::update(cx, |theme| {
        theme.font_family = FAMILY.into();
        theme.font_size = base;
        theme.mono_font_family = MONO_FAMILY.into();
        theme.mono_font_size = tokens::Typography::Mono.size().to_pixels(base);
        theme.radius = Radius::Md.pixels();
        theme.radius_lg = Radius::Lg.pixels();
        theme.shadow = true;

        let accent = Hsla::from(rgb(0x38_71_E1));
        let c = &mut theme.colors;
        c.background = surfaces.island;
        c.foreground = pick(0xD1_D3_D9, 0x00_00_00);
        c.muted = surfaces.inline;
        c.muted_foreground = pick(0x9F_A2_A8, 0x5F_62_69);
        c.border = pick(0x2F_31_35, 0xE4_E5_E9);
        c.input = pick(0x40_43_4A, 0xD1_D3_D9);
        c.ring = accent;
        c.primary = accent;
        c.primary_hover = pick(0x4A_80_EB, 0x4A_80_EB);
        c.primary_active = pick(0x2E_63_CC, 0x2E_63_CC);
        c.primary_foreground = pick(0xFF_FF_FF, 0xFF_FF_FF);
        c.button_primary = accent;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_primary_foreground = c.primary_foreground;
        c.link = pick(0x71_A1_FE, 0x2F_5E_B9);
        c.link_hover = c.link;
        c.selection = pick(0x2A_43_71, 0xD0_DF_FE);
        c.accent = pick_alpha(0xFF_FF_FF_17, 0x00_00_00_12);
        c.list = surfaces.island;
        c.list_hover = pick_alpha(0xFF_FF_FF_10, 0x00_00_00_08);
        c.list_active = pick(0x2A_43_71, 0xD0_DF_FE);
        c.list_active_border = c.list_active;
        c.secondary = surfaces.inline;
        c.secondary_hover = pick_alpha(0xFF_FF_FF_17, 0x00_00_00_12);
        c.secondary_active = pick_alpha(0xFF_FF_FF_29, 0x00_00_00_20);
        c.popover = pick(0x26_28_2C, 0xFF_FF_FF);
        c.title_bar = surfaces.canvas;
        c.title_bar_border = surfaces.canvas;
        c.tab_bar = surfaces.island;
        c.tab = surfaces.island;
        // Neutral: a tinted tab read as a second selection, competing with the list's.
        c.tab_active = surfaces.inline;
        c.tab_foreground = c.muted_foreground;
        c.tab_active_foreground = c.foreground;
        c.sidebar = surfaces.island;
        c.sidebar_border = surfaces.island;
        c.sidebar_foreground = c.foreground;
        c.sidebar_accent = c.list_active;
        c.sidebar_accent_foreground = c.foreground;
        c.success = pick(0x6D_B0_83, 0x33_85_55);
        c.warning = pick(0xD5_96_37, 0xA5_69_06);
        c.danger = pick(0xF5_7E_84, 0xC5_4E_58);
        c.info = c.link;
        // Text on a status colour: the dark mode's are light, white or the colour itself does not read.
        let on_status = pick(0x19_1A_1C, 0xFF_FF_FF);
        c.danger_foreground = on_status;
        c.success_foreground = on_status;
        c.warning_foreground = on_status;
        c.info_foreground = on_status;
        c.blue = accent;
        c.scrollbar_thumb = pick_alpha(0xFF_FF_FF_29, 0x00_00_00_29);
        c.scrollbar_thumb_hover = pick_alpha(0xFF_FF_FF_47, 0x00_00_00_47);
        c.skeleton = surfaces.inline;
    });
}

/// The colour of `source`'s mark in the current theme mode.
#[must_use]
pub fn source_color(source: &gargouille_model::SourceIdentity, cx: &App) -> Hsla {
    use gpui_kit::component::ActiveTheme as _;
    let value = if cx.theme().mode.is_dark() {
        source.color_dark
    } else {
        source.color_light
    };
    Hsla::from(rgb(value))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui_kit::{FontRun, PlatformTextSystem, font, px};

    use super::*;

    fn text_system() -> Arc<dyn PlatformTextSystem> {
        gpui_kit::platform::current_platform(true).text_system()
    }

    #[test]
    fn every_bundled_font_loads_on_this_platforms_text_system() {
        let text_system = text_system();
        for &(name, bytes) in FONTS {
            assert!(
                text_system.add_fonts(vec![Cow::Borrowed(bytes)]).is_ok(),
                "{name} is rejected by the text system"
            );
        }
        for family in [FAMILY, MONO_FAMILY, EMOJI_FAMILY] {
            assert!(text_system.font_id(&font(family)).is_ok(), "{family} has no font");
        }
    }

    #[test]
    fn the_emoji_family_draws_a_reaction() {
        let text_system = text_system();
        assert_eq!(
            add_fonts(FONTS, |bytes| text_system.add_fonts(vec![Cow::Borrowed(bytes)])),
            FONTS.len()
        );
        let font_id = text_system
            .font_id(&font(EMOJI_FAMILY))
            .expect("the emoji family has a font");
        let emoji = "\u{1f44d}";
        let line = text_system.layout_line(
            emoji,
            px(16.),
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

    #[test]
    fn a_rejected_font_is_skipped_and_the_others_still_added() {
        let fonts: &[Bundled] = &[("broken.ttf", b"not a font"), FONTS[0]];
        let text_system = text_system();
        let added = add_fonts(fonts, |bytes| {
            if bytes == b"not a font" {
                return Err("Could not load an embedded font.".to_owned());
            }
            text_system
                .add_fonts(vec![Cow::Borrowed(bytes)])
                .map_err(|error| error.to_string())
        });
        assert_eq!(added, 1);
        assert!(
            text_system.font_id(&font(FAMILY)).is_ok(),
            "the interface font is still added"
        );
    }
}
