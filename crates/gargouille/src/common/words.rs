//! What the UI says.

use gpui_kit::SharedString;

/// A UI string from `locales/ui.yml`.
pub(crate) fn text(key: &str) -> SharedString {
    rust_i18n::t!(key).into_owned().into()
}
