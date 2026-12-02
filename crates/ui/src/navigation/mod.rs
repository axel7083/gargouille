//! How a user finds their way: tabs, the sidebar, toolbars, panels.

mod sidebar;
mod structure;
mod tabs;

pub use sidebar::{Sidebar, SidebarGroup, SidebarItem};
pub use structure::{Breadcrumb, Collapsible, Resizable, StatusBar, Toolbar};
pub use tabs::{Tab, TabBar, TabVariant};
