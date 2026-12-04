//! How a user finds their way: tabs, the sidebar, toolbars, panels.

mod frame;
mod grouped;
mod panel;
mod rail;
mod sidebar;
mod structure;
mod tabs;

pub use frame::{AppFrame, DocumentHead, SidePanel, SidePanelWidth};
pub use grouped::{GroupedList, ListGroup};
pub use panel::PanelHeader;
pub use rail::{Rail, RailItem};
pub use sidebar::{Sidebar, SidebarGroup, SidebarItem};
pub use structure::{Breadcrumb, Collapsible, Resizable, StatusBar, Toolbar};
pub use tabs::{Tab, TabBar, TabVariant};
