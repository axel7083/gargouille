//! What an agent asks the user: to allow a tool call, or to answer a question (a form). Each one
//! has a [`RequestId`] its answer names, and waits until the user answers it, the turn is
//! cancelled or the session stops: nothing is answered for the user.
//!
//! An answer is checked against what was asked before it is sent: an option offered, a form's
//! fields with their types, bounds, lengths, formats and choices.

use std::collections::HashSet;

use super::{SessionId, ToolCall};

/// A permission request or a question, unique in the app; not the agent's JSON-RPC id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct RequestId(pub u64);

impl std::fmt::Display for RequestId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "request {}", self.0)
    }
}

/// The agent asks to run a tool call.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionRequest {
    /// What the answer names.
    pub id: RequestId,
    /// The session.
    pub session: SessionId,
    /// The tool call it is about, as the agent describes it here: its title is the agent's words;
    /// its kind, locations and content say what it does. Always over ACP v1; over ACP v2, when the
    /// request's subject is a tool call.
    pub tool_call: Option<ToolCall>,
    /// The options, in the agent's order.
    pub options: Vec<PermissionOption>,
    /// What the agent asks, its words (ACP v2 `title`; over ACP v1 the tool call's title says).
    #[serde(default)]
    pub title: Option<String>,
    /// More of its words (ACP v2 `description`).
    #[serde(default)]
    pub description: Option<String>,
    /// The command it asks to run itself (ACP v2's `command` subject): approving never runs it
    /// here.
    #[serde(default)]
    pub command: Option<Box<PermissionCommand>>,
}

/// A command an agent asks to run, in full.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionCommand {
    /// The command line, as the agent will run it.
    pub command: String,
    /// Where, absolute.
    pub cwd: std::path::PathBuf,
    /// The tool call that shows it, when the agent said.
    pub tool_call: Option<String>,
    /// The agent's terminal that shows it, when the agent said.
    pub terminal: Option<String>,
}

/// An option of a permission request.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionOption {
    /// Its id, as the agent named it.
    pub id: String,
    /// What the agent calls it: it says how long a remembered decision lasts.
    pub name: String,
    /// What it does, a hint for its look.
    pub kind: PermissionKind,
}

/// What an option of a permission request does. The agent remembers decisions, not the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionKind {
    /// Allows this once.
    AllowOnce,
    /// Allows this and what the agent says is alike.
    AllowAlways,
    /// Rejects this once.
    RejectOnce,
    /// Rejects this and what the agent says is alike.
    RejectAlways,
    /// A kind of a later version.
    Other,
}

/// The user's answer to a permission request.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionAnswer {
    /// The option with this id.
    Selected(String),
    /// None: the request is dismissed.
    Cancelled,
}

/// The agent asks the user a question: a form of flat fields.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Question {
    /// What the answer names.
    pub id: RequestId,
    /// The session; `None` when asked outside one (while signing in or opening a session).
    pub session: Option<SessionId>,
    /// The tool call it is about, if any.
    pub tool_call: Option<String>,
    /// What the agent asks, and why: its words.
    pub message: String,
    /// The fields, in the agent's order.
    pub fields: Vec<Field>,
}

/// A field of a question.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Field {
    /// Its key in the answer.
    pub key: String,
    /// Its label, when the agent gave one.
    pub title: Option<String>,
    /// What it is for.
    pub description: Option<String>,
    /// An accepted answer must have it.
    pub required: bool,
    /// What it takes.
    pub kind: FieldKind,
}

/// What a field takes, and its default.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    /// Text ([`Value::Text`]).
    Text {
        /// What the text must be.
        format: Option<TextFormat>,
        /// At least this many characters.
        min_length: Option<u32>,
        /// At most this many characters.
        max_length: Option<u32>,
        /// Filled in at first.
        default: Option<String>,
    },
    /// A number ([`Value::Number`], or [`Value::Integer`]).
    Number {
        /// Only whole numbers ([`Value::Integer`]).
        integer: bool,
        /// At least this.
        minimum: Option<f64>,
        /// At most this.
        maximum: Option<f64>,
        /// Filled in at first.
        default: Option<f64>,
    },
    /// Yes or no ([`Value::Boolean`]).
    Boolean {
        /// Filled in at first.
        default: Option<bool>,
    },
    /// One of the options ([`Value::Text`]), or several ([`Value::Choices`]).
    Choice {
        /// The options, in the agent's order.
        options: Vec<ChoiceOption>,
        /// Several may be chosen.
        multiple: bool,
        /// At least this many chosen, when several may be.
        min_items: Option<u64>,
        /// At most this many chosen, when several may be.
        max_items: Option<u64>,
        /// Chosen at first.
        default: Vec<String>,
    },
    /// A kind of field this version does not know, its schema as sent (JSON). Never shown as a
    /// known control, never answered.
    Other {
        /// The field's schema, JSON.
        raw: String,
    },
}

/// What a text field must be.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextFormat {
    /// An e-mail address.
    Email,
    /// A URI (`https://…`, `mailto:…`).
    Uri,
    /// A date, `2026-12-03`.
    Date,
    /// A date and time with its offset, RFC 3339: `2026-12-03T10:00:00Z`.
    DateTime,
}

/// An option of a choice.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChoiceOption {
    /// What the answer holds.
    pub value: String,
    /// What the user sees; the value when `None`.
    pub title: Option<String>,
    /// What it means.
    pub description: Option<String>,
}

/// The user's answer to a question.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuestionAnswer {
    /// Submitted: a value per field answered, by key.
    Accept(Vec<(String, Value)>),
    /// Declined explicitly.
    Decline,
    /// Dismissed without choosing.
    Cancel,
}

/// The value of a field in an answer.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    /// For a text field, or a choice of one.
    Text(String),
    /// For a number field.
    Integer(i64),
    /// For a number field that takes fractions.
    Number(f64),
    /// For a yes-or-no field.
    Boolean(bool),
    /// For a choice of several.
    Choices(Vec<String>),
}

/// Why a request stopped waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    /// The user answered it.
    Answered,
    /// The turn was cancelled: it was answered "cancelled".
    TurnCancelled,
    /// The agent no longer needs it (`$/cancel_request`).
    Withdrawn,
    /// The session or its agent stopped.
    Stopped,
    /// Never shown: it names a session its agent did not announce (and Gargouille does not
    /// follow), so it was answered "cancelled" at once.
    Refused,
}

/// Why an answer is refused: nothing was sent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}{problem}", .field.as_ref().map_or_default(|field| format!("{field}: ")))]
pub struct AnswerError {
    /// The field, by key; `None` for the answer as a whole.
    pub field: Option<String>,
    /// What is wrong, for the user.
    pub problem: String,
}

impl AnswerError {
    fn new(field: Option<&str>, problem: impl Into<String>) -> Self {
        Self {
            field: field.map(str::to_owned),
            problem: problem.into(),
        }
    }
}

impl PermissionRequest {
    /// Whether `answer` may be sent: a selected option must be one offered.
    ///
    /// # Errors
    ///
    /// When it is not.
    pub fn check(&self, answer: &PermissionAnswer) -> Result<(), AnswerError> {
        match answer {
            PermissionAnswer::Selected(id) if !self.options.iter().any(|option| option.id == *id) => Err(
                AnswerError::new(None, format!("{id:?} is not one of the options offered")),
            ),
            _ => Ok(()),
        }
    }
}

impl Question {
    /// Whether `answer` may be sent: an accepted one has every required field, and each value
    /// fits its field (type, bounds, length, format, choices, how many chosen). Declining or
    /// cancelling always may.
    ///
    /// # Errors
    ///
    /// Every problem, by field.
    pub fn check(&self, answer: &QuestionAnswer) -> Result<(), Vec<AnswerError>> {
        let QuestionAnswer::Accept(values) = answer else {
            return Ok(());
        };
        let mut problems = Vec::new();
        let mut seen = HashSet::new();
        for (key, value) in values {
            if !seen.insert(key.as_str()) {
                problems.push(AnswerError::new(Some(key), "answered twice"));
                continue;
            }
            match self.fields.iter().find(|field| field.key == *key) {
                Some(field) => {
                    if let Err(problem) = field.kind.check(value) {
                        problems.push(AnswerError::new(Some(key), problem));
                    }
                }
                None => problems.push(AnswerError::new(Some(key), "not a field of the question")),
            }
        }
        for field in &self.fields {
            if field.required && !seen.contains(field.key.as_str()) {
                let problem = if matches!(field.kind, FieldKind::Other { .. }) {
                    "required, of a kind Gargouille does not know: decline or cancel instead"
                } else {
                    "required"
                };
                problems.push(AnswerError::new(Some(&field.key), problem));
            }
        }
        if problems.is_empty() { Ok(()) } else { Err(problems) }
    }
}

impl FieldKind {
    /// Whether `value` fits; what is wrong otherwise.
    fn check(&self, value: &Value) -> Result<(), String> {
        match (self, value) {
            (
                Self::Text {
                    format,
                    min_length,
                    max_length,
                    ..
                },
                Value::Text(text),
            ) => {
                let length = text.chars().count();
                if let Some(min) = min_length
                    && length < *min as usize
                {
                    return Err(format!("at least {min} characters"));
                }
                if let Some(max) = max_length
                    && length > *max as usize
                {
                    return Err(format!("at most {max} characters"));
                }
                match format {
                    Some(format) if !format.matches(text) => Err(format.expected().to_owned()),
                    _ => Ok(()),
                }
            }
            (
                Self::Number {
                    integer,
                    minimum,
                    maximum,
                    ..
                },
                Value::Integer(_) | Value::Number(_),
            ) => {
                #[allow(clippy::cast_precision_loss, reason = "bounds are compared, not stored")]
                let number = match value {
                    Value::Integer(number) => *number as f64,
                    Value::Number(number) if *integer => return Err(format!("a whole number, not {number}")),
                    Value::Number(number) if !number.is_finite() => return Err("a number".to_owned()),
                    Value::Number(number) => *number,
                    _ => unreachable!("matched above"),
                };
                if let Some(min) = minimum
                    && number < *min
                {
                    return Err(format!("at least {min}"));
                }
                match maximum {
                    Some(max) if number > *max => Err(format!("at most {max}")),
                    _ => Ok(()),
                }
            }
            (Self::Boolean { .. }, Value::Boolean(_)) => Ok(()),
            (
                Self::Choice {
                    options,
                    multiple: false,
                    ..
                },
                Value::Text(chosen),
            ) => offered(options, chosen),
            (
                Self::Choice {
                    options,
                    multiple: true,
                    min_items,
                    max_items,
                    ..
                },
                Value::Choices(chosen),
            ) => {
                let mut seen = HashSet::new();
                for value in chosen {
                    offered(options, value)?;
                    if !seen.insert(value) {
                        return Err(format!("{value:?} chosen twice"));
                    }
                }
                let count = chosen.len() as u64;
                if let Some(min) = min_items
                    && count < *min
                {
                    return Err(format!("choose at least {min}"));
                }
                match max_items {
                    Some(max) if count > *max => Err(format!("choose at most {max}")),
                    _ => Ok(()),
                }
            }
            (Self::Other { .. }, _) => Err("of a kind Gargouille does not know: it cannot be answered".to_owned()),
            (kind, _) => Err(kind.expected().to_owned()),
        }
    }

    /// What a value of this kind is, for the user.
    fn expected(&self) -> &'static str {
        match self {
            Self::Text { .. } => "text",
            Self::Number { integer: true, .. } => "a whole number",
            Self::Number { .. } => "a number",
            Self::Boolean { .. } => "yes or no",
            Self::Choice { multiple: false, .. } => "one of the options",
            Self::Choice { .. } => "some of the options",
            Self::Other { .. } => "nothing",
        }
    }
}

fn offered(options: &[ChoiceOption], chosen: &str) -> Result<(), String> {
    if options.iter().any(|option| option.value == chosen) {
        Ok(())
    } else {
        Err(format!("{chosen:?} is not one of the options"))
    }
}

impl TextFormat {
    fn matches(self, text: &str) -> bool {
        if text.chars().any(char::is_whitespace) {
            return false;
        }
        match self {
            // A local part and a domain; what else an address may be, its server says.
            Self::Email => text
                .split_once('@')
                .is_some_and(|(local, domain)| !local.is_empty() && !domain.is_empty() && !domain.contains('@')),
            // RFC 3986: a scheme, `:`, the rest.
            Self::Uri => text.split_once(':').is_some_and(|(scheme, _)| {
                let mut chars = scheme.chars();
                chars.next().is_some_and(|first| first.is_ascii_alphabetic())
                    && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            }),
            Self::Date => text.len() == 10 && text.parse::<jiff::civil::Date>().is_ok(),
            // RFC 3339: a date, `T`, a time and an offset; no time zone name.
            Self::DateTime => {
                text.get(10..11).is_some_and(|t| t.eq_ignore_ascii_case("t"))
                    && !text.contains('[')
                    && text.parse::<jiff::Timestamp>().is_ok()
            }
        }
    }

    fn expected(self) -> &'static str {
        match self {
            Self::Email => "an e-mail address",
            Self::Uri => "a URI, such as https://example.com",
            Self::Date => "a date, such as 2026-12-03",
            Self::DateTime => "a date and time with its offset, such as 2026-12-03T10:00:00Z",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(key: &str, required: bool, kind: FieldKind) -> Field {
        Field {
            key: key.into(),
            title: None,
            description: None,
            required,
            kind,
        }
    }

    fn text(format: Option<TextFormat>) -> FieldKind {
        FieldKind::Text {
            format,
            min_length: Some(2),
            max_length: Some(5),
            default: None,
        }
    }

    fn choice(multiple: bool) -> FieldKind {
        FieldKind::Choice {
            options: ["a", "b", "c"]
                .map(|value| ChoiceOption {
                    value: value.into(),
                    title: None,
                    description: None,
                })
                .into(),
            multiple,
            min_items: multiple.then_some(1),
            max_items: multiple.then_some(2),
            default: Vec::new(),
        }
    }

    fn question() -> Question {
        Question {
            id: RequestId(1),
            session: None,
            tool_call: None,
            message: "?".into(),
            fields: vec![
                field("name", true, text(None)),
                field(
                    "age",
                    false,
                    FieldKind::Number {
                        integer: true,
                        minimum: Some(0.0),
                        maximum: Some(150.0),
                        default: None,
                    },
                ),
                field(
                    "ratio",
                    false,
                    FieldKind::Number {
                        integer: false,
                        minimum: None,
                        maximum: Some(1.0),
                        default: None,
                    },
                ),
                field("tea", false, FieldKind::Boolean { default: None }),
                field("one", false, choice(false)),
                field("some", false, choice(true)),
                field(
                    "mail",
                    false,
                    FieldKind::Text {
                        format: Some(TextFormat::Email),
                        min_length: None,
                        max_length: None,
                        default: None,
                    },
                ),
                field("odd", false, FieldKind::Other { raw: "{}".into() }),
            ],
        }
    }

    fn problems(values: Vec<(&str, Value)>) -> Vec<String> {
        let answer = QuestionAnswer::Accept(values.into_iter().map(|(key, value)| (key.to_owned(), value)).collect());
        question()
            .check(&answer)
            .err()
            .unwrap_or_default()
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn a_valid_answer_passes_and_declining_or_cancelling_always_does() {
        assert_eq!(
            problems(vec![
                ("name", Value::Text("Ada".into())),
                ("age", Value::Integer(36)),
                ("ratio", Value::Integer(1)),
                ("tea", Value::Boolean(true)),
                ("one", Value::Text("b".into())),
                ("some", Value::Choices(vec!["a".into(), "c".into()])),
                ("mail", Value::Text("ada@example.com".into())),
            ]),
            Vec::<String>::new()
        );
        assert_eq!(question().check(&QuestionAnswer::Decline), Ok(()));
        assert_eq!(question().check(&QuestionAnswer::Cancel), Ok(()));
    }

    #[test]
    fn every_problem_is_told_by_field() {
        assert_eq!(
            problems(vec![
                ("age", Value::Number(3.5)),
                ("ratio", Value::Number(2.0)),
                ("tea", Value::Text("yes".into())),
                ("one", Value::Text("z".into())),
                ("some", Value::Choices(vec!["a".into(), "b".into(), "c".into()])),
                ("mail", Value::Text("ada".into())),
                ("odd", Value::Text("x".into())),
                ("nope", Value::Boolean(true)),
                ("tea", Value::Boolean(true)),
            ]),
            [
                "age: a whole number, not 3.5",
                "ratio: at most 1",
                "tea: yes or no",
                r#"one: "z" is not one of the options"#,
                "some: choose at most 2",
                "mail: an e-mail address",
                "odd: of a kind Gargouille does not know: it cannot be answered",
                "nope: not a field of the question",
                "tea: answered twice",
                "name: required",
            ]
        );
        assert_eq!(
            problems(vec![
                ("name", Value::Text("A".into())),
                ("some", Value::Choices(vec![]))
            ]),
            ["name: at least 2 characters", "some: choose at least 1"]
        );
        assert_eq!(
            problems(vec![
                ("name", Value::Text("Adaaaa".into())),
                ("some", Value::Choices(vec!["a".into(), "a".into()]))
            ]),
            ["name: at most 5 characters", r#"some: "a" chosen twice"#]
        );
    }

    #[test]
    fn formats() {
        let cases = [
            (TextFormat::Email, "a@b", true),
            (TextFormat::Email, "a@b@c", false),
            (TextFormat::Email, "@b", false),
            (TextFormat::Email, "a @b", false),
            (TextFormat::Uri, "https://example.com/x?y", true),
            (TextFormat::Uri, "mailto:a@b", true),
            (TextFormat::Uri, "example.com", false),
            (TextFormat::Uri, "1http://x", false),
            (TextFormat::Date, "2026-12-03", true),
            (TextFormat::Date, "2026-02-30", false),
            (TextFormat::Date, "2026-12-03T10:00:00Z", false),
            (TextFormat::DateTime, "2026-12-03T10:00:00Z", true),
            (TextFormat::DateTime, "2026-12-03T10:00:00.5+01:00", true),
            (TextFormat::DateTime, "2026-12-03T10:00:00", false),
            (TextFormat::DateTime, "2026-12-03", false),
        ];
        for (format, text, valid) in cases {
            assert_eq!(format.matches(text), valid, "{format:?} {text}");
        }
    }

    #[test]
    fn a_selected_option_must_be_offered() {
        let request = PermissionRequest {
            id: RequestId(1),
            session: SessionId("s".into()),
            tool_call: Some(ToolCall::default()),
            options: vec![PermissionOption {
                id: "allow".into(),
                name: "Allow".into(),
                kind: PermissionKind::AllowOnce,
            }],
            title: None,
            description: None,
            command: None,
        };
        assert_eq!(request.check(&PermissionAnswer::Selected("allow".into())), Ok(()));
        assert_eq!(request.check(&PermissionAnswer::Cancelled), Ok(()));
        assert_eq!(
            request
                .check(&PermissionAnswer::Selected("always".into()))
                .unwrap_err()
                .to_string(),
            r#""always" is not one of the options offered"#
        );
    }
}
