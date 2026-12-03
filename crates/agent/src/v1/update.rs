//! v1 updates as the model's: chunks keep their optional message id, `tool_call` and
//! `tool_call_update` are both upserts, a v1 `plan` gets a fixed id.

use agent_client_protocol::v1::schema as acp;
use gargouille_model::agent::{
    MessageChunk, MessageRole, Plan, PlanEntry, PlanPriority, PlanStatus, StopReason, ToolCall, ToolKind, ToolStatus,
    Update,
};

/// The id of the plan a v1 `plan` update sends: one per session, without an id. Sent only to a
/// client that did not advertise `plan`.
const LEGACY_PLAN_ID: &str = "plan";

/// A v1 session update; one this crate does not show yet is `Other`.
pub(super) fn update(update: acp::SessionUpdate) -> Update {
    match update {
        acp::SessionUpdate::UserMessageChunk(chunk) => message(MessageRole::User, chunk),
        acp::SessionUpdate::AgentMessageChunk(chunk) => message(MessageRole::Agent, chunk),
        acp::SessionUpdate::AgentThoughtChunk(chunk) => message(MessageRole::Thought, chunk),
        acp::SessionUpdate::ToolCall(call) => Update::ToolCall(ToolCall {
            id: call.tool_call_id.0.to_string(),
            title: Some(call.title),
            kind: Some(tool_kind(call.kind)),
            status: Some(tool_status(call.status)),
        }),
        acp::SessionUpdate::ToolCallUpdate(update) => Update::ToolCall(ToolCall {
            id: update.tool_call_id.0.to_string(),
            title: update.fields.title,
            kind: update.fields.kind.map(tool_kind),
            status: update.fields.status.map(tool_status),
        }),
        acp::SessionUpdate::Plan(plan) => Update::Plan {
            id: LEGACY_PLAN_ID.to_owned(),
            plan: Plan::Items(plan.entries.into_iter().map(plan_entry).collect()),
        },
        acp::SessionUpdate::PlanUpdate(update) => match update.plan {
            acp::PlanUpdateContent::Items(items) => Update::Plan {
                id: items.plan_id.0.to_string(),
                plan: Plan::Items(items.entries.into_iter().map(plan_entry).collect()),
            },
            acp::PlanUpdateContent::Markdown(markdown) => Update::Plan {
                id: markdown.plan_id.0.to_string(),
                plan: Plan::Markdown {
                    content: markdown.content,
                    path: markdown.path,
                },
            },
            // A kind of plan of a later version.
            _ => Update::Other,
        },
        acp::SessionUpdate::PlanRemoved(removed) => Update::PlanRemoved {
            id: removed.plan_id.0.to_string(),
        },
        _ => Update::Other,
    }
}

/// Why a v1 turn ended.
pub(super) fn stop_reason(reason: acp::StopReason) -> StopReason {
    match reason {
        acp::StopReason::Cancelled => StopReason::Cancelled,
        acp::StopReason::MaxTokens => StopReason::MaxTokens,
        acp::StopReason::MaxTurnRequests => StopReason::MaxTurnRequests,
        acp::StopReason::Refusal => StopReason::Refusal,
        // And reasons of a later version.
        _ => StopReason::EndTurn,
    }
}

/// A text chunk as a message; images, audio and resources are `Other`.
fn message(role: MessageRole, chunk: acp::ContentChunk) -> Update {
    match chunk.content {
        acp::ContentBlock::Text(text) => Update::Message(MessageChunk {
            role,
            id: chunk.message_id.map(|id| id.0.to_string()),
            text: text.text,
        }),
        _ => Update::Other,
    }
}

fn plan_entry(entry: acp::PlanEntry) -> PlanEntry {
    PlanEntry {
        content: entry.content,
        priority: match entry.priority {
            acp::PlanEntryPriority::High => PlanPriority::High,
            acp::PlanEntryPriority::Low => PlanPriority::Low,
            // And priorities of a later version.
            _ => PlanPriority::Medium,
        },
        status: match entry.status {
            acp::PlanEntryStatus::InProgress => PlanStatus::InProgress,
            acp::PlanEntryStatus::Completed => PlanStatus::Completed,
            // And statuses of a later version.
            _ => PlanStatus::Pending,
        },
    }
}

fn tool_kind(kind: acp::ToolKind) -> ToolKind {
    match kind {
        acp::ToolKind::Read => ToolKind::Read,
        acp::ToolKind::Edit => ToolKind::Edit,
        acp::ToolKind::Delete => ToolKind::Delete,
        acp::ToolKind::Move => ToolKind::Move,
        acp::ToolKind::Search => ToolKind::Search,
        acp::ToolKind::Execute => ToolKind::Execute,
        acp::ToolKind::Think => ToolKind::Think,
        acp::ToolKind::Fetch => ToolKind::Fetch,
        acp::ToolKind::SwitchMode => ToolKind::SwitchMode,
        // And kinds of a later version.
        _ => ToolKind::Other,
    }
}

fn tool_status(status: acp::ToolCallStatus) -> ToolStatus {
    match status {
        acp::ToolCallStatus::InProgress => ToolStatus::InProgress,
        acp::ToolCallStatus::Completed => ToolStatus::Completed,
        acp::ToolCallStatus::Failed => ToolStatus::Failed,
        // And statuses of a later version.
        _ => ToolStatus::Pending,
    }
}
