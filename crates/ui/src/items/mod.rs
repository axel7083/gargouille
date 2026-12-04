//! Gargouille's own components: items, what happens to them, workspaces. Built from the
//! catalogue only.

mod agent;
mod composer;
mod facts;
mod icon;
mod linked;
mod reference;
mod row;
mod session;
mod settings;
mod source;
mod trace;
mod turn;
mod workspace;

pub use agent::{AgentState, AgentStatus, Author, Brief, ContextChip, Conversation, Message};
pub use composer::{Composer, ComposerEvent, ComposerState, ComposerStatus, Prompt};
pub use facts::{CheckRow, CheckState, Comment, LabelTag, RelativeTime, Segment, TimelineEvent};
pub use icon::{ItemIcon, StateTag};
pub use linked::{ItemMark, LinkedItem};
pub use reference::{ItemCard, ItemRef};
pub use row::ItemRow;
pub use session::SessionRow;
pub use settings::{ConfigPicker, ContextUsage};
pub use source::SourceMark;
pub use trace::{LineStatus, Marker, Questionnaire, Trace, TraceLine};
pub use turn::{Confirmation, DiffStat, Plan, tool_icon};
pub use workspace::WorkspaceSwitcher;
