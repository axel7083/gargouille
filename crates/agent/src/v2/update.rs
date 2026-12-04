//! v2 updates as the model's. Messages: chunks append, whole-message updates (`user_message`,
//! `agent_message`, `agent_thought`) replace (omitted content leaves the message, `null` or `[]`
//! clears it). Tool calls: `tool_call_update` creates and patches (`null` is as absent: the model
//! has no clear for a tool call's field), `tool_call_content_chunk` appends; diffs are the v2
//! shape (`changes`, `patch`). `state_update` is the session's state, the agent's word for it.
//! Config options of a type this version does not know are dropped; a category, a notice's
//! severity or a compaction's status it does not know is kept as sent. A sub-agent's
//! announcement and messages between sessions are patches, as on the wire.
//!
//! Background work: a state's `background` list is told before the state
//! ([`Update::Background`]), as a snapshot; a sub-agent's state mirrored by its parent, with its
//! list, tells the child's list after the announcement. A list the SDK cannot read is not
//! reported (never a list made empty). `terminal_update` and `terminal_output_chunk` are the
//! agent's terminals, their bytes decoded chunk by chunk (each chunk is its own base64); a tool
//! call's terminal content is a reference to one. `capabilities` of a tool call or a terminal
//! are replaced whole (`null`: nothing allowed).

use agent_client_protocol::schema::MaybeUndefined;
use agent_client_protocol::v2::schema as acp;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use gargouille_model::agent::{
    BackgroundWork, Command, CompactionStatus, ConfigCategory, ConfigChoice, ConfigChoices, ConfigGroup, ConfigKind,
    ConfigOption, Cost, Data, DiffPatch, Event, ExitStatus, FileChange, FileOperation, Location, MAX_BACKGROUND,
    MessageChunk, MessageRole, NoticeSeverity, Patch, Plan, PlanEntry, PlanPriority, PlanStatus, SessionContent,
    SessionId, SessionMessage, SessionState, StopReason, SubagentCapabilities, SubagentState, SubagentStop,
    SubagentUpdate, SummaryContent, TerminalCapabilities, TerminalSize, TerminalUpdate, ToolCall, ToolCapabilities,
    ToolContent, ToolKind, ToolStatus, TurnError, Update,
};
use serde_json::Value as Json;

/// A v2 session update of `session` as the model's events: one, but for a state, told with its
/// background list before it, and a sub-agent's state mirrored with its list, the child's list
/// told after the announcement.
pub(super) fn events(session: &SessionId, update: acp::SessionUpdate) -> Vec<Event> {
    let on = |session: &SessionId, update| Event {
        session: Some(session.clone()),
        update,
    };
    match update {
        acp::SessionUpdate::StateUpdate(state) => vec![
            on(session, Update::Background(state_background(&state))),
            on(session, Update::State(session_state(state))),
        ],
        acp::SessionUpdate::SubagentUpdate(update) => {
            // Only a list given: a mirror leaving it out says nothing of the child's own.
            let listed = match &update.state {
                MaybeUndefined::Value(state) => state_background(state),
                _ => None,
            };
            let child = session_id(&update.session_id);
            let mut events = vec![on(session, Update::Subagent(subagent(update)))];
            if let Some(listed) = listed {
                events.push(on(&child, Update::Background(Some(listed))));
            }
            events
        }
        update => vec![on(session, self::update(update))],
    }
}

/// A state's background list: `None` when not reported (or unreadable).
fn state_background(state: &acp::StateUpdate) -> Option<Vec<BackgroundWork>> {
    let listed = match state {
        acp::StateUpdate::Other(other) => {
            // A state of a later version: its list, when it has one this version reads.
            let listed = other.fields.get("background")?;
            serde_json::from_value::<Vec<acp::BackgroundWork>>(listed.clone()).ok()?
        }
        state => state.background()?.to_vec(),
    };
    if listed.len() > MAX_BACKGROUND {
        tracing::warn!(
            "the agent lists {} pieces of background work: only {MAX_BACKGROUND} are kept",
            listed.len()
        );
    }
    Some(listed.into_iter().take(MAX_BACKGROUND).map(background_work).collect())
}

fn background_work(work: acp::BackgroundWork) -> BackgroundWork {
    match work {
        acp::BackgroundWork::Terminal(terminal) => BackgroundWork::Terminal(terminal.terminal_id.0.to_string()),
        acp::BackgroundWork::ToolCall(call) => BackgroundWork::ToolCall(call.tool_call_id.0.to_string()),
        acp::BackgroundWork::Subagent(child) => BackgroundWork::Subagent(session_id(&child.session_id)),
        other => {
            let raw = serde_json::to_value(&other).unwrap_or_default();
            BackgroundWork::Other {
                kind: raw.get("type").and_then(Json::as_str).unwrap_or_default().to_owned(),
                raw: raw.to_string(),
            }
        }
    }
}

/// Bytes sent as base64; `None` (and logged) when they are not.
fn decoded(data: &str, what: &str) -> Option<Data> {
    match STANDARD.decode(data) {
        Ok(bytes) => Some(bytes.into()),
        Err(error) => {
            tracing::warn!("{what} is not base64: {error}");
            None
        }
    }
}

/// A terminal created or patched.
fn terminal(update: acp::TerminalUpdate) -> TerminalUpdate {
    let id = update.terminal_id.0.to_string();
    TerminalUpdate {
        command: patch(update.command),
        cwd: map_patch(patch(update.cwd), acp::AbsolutePath::into_inner),
        size: map_patch(patch(update.size), |size| TerminalSize {
            cols: size.cols.get(),
            rows: size.rows.get(),
        }),
        // Output that is not base64 is not applied: what was kept stays.
        output: match patch(update.output) {
            Patch::Set(output) => decoded(&output.data, "a terminal's output").map_or(Patch::Unchanged, Patch::Set),
            Patch::Cleared => Patch::Cleared,
            Patch::Unchanged => Patch::Unchanged,
        },
        exit: map_patch(patch(update.exit_status), |exit| ExitStatus {
            code: exit.exit_code,
            signal: exit.signal,
        }),
        capabilities: map_patch(patch(update.capabilities), |capabilities| TerminalCapabilities {
            cancel: capabilities.cancel.is_some(),
        }),
        id,
    }
}

/// A v2 session update; one this crate does not show yet is `Other`.
pub(super) fn update(update: acp::SessionUpdate) -> Update {
    match update {
        acp::SessionUpdate::UserMessageChunk(chunk) => chunk_of(MessageRole::User, chunk),
        acp::SessionUpdate::AgentMessageChunk(chunk) => chunk_of(MessageRole::Agent, chunk),
        acp::SessionUpdate::AgentThoughtChunk(chunk) => chunk_of(MessageRole::Thought, chunk),
        acp::SessionUpdate::UserMessage(message) => whole(MessageRole::User, &message.message_id, message.content),
        acp::SessionUpdate::AgentMessage(message) => whole(MessageRole::Agent, &message.message_id, message.content),
        acp::SessionUpdate::AgentThought(message) => whole(MessageRole::Thought, &message.message_id, message.content),
        acp::SessionUpdate::StateUpdate(state) => Update::State(session_state(state)),
        acp::SessionUpdate::ToolCallUpdate(call) => Update::ToolCall(tool_call(call)),
        acp::SessionUpdate::ToolCallContentChunk(chunk) => Update::ToolCall(ToolCall {
            id: chunk.tool_call_id.0.to_string(),
            appended: vec![tool_content(chunk.content)],
            ..ToolCall::default()
        }),
        acp::SessionUpdate::PlanUpdate(update) => match update.plan {
            acp::PlanUpdateContent::Items(items) => Update::Plan {
                id: items.plan_id.0.to_string(),
                plan: Plan::Items(items.entries.into_iter().map(plan_entry).collect()),
            },
            acp::PlanUpdateContent::Markdown(markdown) => Update::Plan {
                id: markdown.plan_id.0.to_string(),
                plan: Plan::Markdown {
                    content: markdown.content,
                    path: markdown.path.map(acp::AbsolutePath::into_inner),
                },
            },
            // A kind of plan of a later version.
            _ => Update::Other,
        },
        acp::SessionUpdate::PlanRemoved(removed) => Update::PlanRemoved {
            id: removed.plan_id.0.to_string(),
        },
        acp::SessionUpdate::ConfigOptionUpdate(update) => Update::ConfigOptions(config_options(update.config_options)),
        acp::SessionUpdate::AvailableCommandsUpdate(update) => Update::Commands(commands(update.available_commands)),
        acp::SessionUpdate::UsageUpdate(usage) => Update::Usage {
            used: usage.used,
            size: usage.size,
            // A patch: left out, the cost told before stays; `null` clears it.
            cost: map_patch(patch(usage.cost), |cost| Cost {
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
                other => NoticeSeverity::Other(wire_name(serde_json::to_value(&other))),
            },
            title: notice.title,
            description: notice.description,
        },
        acp::SessionUpdate::CompactionUpdate(update) => Update::Compaction {
            id: update.compaction_id.0.to_string(),
            // A patch: left out (or `null`: a compaction always has one), the status stays; one
            // first seen without it is in progress, as the model says.
            status: given(update.status).map(compaction_status),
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
        acp::SessionUpdate::SubagentUpdate(update) => Update::Subagent(subagent(update)),
        acp::SessionUpdate::SessionMessage(message) => Update::SessionMessage(SessionMessage {
            id: message.message_id.0.to_string(),
            sender: map_patch(patch(message.sender_session_id), |id| session_id(&id)),
            recipient: map_patch(patch(message.recipient_session_id), |id| session_id(&id)),
            sender_message: map_patch(patch(message.sender_message_id), |id| id.0.to_string()),
            recipient_message: map_patch(patch(message.recipient_message_id), |id| id.0.to_string()),
            content: match patch(message.content) {
                Patch::Set(content) if content.is_empty() => Patch::Cleared,
                content => map_patch(content, |content| content.into_iter().map(session_content).collect()),
            },
        }),
        acp::SessionUpdate::SessionMessageChunk(chunk) => Update::SessionMessageChunk {
            id: chunk.message_id.0.to_string(),
            content: session_content(chunk.content),
        },
        acp::SessionUpdate::TerminalUpdate(update) => Update::Terminal(terminal(update)),
        // Each chunk decoded on its own, never joined encoded.
        acp::SessionUpdate::TerminalOutputChunk(chunk) => match decoded(&chunk.data, "a terminal's output") {
            Some(data) => Update::TerminalOutput {
                id: chunk.terminal_id.0.to_string(),
                data,
            },
            None => Update::Other,
        },
        // `replay_complete` (never asked for), updates of a later version.
        _ => Update::Other,
    }
}

/// A chunk of a message: its text appended. Non-text content is not shown: the message is
/// created where first seen all the same.
fn chunk_of(role: MessageRole, chunk: acp::ContentChunk) -> Update {
    Update::Message(MessageChunk {
        role,
        id: Some(chunk.message_id.0.to_string()),
        text: match chunk.content {
            acp::ContentBlock::Text(text) => text.text,
            _ => String::new(),
        },
        replaces: false,
    })
}

/// A whole message: its text blocks, joined as one text, replace the message's; omitted, the
/// message is left as it is (created where first seen).
fn whole(role: MessageRole, id: &acp::MessageId, content: MaybeUndefined<Vec<acp::ContentBlock>>) -> Update {
    let (text, replaces) = match content {
        MaybeUndefined::Undefined => (String::new(), false),
        MaybeUndefined::Null => (String::new(), true),
        // Adjacent text blocks are one text.
        MaybeUndefined::Value(blocks) => (
            blocks
                .into_iter()
                .filter_map(|block| match block {
                    acp::ContentBlock::Text(text) => Some(text.text),
                    _ => None,
                })
                .collect(),
            true,
        ),
    };
    Update::Message(MessageChunk {
        role,
        id: Some(id.0.to_string()),
        text,
        replaces,
    })
}

/// A session's state, as the agent tells it.
pub(super) fn session_state(state: acp::StateUpdate) -> SessionState {
    match state {
        acp::StateUpdate::RequiresAction(_) => SessionState::RequiresAction,
        acp::StateUpdate::Idle(idle) => {
            let (stop_reason, error) = stop_reason(idle.stop_reason);
            SessionState::Idle { stop_reason, error }
        }
        acp::StateUpdate::Running(_) => SessionState::Running,
        // `unknown`, or a state of a later version: neither busy nor idle is confirmed.
        _ => SessionState::Unknown,
    }
}

/// Why foreground work stopped: omitted or unknown is [`StopReason::Other`]; `error` with its
/// error when the agent gave it.
fn stop_reason(reason: Option<acp::StopReason>) -> (StopReason, Option<TurnError>) {
    match reason {
        Some(acp::StopReason::EndTurn) => (StopReason::EndTurn, None),
        Some(acp::StopReason::MaxTokens) => (StopReason::MaxTokens, None),
        Some(acp::StopReason::MaxTurnRequests) => (StopReason::MaxTurnRequests, None),
        Some(acp::StopReason::Refusal) => (StopReason::Refusal, None),
        Some(acp::StopReason::Cancelled) => (StopReason::Cancelled, None),
        Some(acp::StopReason::Error(failed)) => (
            StopReason::Error,
            failed.error.map(|error| TurnError {
                code: i64::from(i32::from(error.code)),
                message: error.message,
            }),
        ),
        _ => (StopReason::Other, None),
    }
}

fn session_id(id: &acp::SessionId) -> SessionId {
    SessionId(id.0.to_string())
}

/// A sub-agent's announcement or patch. `capabilities` is replaced whole: a `cancel` absent is
/// none.
fn subagent(update: acp::SubagentUpdate) -> SubagentUpdate {
    SubagentUpdate {
        child: session_id(&update.session_id),
        title: patch(update.title),
        description: patch(update.description),
        cwd: map_patch(patch(update.cwd), acp::AbsolutePath::into_inner),
        additional_directories: map_patch(patch(update.additional_directories), |directories| {
            directories.into_iter().map(acp::AbsolutePath::into_inner).collect()
        }),
        capabilities: map_patch(patch(update.capabilities), |capabilities| SubagentCapabilities {
            cancel: capabilities.cancel.is_some(),
        }),
        state: map_patch(patch(update.state), subagent_state),
    }
}

fn subagent_state(state: acp::StateUpdate) -> SubagentState {
    match state {
        acp::StateUpdate::Running(_) => SubagentState::Running,
        acp::StateUpdate::RequiresAction(_) => SubagentState::RequiresAction,
        acp::StateUpdate::Unknown(_) => SubagentState::Unknown,
        acp::StateUpdate::Idle(idle) => SubagentState::Idle {
            stop_reason: idle.stop_reason.map(|reason| match reason {
                acp::StopReason::EndTurn => SubagentStop::Reason(StopReason::EndTurn),
                acp::StopReason::MaxTokens => SubagentStop::Reason(StopReason::MaxTokens),
                acp::StopReason::MaxTurnRequests => SubagentStop::Reason(StopReason::MaxTurnRequests),
                acp::StopReason::Refusal => SubagentStop::Reason(StopReason::Refusal),
                acp::StopReason::Cancelled => SubagentStop::Reason(StopReason::Cancelled),
                acp::StopReason::Error(failed) => SubagentStop::Error {
                    code: failed.error.as_ref().map(|error| i64::from(i32::from(error.code))),
                    message: failed.error.map(|error| error.message),
                },
                acp::StopReason::Other(other) => SubagentStop::Other {
                    name: other.stop_reason,
                    fields: fields(serde_json::to_string(&other.fields)),
                },
                other => SubagentStop::Other {
                    name: wire_field(serde_json::to_value(&other), "stopReason"),
                    fields: "{}".to_owned(),
                },
            }),
        },
        acp::StateUpdate::Other(other) => SubagentState::Other {
            name: other.state,
            fields: fields(serde_json::to_string(&other.fields)),
        },
        other => SubagentState::Other {
            name: wire_field(serde_json::to_value(&other), "state"),
            fields: "{}".to_owned(),
        },
    }
}

/// An unknown state's or stop reason's other fields, as JSON text (an object).
fn fields(fields: serde_json::Result<String>) -> String {
    fields.unwrap_or_else(|_| "{}".to_owned())
}

/// The string at `key` of a value as on the wire.
fn wire_field(value: serde_json::Result<Json>, key: &str) -> String {
    match value {
        Ok(Json::Object(mut object)) => match object.remove(key) {
            Some(Json::String(name)) => name,
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn session_content(content: acp::ContentBlock) -> SessionContent {
    match content {
        acp::ContentBlock::Text(text) => SessionContent::Text(text.text),
        _ => SessionContent::Other,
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
                            id: group.group_id.0.to_string(),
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
        id: option.config_id.0.to_string(),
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
    // By name: a variant of its own only with an unstable feature of the SDK.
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

/// The slash commands: a kind of command this version does not know is not one (never shown as a
/// slash command).
pub(super) fn commands(commands: Vec<acp::AvailableCommand>) -> Vec<Command> {
    commands
        .into_iter()
        .filter_map(|command| match command {
            acp::AvailableCommand::Command(command) => Some(Command {
                name: command.name,
                description: command.description,
                input_hint: command.input.and_then(|input| match input {
                    acp::AvailableCommandInput::Text(text) => Some(text.hint),
                    // An input of a later version: no hint.
                    _ => None,
                }),
            }),
            _ => None,
        })
        .collect()
}

fn summary_content(content: acp::ContentBlock) -> SummaryContent {
    match content {
        acp::ContentBlock::Text(text) => SummaryContent::Text(text.text),
        _ => SummaryContent::Other,
    }
}

fn compaction_status(status: acp::CompactionStatus) -> CompactionStatus {
    match status {
        acp::CompactionStatus::InProgress => CompactionStatus::InProgress,
        acp::CompactionStatus::Completed => CompactionStatus::Completed,
        acp::CompactionStatus::Failed => CompactionStatus::Failed,
        acp::CompactionStatus::Cancelled => CompactionStatus::Cancelled,
        acp::CompactionStatus::Other(other) => CompactionStatus::Other(other),
        other => CompactionStatus::Other(wire_name(serde_json::to_value(&other))),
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

/// A patch field the model keeps as an option: a value, or unchanged (`null` too: the model has
/// no clear for it).
fn given<T>(field: MaybeUndefined<T>) -> Option<T> {
    match field {
        MaybeUndefined::Value(value) => Some(value),
        MaybeUndefined::Null | MaybeUndefined::Undefined => None,
    }
}

/// An enum's value as on the wire (`serde_json::to_value`): its string.
fn wire_name(value: serde_json::Result<Json>) -> String {
    match value {
        Ok(Json::String(name)) => name,
        _ => String::new(),
    }
}

/// A v2 tool call upsert: a field absent (or `null`) is `None`, unchanged.
pub(super) fn tool_call(update: acp::ToolCallUpdate) -> ToolCall {
    ToolCall {
        id: update.tool_call_id.0.to_string(),
        title: given(update.title),
        kind: given(update.kind).as_ref().map(tool_kind),
        status: given(update.status).as_ref().map(tool_status),
        content: given(update.content).map(|content| content.into_iter().map(tool_content).collect()),
        locations: given(update.locations).map(|locations| locations.into_iter().map(location).collect()),
        raw_input: given(update.raw_input).as_ref().map(Json::to_string),
        // `null`: nothing allowed any more.
        capabilities: match update.capabilities {
            MaybeUndefined::Undefined => None,
            MaybeUndefined::Null => Some(ToolCapabilities::default()),
            MaybeUndefined::Value(capabilities) => Some(ToolCapabilities {
                cancel: capabilities.cancel.is_some(),
            }),
        },
        appended: Vec::new(),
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
            // `cancelled` and statuses of a later version.
            _ => PlanStatus::Pending,
        },
    }
}

/// Text, diffs, sessions and terminals (references); images and resources are `Other`.
fn tool_content(content: acp::ToolCallContent) -> ToolContent {
    match content {
        acp::ToolCallContent::Content(content) => match content.content {
            acp::ContentBlock::Text(text) => ToolContent::Text(text.text),
            _ => ToolContent::Other,
        },
        acp::ToolCallContent::Diff(diff) => ToolContent::Changes {
            changes: diff.changes.into_iter().map(file_change).collect(),
            patch: diff.patch.map(|patch| DiffPatch {
                format: match patch.format {
                    acp::DiffPatchFormat::GitPatch => "git_patch".to_owned(),
                    other => wire_name(serde_json::to_value(&other)),
                },
                text: patch.text,
            }),
        },
        acp::ToolCallContent::Session(reference) => ToolContent::Session(session_id(&reference.session_id)),
        acp::ToolCallContent::Terminal(terminal) => ToolContent::Terminal(terminal.terminal_id.0.to_string()),
        _ => ToolContent::Other,
    }
}

fn file_change(change: acp::DiffChange) -> FileChange {
    let (operation, path, old_path) = match change.operation {
        acp::DiffChangeOperation::Add(change) => (FileOperation::Add, change.path.into_inner(), None),
        acp::DiffChangeOperation::Delete(change) => (FileOperation::Delete, change.path.into_inner(), None),
        acp::DiffChangeOperation::Modify(change) => (FileOperation::Modify, change.path.into_inner(), None),
        acp::DiffChangeOperation::Move(change) => (
            FileOperation::Move,
            change.path.into_inner(),
            Some(change.old_path.into_inner()),
        ),
        acp::DiffChangeOperation::Copy(change) => (
            FileOperation::Copy,
            change.path.into_inner(),
            Some(change.old_path.into_inner()),
        ),
        acp::DiffChangeOperation::Other(other) => (
            FileOperation::Other(other.operation),
            other
                .fields
                .get("path")
                .and_then(Json::as_str)
                .map_or_default(Into::into),
            None,
        ),
        other => (
            FileOperation::Other(wire_field(serde_json::to_value(&other), "operation")),
            std::path::PathBuf::new(),
            None,
        ),
    };
    FileChange {
        operation,
        path,
        old_path,
        file_type: change
            .file_type
            .map(|file_type| wire_name(serde_json::to_value(&file_type))),
        mime_type: change.mime_type.map(|mime| mime.0.to_string()),
    }
}

fn location(location: acp::ToolCallLocation) -> Location {
    Location {
        path: location.path.into_inner(),
        line: location.line.map(std::num::NonZero::get),
    }
}

fn tool_kind(kind: &acp::ToolKind) -> ToolKind {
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

fn tool_status(status: &acp::ToolCallStatus) -> ToolStatus {
    match status {
        acp::ToolCallStatus::InProgress => ToolStatus::InProgress,
        acp::ToolCallStatus::Paused => ToolStatus::Paused,
        acp::ToolCallStatus::Completed => ToolStatus::Completed,
        acp::ToolCallStatus::Failed => ToolStatus::Failed,
        acp::ToolCallStatus::Cancelled => ToolStatus::Cancelled,
        // And statuses of a later version.
        _ => ToolStatus::Pending,
    }
}
