//! v2 permission requests and questions as the model's, and the user's answers as v2's.
//!
//! A permission request has its own words (`title`, `description`) and an optional subject: a
//! tool call (an upsert, as in updates), a command the agent runs itself, or one this version
//! does not know (none, shown generically). A question is read from the request's JSON as over
//! v1 (forms are the same in both versions, `pattern` aside, which neither reads).

use agent_client_protocol::v2::schema as acp;
use gargouille_model::agent::{
    PermissionAnswer, PermissionCommand, PermissionKind, PermissionOption, PermissionRequest, Question, QuestionAnswer,
    RequestId, SessionId, Value,
};
use serde_json::Value as Json;

use super::update;

/// A permission request, as the user is asked it.
pub(super) fn permission(id: RequestId, request: acp::RequestPermissionRequest) -> PermissionRequest {
    let (tool_call, command) = match request.subject {
        Some(acp::RequestPermissionSubject::ToolCall(subject)) => (Some(update::tool_call(subject.tool_call)), None),
        Some(acp::RequestPermissionSubject::Command(subject)) => (
            None,
            Some(Box::new(PermissionCommand {
                command: subject.command,
                cwd: subject.cwd.into_inner(),
                tool_call: subject.tool_call_id.map(|id| id.0.to_string()),
                terminal: subject.terminal_id.map(|id| id.0.to_string()),
            })),
        ),
        // None, or a subject of a later version: the request's words only.
        _ => (None, None),
    };
    PermissionRequest {
        id,
        session: SessionId(request.session_id.0.to_string()),
        tool_call,
        options: request
            .options
            .into_iter()
            .map(|option| PermissionOption {
                id: option.option_id.0.to_string(),
                name: option.name,
                kind: match option.kind {
                    acp::PermissionOptionKind::AllowOnce => PermissionKind::AllowOnce,
                    acp::PermissionOptionKind::AllowAlways => PermissionKind::AllowAlways,
                    acp::PermissionOptionKind::RejectOnce => PermissionKind::RejectOnce,
                    acp::PermissionOptionKind::RejectAlways => PermissionKind::RejectAlways,
                    // And kinds of a later version.
                    _ => PermissionKind::Other,
                },
            })
            .collect(),
        title: Some(request.title),
        description: request.description,
        command,
    }
}

/// The user's answer: an option offered (checked before), or `cancelled`, which over v2 only
/// declines this operation.
pub(super) fn permission_answer(answer: PermissionAnswer) -> acp::RequestPermissionResponse {
    acp::RequestPermissionResponse::new(match answer {
        PermissionAnswer::Selected(id) => {
            acp::RequestPermissionOutcome::Selected(acp::SelectedPermissionOutcome::new(id))
        }
        PermissionAnswer::Cancelled => acp::RequestPermissionOutcome::Cancelled(acp::CancelledPermissionOutcome::new()),
    })
}

/// An `elicitation/create` in form mode, as a question; why it is refused (`-32602`) otherwise.
pub(super) fn question(id: RequestId, params: &Json) -> Result<Question, String> {
    crate::v1::question(id, params)
}

pub(super) fn question_answer(answer: QuestionAnswer) -> acp::CreateElicitationResponse {
    acp::CreateElicitationResponse::new(match answer {
        QuestionAnswer::Accept(values) => {
            let mut accept = acp::ElicitationAcceptAction::new();
            // In the order of their keys, as over v1.
            let values: std::collections::BTreeMap<_, _> = values.into_iter().collect();
            accept.content = Some(
                values
                    .into_iter()
                    .map(|(key, value)| {
                        let value = match value {
                            Value::Text(text) => acp::ElicitationContentValue::String(text),
                            Value::Integer(integer) => acp::ElicitationContentValue::Integer(integer),
                            Value::Number(number) => acp::ElicitationContentValue::Number(number),
                            Value::Boolean(boolean) => acp::ElicitationContentValue::Boolean(boolean),
                            Value::Choices(choices) => acp::ElicitationContentValue::StringArray(choices),
                        };
                        (key, value)
                    })
                    .collect(),
            );
            acp::ElicitationAction::Accept(accept)
        }
        QuestionAnswer::Decline => acp::ElicitationAction::Decline,
        QuestionAnswer::Cancel => acp::ElicitationAction::Cancel,
    })
}
