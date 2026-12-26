//! What floats over the window: menus, popovers, dialogs, sheets, notifications.

mod command_palette;
mod dialog_stack;
mod hover;
mod image_preview;
mod info_tip;
mod large_dialog;
mod layer;
mod menu;
mod placement;
mod suggestions;
mod tip;

pub use command_palette::{CommandPalette, FocusCommandPalette};
pub use dialog_stack::{DialogHandle, close_dialog, escape_first, has_open_dialog};
pub use hover::HoverCard;
pub use image_preview::{ImagePreview, ImagePreviewLabels, PreviewImage, open_image_preview};
pub use info_tip::InfoTip;
pub use large_dialog::{LargeDialog, open_large_dialog};
pub use layer::{
    AlertDialog, Dialog, Notification, Popover, PopoverDismiss, PopoverSide, Sheet, close_sheet, open_alert_dialog,
    open_dialog, open_sheet, push_notification,
};
pub use menu::{ContextMenu, DropdownMenu, Menu, MenuItem};
pub(crate) use menu::{MenuBuilder, OpenMenus, a_menu_is_open, menu_state, opens_menu};
pub(crate) use placement::larger_side;
pub use suggestions::{Suggestion, SuggestionList};
pub(crate) use tip::{Drawn, Escape, Tip};
