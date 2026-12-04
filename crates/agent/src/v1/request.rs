//! v1 permission requests and questions as the model's, and the user's answers as v1's.
//!
//! A question is read from the request's JSON rather than by the SDK: a field of a kind (or a
//! format) this version does not know is [`FieldKind::Other`], kept raw, instead of the whole
//! question refused. `pattern` is not read: v2 drops it, the agent checks it.

use std::collections::BTreeMap;

use agent_client_protocol::v1::schema as acp;
use gargouille_model::agent::{
    ChoiceOption, Field, FieldKind, PermissionAnswer, PermissionKind, PermissionOption, PermissionRequest, Question,
    QuestionAnswer, RequestId, SessionId, TextFormat, Value,
};
use serde_json::Value as Json;

use super::update;

/// A permission request, as the user is asked it.
pub(super) fn permission(id: RequestId, request: acp::RequestPermissionRequest) -> PermissionRequest {
    PermissionRequest {
        id,
        session: SessionId(request.session_id.0.to_string()),
        tool_call: Some(update::tool_call_update(request.tool_call)),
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
        title: None,
        description: None,
        command: None,
    }
}

pub(super) fn permission_answer(answer: PermissionAnswer) -> acp::RequestPermissionResponse {
    acp::RequestPermissionResponse::new(match answer {
        PermissionAnswer::Selected(id) => {
            acp::RequestPermissionOutcome::Selected(acp::SelectedPermissionOutcome::new(id))
        }
        PermissionAnswer::Cancelled => acp::RequestPermissionOutcome::Cancelled,
    })
}

/// An `elicitation/create` in form mode, as a question; why it is refused (`-32602`) otherwise:
/// URL mode is not advertised, nor any other. Its scope is a `sessionId` (a string) or a
/// `requestId` (a string or a number), exactly one; `null` is absent.
pub(crate) fn question(id: RequestId, params: &Json) -> Result<Question, String> {
    match params.get("mode").and_then(Json::as_str) {
        Some("form") => {}
        Some(mode) => return Err(format!("elicitation mode {mode:?} is not supported: form only")),
        None => return Err("an elicitation without a mode".to_owned()),
    }
    let given = |key| params.get(key).filter(|value| !value.is_null());
    let (session, tool_call) = match (given("sessionId"), given("requestId")) {
        (Some(Json::String(session)), None) => (
            Some(SessionId(session.clone())),
            params.get("toolCallId").and_then(Json::as_str).map(str::to_owned),
        ),
        (None, Some(Json::String(_) | Json::Number(_))) => (None, None),
        _ => return Err("an elicitation needs one of sessionId and requestId".to_owned()),
    };
    let message = params
        .get("message")
        .and_then(Json::as_str)
        .ok_or("an elicitation without a message")?
        .to_owned();
    let schema = params.get("requestedSchema").ok_or("a form without requestedSchema")?;
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Json::as_array)
        .map_or_default(|keys| keys.iter().filter_map(Json::as_str).collect());
    let fields = schema
        .get("properties")
        .and_then(Json::as_object)
        .map_or_default(|properties| {
            properties
                .iter()
                .map(|(key, property)| field(key, property, required.contains(&key.as_str())))
                .collect()
        });
    Ok(Question {
        id,
        session,
        tool_call,
        message,
        fields,
    })
}

fn field(key: &str, property: &Json, required: bool) -> Field {
    let other = || FieldKind::Other {
        raw: property.to_string(),
    };
    let (title, description, kind) = match serde_json::from_value::<acp::ElicitationPropertySchema>(property.clone()) {
        Ok(acp::ElicitationPropertySchema::String(text)) => {
            let kind = if let Some(values) = text.enum_values {
                choice(
                    values.into_iter().map(untitled).collect(),
                    false,
                    text.default.into_iter().collect(),
                )
            } else if let Some(options) = text.one_of {
                choice(
                    options.into_iter().map(titled).collect(),
                    false,
                    text.default.into_iter().collect(),
                )
            } else {
                let format = match text.format {
                    None => Some(None),
                    Some(acp::StringFormat::Email) => Some(Some(TextFormat::Email)),
                    Some(acp::StringFormat::Uri) => Some(Some(TextFormat::Uri)),
                    Some(acp::StringFormat::Date) => Some(Some(TextFormat::Date)),
                    Some(acp::StringFormat::DateTime) => Some(Some(TextFormat::DateTime)),
                    // A format of a later version: not a text field this version can check.
                    Some(_) => None,
                };
                format.map_or_else(other, |format| FieldKind::Text {
                    format,
                    min_length: text.min_length,
                    max_length: text.max_length,
                    default: text.default,
                })
            };
            (text.title, text.description, kind)
        }
        Ok(acp::ElicitationPropertySchema::Number(number)) => (
            number.title,
            number.description,
            FieldKind::Number {
                integer: false,
                minimum: number.minimum,
                maximum: number.maximum,
                default: number.default,
            },
        ),
        #[allow(clippy::cast_precision_loss, reason = "bounds of a form field")]
        Ok(acp::ElicitationPropertySchema::Integer(integer)) => (
            integer.title,
            integer.description,
            FieldKind::Number {
                integer: true,
                minimum: integer.minimum.map(|minimum| minimum as f64),
                maximum: integer.maximum.map(|maximum| maximum as f64),
                default: integer.default.map(|default| default as f64),
            },
        ),
        Ok(acp::ElicitationPropertySchema::Boolean(boolean)) => (
            boolean.title,
            boolean.description,
            FieldKind::Boolean {
                default: boolean.default,
            },
        ),
        Ok(acp::ElicitationPropertySchema::Array(array)) => {
            let options = match array.items {
                acp::MultiSelectItems::String(items) => Some(items.values.into_iter().map(untitled).collect()),
                acp::MultiSelectItems::Titled(items) => Some(items.options.into_iter().map(titled).collect()),
                _ => None,
            };
            let kind = options.map_or_else(other, |options| FieldKind::Choice {
                options,
                multiple: true,
                min_items: array.min_items,
                max_items: array.max_items,
                default: array.default.unwrap_or_default(),
            });
            (array.title, array.description, kind)
        }
        // Another type, or a known one this version cannot read.
        _ => (
            property.get("title").and_then(Json::as_str).map(str::to_owned),
            property.get("description").and_then(Json::as_str).map(str::to_owned),
            other(),
        ),
    };
    Field {
        key: key.to_owned(),
        title,
        description,
        required,
        kind,
    }
}

fn choice(options: Vec<ChoiceOption>, multiple: bool, default: Vec<String>) -> FieldKind {
    FieldKind::Choice {
        options,
        multiple,
        min_items: None,
        max_items: None,
        default,
    }
}

fn untitled(value: String) -> ChoiceOption {
    ChoiceOption {
        value,
        title: None,
        description: None,
    }
}

fn titled(option: acp::EnumOption) -> ChoiceOption {
    ChoiceOption {
        value: option.value,
        title: Some(option.title),
        description: option.description,
    }
}

pub(super) fn question_answer(answer: QuestionAnswer) -> acp::CreateElicitationResponse {
    acp::CreateElicitationResponse::new(match answer {
        QuestionAnswer::Accept(values) => {
            let content: BTreeMap<String, acp::ElicitationContentValue> = values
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
                .collect();
            acp::ElicitationAction::Accept(acp::ElicitationAcceptAction::new().content(content))
        }
        QuestionAnswer::Decline => acp::ElicitationAction::Decline,
        QuestionAnswer::Cancel => acp::ElicitationAction::Cancel,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn kinds(properties: &Json) -> Vec<(String, FieldKind)> {
        let params = json!({
            "mode": "form",
            "sessionId": "s",
            "message": "?",
            "requestedSchema": { "type": "object", "properties": properties },
        });
        question(RequestId(1), &params)
            .unwrap()
            .fields
            .into_iter()
            .map(|field| (field.key, field.kind))
            .collect()
    }

    #[test]
    fn a_field_of_an_unknown_kind_or_format_is_kept_raw() {
        let properties = json!({
            "a": { "type": "_colour", "title": "Colour" },
            "b": { "type": "string", "format": "phone" },
            "c": { "type": "array", "items": { "type": "_thing" } },
            "d": { "type": "string", "pattern": "^x", "format": "email" },
        });
        let kinds = kinds(&properties);
        assert_eq!(
            kinds[0].1,
            FieldKind::Other {
                raw: properties["a"].to_string()
            }
        );
        assert!(matches!(kinds[1].1, FieldKind::Other { .. }), "{:?}", kinds[1]);
        assert!(matches!(kinds[2].1, FieldKind::Other { .. }), "{:?}", kinds[2]);
        // `pattern` is not read.
        assert_eq!(
            kinds[3].1,
            FieldKind::Text {
                format: Some(TextFormat::Email),
                min_length: None,
                max_length: None,
                default: None
            }
        );
    }

    #[test]
    fn only_form_mode_is_read() {
        let url = json!({ "mode": "url", "sessionId": "s", "message": "?", "url": "https://example.com", "elicitationId": "e" });
        assert!(question(RequestId(1), &url).unwrap_err().contains("\"url\""));
    }

    /// `scope` read: the session asked about, or `Err` when refused.
    fn scoped(scope: &Json) -> Result<Option<SessionId>, String> {
        let mut params = json!({ "mode": "form", "message": "?", "requestedSchema": { "properties": {} } });
        if let (Some(params), Some(scope)) = (params.as_object_mut(), scope.as_object()) {
            params.extend(scope.clone());
        }
        question(RequestId(1), &params).map(|question| question.session)
    }

    #[test]
    fn a_question_has_exactly_one_scope_null_being_none() {
        let session = Ok(Some(SessionId("s".into())));
        assert_eq!(scoped(&json!({ "sessionId": "s" })), session);
        assert_eq!(scoped(&json!({ "sessionId": "s", "requestId": null })), session);
        assert_eq!(scoped(&json!({ "requestId": 3 })), Ok(None));
        assert_eq!(scoped(&json!({ "requestId": "r" })), Ok(None));
        assert_eq!(scoped(&json!({ "sessionId": null, "requestId": 3 })), Ok(None));
        for refused in [
            json!({}),
            json!({ "sessionId": null, "requestId": null }),
            json!({ "sessionId": "s", "requestId": 3 }),
            json!({ "sessionId": 3 }),
            json!({ "requestId": true }),
            json!({ "requestId": { "id": 3 } }),
            json!({ "requestId": [3] }),
        ] {
            assert!(scoped(&refused).is_err(), "{refused}");
        }
    }
}
