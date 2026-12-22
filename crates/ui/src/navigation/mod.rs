//! How a user finds their way: tabs, the sidebar, toolbars, panels.

mod choosing;
mod frame;
mod grouped;
mod list_box;
mod panel;
mod rail;
mod selection_bar;
mod sidebar;
mod structure;
mod tabs;
mod title_bar;
mod view_switch;

pub use choosing::{Choice, ChosenChange, OptionFocus};
pub use frame::{AppFrame, Document, DocumentHead, SidePanel, SidePanelWidth};
pub use grouped::{GroupedList, ListGroup};
pub use list_box::{ListBox, ListOption, ListScroll};
pub(crate) use list_box::{offered_menu_keys, rows_scrollbar, target};
pub use panel::PanelHeader;
pub use rail::{Rail, RailItem};
pub use selection_bar::SelectionBar;
pub use sidebar::{Sidebar, SidebarGroup, SidebarItem};
pub use structure::{Breadcrumb, Collapsible, Resizable, StatusBar, Toolbar};
pub use tabs::{Tab, TabBar, TabVariant};
pub use title_bar::{TitleBar, TitleBarMode, WindowControlLabels};
pub use view_switch::ViewSwitch;
