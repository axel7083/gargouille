//! What floats over the window: menus, popovers, dialogs, sheets, notifications.

mod command_palette;
mod hover;
mod image_preview;
mod info_tip;
mod layer;
mod menu;
mod placement;
mod suggestions;
mod tip;

pub use command_palette::{CommandPalette, FocusCommandPalette};
pub use hover::HoverCard;
pub use image_preview::{ImagePreview, ImagePreviewLabels, PreviewImage, open_image_preview};
pub use info_tip::InfoTip;
pub use layer::{
    AlertDialog, Dialog, Notification, Popover, PopoverDismiss, PopoverSide, Sheet, close_dialog, close_sheet,
    open_alert_dialog, open_dialog, open_panes_dialog, open_settings_dialog, open_sheet, push_notification,
};
pub use menu::{ContextMenu, DropdownMenu, Menu, MenuItem};
pub(crate) use menu::{MenuBuilder, OpenMenus, a_menu_is_open, menu_state, opens_menu};
pub(crate) use placement::larger_side;
pub use suggestions::{Suggestion, SuggestionList};
pub(crate) use tip::{Drawn, Escape, Tip};
