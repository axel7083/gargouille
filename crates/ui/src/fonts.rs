//! The fonts bundled with Gargouille, so that no system font changes how it looks.

use std::borrow::Cow;

use gpui_kit::App;
use gpui_kit::component::theme::{Theme, ThemeMode};

/// The family of the UI font: [Inter](https://rsms.me/inter/), under the SIL Open Font License
/// (`assets/fonts/Inter-LICENSE.txt`).
pub const FAMILY: &str = "Inter";

const INTER_REGULAR: &[u8] = include_bytes!("../assets/fonts/Inter-Regular.ttf");

/// Registers the bundled fonts. Call once, before the first window.
///
/// # Errors
///
/// When the text system rejects a font file.
pub fn register(cx: &mut App) -> gpui_kit::Result<()> {
    cx.text_system().add_fonts(vec![Cow::Borrowed(INTER_REGULAR)])
}

/// Switches the theme to `mode`, keeping the bundled font (a theme change resets it).
pub fn set_theme_mode(mode: ThemeMode, cx: &mut App) {
    Theme::change(mode, None, cx);
    Theme::update(cx, |theme| theme.font_family = FAMILY.into());
}
