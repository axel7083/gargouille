//! Gargouille's own components: items, what happens to them, workspaces. Built from the
//! catalogue only.

mod agent;
mod facts;
mod icon;
mod linked;
mod reference;
mod row;
mod session;
mod source;
mod trace;
mod workspace;

pub use agent::{AgentState, AgentStatus, Author, Brief, Composer, ContextChip, Message};
pub use facts::{CheckRow, CheckState, Comment, LabelTag, RelativeTime, Segment, TimelineEvent};
pub use icon::{ItemIcon, StateTag};
pub use linked::{ItemMark, LinkedItem};
pub use reference::{ItemCard, ItemRef};
pub use row::ItemRow;
pub use session::SessionRow;
pub use source::SourceMark;
pub use trace::{Marker, Questionnaire, StepState, Trace, TraceStep};
pub use workspace::WorkspaceSwitcher;
