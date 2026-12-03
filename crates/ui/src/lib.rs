//! Gargouille's components, on top of gpui-kit.
//!
//! Components are `RenderOnce` builders. They take their colours from the kit's theme roles and
//! their sizes from the [`tokens`]: raw pixels, rems and colours are disallowed methods
//! (`clippy.toml`), numbered size helpers are refused by `cargo xtask check-ui`. Each one renders
//! with an element id, an accessibility role and, where it has one, a label, and has stories
//! with reviewed images (docs/design.md).

mod assets;
mod card;
mod empty_state;
mod island;
mod item;
mod list_row;
mod meta_label;
#[cfg(feature = "stories")]
pub mod stories;
#[cfg(feature = "test-support")]
pub mod test_support;
pub mod theme;
pub mod tokens;

pub use assets::Assets;
pub use card::Card;
pub use empty_state::EmptyState;
pub use island::{ISLAND_GROUP, Island};
pub use item::{ItemIcon, StateBadge};
pub use list_row::ListRow;
pub use meta_label::MetaLabel;
