//! The theme: gpui-kit's, with the bundled fonts and the base font size of the tokens.

use std::borrow::Cow;

use gpui_kit::App;
use gpui_kit::component::theme::{Theme, ThemeMode};

use crate::tokens;

/// The family of the interface font: [Inter](https://rsms.me/inter/), under the SIL Open Font
/// License (`assets/fonts/Inter-LICENSE.txt`).
pub const FAMILY: &str = "Inter";

/// The family of the monospace font: [JetBrains Mono](https://www.jetbrains.com/lp/mono/), under
/// the SIL Open Font License (`assets/fonts/JetBrainsMono-LICENSE.txt`).
pub const MONO_FAMILY: &str = "JetBrains Mono";

/// Every bundled font file: the weights the type scale uses, so no system font changes how the
/// interface looks.
const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
];

/// Registers the bundled fonts. Call once, before the first window.
///
/// # Errors
///
/// When the text system rejects a font file.
pub fn register_fonts(cx: &mut App) -> gpui_kit::Result<()> {
    cx.text_system().add_fonts(FONTS.map(Cow::Borrowed).to_vec())
}

/// Switches the theme to `mode`, then sets what a theme change resets: the bundled fonts and the
/// base font size.
pub fn set_mode(mode: ThemeMode, cx: &mut App) {
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| {
        theme.font_family = FAMILY.into();
        theme.font_size = tokens::base_font_size();
        theme.mono_font_family = MONO_FAMILY.into();
        theme.mono_font_size = tokens::Typography::Mono.size().to_pixels(tokens::base_font_size());
    });
}
