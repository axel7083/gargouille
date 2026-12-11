//! What a user reads.

mod alert;
mod avatar;
mod badge;
mod change_counts;
mod description_list;
mod diff;
mod empty;
mod hint;
mod icon;
mod item;
mod label;
mod markdown;
mod progress;
mod separator;
mod skeleton;
mod spinner;
mod tag;

pub use alert::{Alert, AlertVariant};
pub use avatar::{Avatar, AvatarGroup};
pub use badge::Badge;
pub use change_counts::ChangeCounts;
pub use description_list::DescriptionList;
pub(crate) use diff::parse as parse_patch;
pub use diff::{Change, Diff, DiffStat, change, line_changes, patch_rows, unified_patch};
pub use empty::Empty;
pub use hint::Hint;
pub use icon::{Icon, IconSize, IconTone};
pub use item::{HoverAction, Item, ItemGroup, ItemSize, ItemVariant};
pub use label::Label;
pub use markdown::Markdown;
pub use progress::Progress;
pub use separator::Separator;
pub use skeleton::Skeleton;
pub use spinner::Spinner;
pub use tag::{Tag, TagVariant};
