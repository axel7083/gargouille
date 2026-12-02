//! Gargouille's own components: items, what happens to them, workspaces. Built from the
//! catalogue only.

mod agent;
mod facts;
mod icon;
mod row;
mod source;
mod workspace;

pub use agent::{AgentState, AgentStatus, Author, Brief, Composer, ContextChip, Message};
pub use facts::{CheckRow, CheckState, Comment, LabelTag, RelativeTime, TimelineEvent};
pub use icon::{ItemIcon, StateTag};
pub use row::ItemRow;
pub use source::{Source, SourceMark};
pub use workspace::WorkspaceSwitcher;
