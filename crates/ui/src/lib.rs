//! Gargouille's components, on top of gpui-kit.
//!
//! Components are `RenderOnce` builders. They take their colours from the kit's theme roles and
//! their sizes from rem helpers: `px(…)` and raw colours are disallowed methods (`clippy.toml`).
//! Each one renders with an element id, an accessibility role and, where it has one, a label.

mod assets;
mod card;
mod empty_state;
pub mod fonts;
mod item;
mod list_row;
mod meta_label;
#[cfg(feature = "stories")]
pub mod stories;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use assets::Assets;
pub use card::Card;
pub use empty_state::EmptyState;
pub use item::{ItemIcon, StateBadge};
pub use list_row::{LIST_ROW_HEIGHT, ListRow};
pub use meta_label::MetaLabel;
