//! Gargouille's components, on top of gpui-kit.
//!
//! Components are `RenderOnce` builders. They take their colours from the kit's theme roles and
//! their sizes from rem helpers: `px(…)` and raw colours are disallowed methods (`clippy.toml`).
//! Each one renders with an element id, an accessibility role and, where it has one, a label.

mod card;
pub mod fonts;
mod meta_label;
#[cfg(feature = "stories")]
pub mod stories;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use card::Card;
pub use meta_label::MetaLabel;
