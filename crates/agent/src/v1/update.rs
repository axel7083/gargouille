//! v1 updates as the model's: chunks keep their optional message id, `tool_call` and
//! `tool_call_update` are both upserts, a v1 `plan` gets a fixed id. Config options of a type this
//! version does not know are dropped (the SDK skips them); a category, a notice's severity or a
//! compaction's status it does not know is kept as sent. `current_mode_update` is `Other`: modes
//! are not used.

use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v1::schema as acp;
use gargouille_model::agent::{
    Command, CompactionStatus, ConfigCategory, ConfigChoice, ConfigChoices, ConfigGroup, ConfigKind, ConfigOption,
    Cost, Location, MessageChunk, MessageRole, NoticeSeverity, Patch, Plan, PlanEntry, PlanPriority, PlanStatus,
    StopReason, SummaryContent, ToolCall, ToolContent, ToolKind, ToolStatus, Update,
};
use serde_json::Value as Json;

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
            content: Some(call.content.into_iter().map(tool_content).collect()),
            locations: Some(call.locations.into_iter().map(location).collect()),
            raw_input: call.raw_input.as_ref().map(Json::to_string),
        }),
        acp::SessionUpdate::ToolCallUpdate(update) => Update::ToolCall(tool_call_update(update)),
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
        acp::SessionUpdate::ConfigOptionUpdate(update) => Update::ConfigOptions(config_options(update.config_options)),
        acp::SessionUpdate::AvailableCommandsUpdate(update) => {
            Update::Commands(update.available_commands.into_iter().map(command).collect())
        }
        acp::SessionUpdate::UsageUpdate(usage) => Update::Usage {
            used: usage.used,
            size: usage.size,
            cost: usage.cost.map(|cost| Cost {
                amount: cost.amount,
                currency: cost.currency,
            }),
        },
        acp::SessionUpdate::Notice(notice) => Update::Notice {
            severity: match notice.severity {
                acp::NoticeSeverity::Info => NoticeSeverity::Info,
                acp::NoticeSeverity::Warning => NoticeSeverity::Warning,
                acp::NoticeSeverity::Error => NoticeSeverity::Error,
                acp::NoticeSeverity::Other(other) => NoticeSeverity::Other(other),
                // A variant of a later SDK: its name, as on the wire.
                other => NoticeSeverity::Other(wire_name(serde_json::to_value(&other))),
            },
            title: notice.title,
            description: notice.description,
        },
        acp::SessionUpdate::CompactionUpdate(update) => Update::Compaction {
            id: update.compaction_id.0.to_string(),
            status: match update.status {
                acp::CompactionStatus::InProgress => CompactionStatus::InProgress,
                acp::CompactionStatus::Completed => CompactionStatus::Completed,
                acp::CompactionStatus::Failed => CompactionStatus::Failed,
                acp::CompactionStatus::Cancelled => CompactionStatus::Cancelled,
                acp::CompactionStatus::Other(other) => CompactionStatus::Other(other),
                other => CompactionStatus::Other(wire_name(serde_json::to_value(&other))),
            },
            // `[]` clears it too.
            summary: match patch(update.summary) {
                Patch::Set(summary) if summary.is_empty() => Patch::Cleared,
                summary => map_patch(summary, |summary| summary.into_iter().map(summary_content).collect()),
            },
            error: patch(update.error),
        },
        acp::SessionUpdate::CompactionSummaryChunk(chunk) => Update::CompactionSummary {
            id: chunk.compaction_id.0.to_string(),
            content: summary_content(chunk.content),
        },
        acp::SessionUpdate::SessionInfoUpdate(info) => Update::SessionInfo {
            title: patch(info.title),
            updated_at: patch(info.updated_at),
        },
        // Modes are not used: config options are.
        _ => Update::Other,
    }
}

/// Config options as the model's, in the agent's order.
pub(super) fn config_options(options: Vec<acp::SessionConfigOption>) -> Vec<ConfigOption> {
    options.into_iter().filter_map(config_option).collect()
}

/// A config option; `None` for a type of a later version.
fn config_option(option: acp::SessionConfigOption) -> Option<ConfigOption> {
    let kind = match option.kind {
        acp::SessionConfigKind::Select(select) => ConfigKind::Select {
            current: select.current_value.0.to_string(),
            options: match select.options {
                acp::SessionConfigSelectOptions::Ungrouped(choices) => {
                    ConfigChoices::Flat(choices.into_iter().map(config_choice).collect())
                }
                acp::SessionConfigSelectOptions::Grouped(groups) => ConfigChoices::Grouped(
                    groups
                        .into_iter()
                        .map(|group| ConfigGroup {
                            id: group.group.0.to_string(),
                            name: group.name,
                            options: group.options.into_iter().map(config_choice).collect(),
                        })
                        .collect(),
                ),
                _ => return None,
            },
        },
        acp::SessionConfigKind::Boolean(boolean) => ConfigKind::Boolean {
            current: boolean.current_value,
        },
        _ => return None,
    };
    Some(ConfigOption {
        id: option.id.0.to_string(),
        name: option.name,
        description: option.description,
        category: option.category.map(config_category),
        kind,
    })
}

fn config_category(category: acp::SessionConfigOptionCategory) -> ConfigCategory {
    let name = match category {
        acp::SessionConfigOptionCategory::Mode => return ConfigCategory::Mode,
        acp::SessionConfigOptionCategory::Model => return ConfigCategory::Model,
        acp::SessionConfigOptionCategory::ModelConfig => return ConfigCategory::ModelConfig,
        acp::SessionConfigOptionCategory::ThoughtLevel => return ConfigCategory::ThoughtLevel,
        acp::SessionConfigOptionCategory::Other(other) => other,
        other => wire_name(serde_json::to_value(&other)),
    };
    // By name: `Other("speed")` in this SDK, a variant of its own in a later one.
    if name == "speed" {
        ConfigCategory::Speed
    } else {
        ConfigCategory::Other(name)
    }
}

fn config_choice(choice: acp::SessionConfigSelectOption) -> ConfigChoice {
    ConfigChoice {
        value: choice.value.0.to_string(),
        name: choice.name,
        description: choice.description,
    }
}

fn command(command: acp::AvailableCommand) -> Command {
    Command {
        name: command.name,
        description: command.description,
        input_hint: command.input.and_then(|input| match input {
            acp::AvailableCommandInput::Unstructured(input) => Some(input.hint),
            // An input of a later version: no hint.
            _ => None,
        }),
    }
}

fn summary_content(content: acp::ContentBlock) -> SummaryContent {
    match content {
        acp::ContentBlock::Text(text) => SummaryContent::Text(text.text),
        _ => SummaryContent::Other,
    }
}

fn patch<T>(field: MaybeUndefined<T>) -> Patch<T> {
    match field {
        MaybeUndefined::Undefined => Patch::Unchanged,
        MaybeUndefined::Null => Patch::Cleared,
        MaybeUndefined::Value(value) => Patch::Set(value),
    }
}

fn map_patch<T, U>(field: Patch<T>, map: impl FnOnce(T) -> U) -> Patch<U> {
    match field {
        Patch::Unchanged => Patch::Unchanged,
        Patch::Cleared => Patch::Cleared,
        Patch::Set(value) => Patch::Set(map(value)),
    }
}

/// An enum's value as on the wire (`serde_json::to_value`): its string.
fn wire_name(value: serde_json::Result<Json>) -> String {
    match value {
        Ok(Json::String(name)) => name,
        _ => String::new(),
    }
}

/// A v1 tool call patch: a field absent is `None`.
pub(super) fn tool_call_update(update: acp::ToolCallUpdate) -> ToolCall {
    ToolCall {
        id: update.tool_call_id.0.to_string(),
        title: update.fields.title,
        kind: update.fields.kind.map(tool_kind),
        status: update.fields.status.map(tool_status),
        content: update
            .fields
            .content
            .map(|content| content.into_iter().map(tool_content).collect()),
        locations: update
            .fields
            .locations
            .map(|locations| locations.into_iter().map(location).collect()),
        raw_input: update.fields.raw_input.as_ref().map(Json::to_string),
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

/// Text and diffs; images, resources, terminals and sessions are `Other`.
fn tool_content(content: acp::ToolCallContent) -> ToolContent {
    match content {
        acp::ToolCallContent::Content(acp::Content {
            content: acp::ContentBlock::Text(text),
            ..
        }) => ToolContent::Text(text.text),
        acp::ToolCallContent::Diff(diff) => ToolContent::Diff {
            path: diff.path,
            old_text: diff.old_text,
            new_text: diff.new_text,
        },
        _ => ToolContent::Other,
    }
}

fn location(location: acp::ToolCallLocation) -> Location {
    Location {
        path: location.path,
        line: location.line,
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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_tool_calls_raw_input_is_kept_as_compact_json() {
        let input = json!({ "command": "cargo test --workspace", "timeout": 60 });
        let call = acp::ToolCall::new("call-1", "Run the tests")
            .kind(acp::ToolKind::Execute)
            .raw_input(input.clone());
        let Update::ToolCall(call) = update(acp::SessionUpdate::ToolCall(call)) else {
            panic!("not a tool call");
        };
        assert_eq!(
            call.raw_input.as_deref(),
            Some(r#"{"command":"cargo test --workspace","timeout":60}"#)
        );

        // A patch: absent is unchanged.
        let patch = |fields| {
            update(acp::SessionUpdate::ToolCallUpdate(acp::ToolCallUpdate::new(
                "call-1", fields,
            )))
        };
        let Update::ToolCall(patched) = patch(acp::ToolCallUpdateFields::new().raw_input(json!(["ls", "-la"]))) else {
            panic!("not a tool call");
        };
        assert_eq!(patched.raw_input.as_deref(), Some(r#"["ls","-la"]"#));
        let Update::ToolCall(unchanged) =
            patch(acp::ToolCallUpdateFields::new().status(acp::ToolCallStatus::Completed))
        else {
            panic!("not a tool call");
        };
        assert_eq!(unchanged.raw_input, None);
    }

    #[test]
    fn speed_is_a_category_whichever_variant_the_sdk_reads_it_as() {
        // `Speed` with `unstable_speed_config_category`, as the tests build the SDK: a later SDK.
        let read: acp::SessionConfigOptionCategory = serde_json::from_value(json!("speed")).unwrap();
        assert!(!matches!(read, acp::SessionConfigOptionCategory::Other(_)), "{read:?}");
        assert_eq!(config_category(read), ConfigCategory::Speed);
        // This SDK.
        assert_eq!(
            config_category(acp::SessionConfigOptionCategory::Other("speed".into())),
            ConfigCategory::Speed
        );
    }

    fn from_wire(update: Json) -> Update {
        super::update(serde_json::from_value(update).unwrap())
    }

    #[test]
    fn a_category_of_its_own_is_kept_and_a_mode_update_is_not_used() {
        let Update::ConfigOptions(options) = from_wire(json!({
            "sessionUpdate": "config_option_update",
            "configOptions": [
                { "id": "a", "name": "A", "type": "boolean", "currentValue": true, "category": "_mine" },
                { "id": "b", "name": "B", "type": "boolean", "currentValue": false, "category": "speed" },
                { "id": "c", "name": "C", "type": "boolean", "currentValue": false },
            ],
        })) else {
            panic!("not config options");
        };
        let categories: Vec<_> = options.into_iter().map(|option| option.category).collect();
        assert_eq!(
            categories,
            [
                Some(ConfigCategory::Other("_mine".into())),
                Some(ConfigCategory::Speed),
                None
            ]
        );

        assert_eq!(
            from_wire(json!({ "sessionUpdate": "current_mode_update", "currentModeId": "code" })),
            Update::Other
        );
    }
}
