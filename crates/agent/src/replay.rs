//! The agent side of a [`crate::recording`], played back to a live client: no agent, no
//! API key. `fake-agent --replay <file>` serves one on its standard streams.
//!
//! In order, the recorded agent messages are sent; at a recorded client message, the replay waits
//! for the client's next one and compares them. A difference ends the replay with a [`Mismatch`],
//! which closes the connection.
//!
//! Before comparing:
//! - the client's request ids are mapped: the recorded responses go back under the live ids; the
//!   agent's own request ids are sent as recorded;
//! - [`ROOT`](crate::recording::ROOT) is the live session folder, `session/new`'s (or
//!   `session/resume`'s) `cwd`, both ways;
//! - `initialize` is compared on its `protocolVersion` only: capabilities and client info differ
//!   between the recorder and the app. A client asking for v2 where the recording asked for v1
//!   (a v1 agent, recorded before Gargouille asked for v2) is answered as recorded, as the v1
//!   agent does; the client then repeats `initialize` in v1, answered as recorded again.
//!
//! Everything else (method, params, result, error, notifications) must be equal.

use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

use crate::recording::{self, FormatError, Kind, Recording, Side};

/// How fast the agent's messages go out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Pace {
    /// At once.
    #[default]
    Instant,
    /// As recorded (`ms`): the agent streams like the real one.
    Recorded,
}

/// A recording, ready to be played to a client.
#[derive(Debug, Clone)]
pub struct Replay {
    recording: Recording,
    pace: Pace,
}

/// Why a replay stopped.
#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    /// The recording cannot be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// Its path.
        path: String,
        /// Why.
        source: std::io::Error,
    },
    /// The recording is not one.
    #[error(transparent)]
    Format(#[from] FormatError),
    /// The client sent something else than recorded.
    #[error(transparent)]
    Mismatch(#[from] Box<Mismatch>),
    /// The client hung up before the recording ended.
    #[error("the client hung up; recording line {line} expected:\n{expected}")]
    HungUp {
        /// The recording's line, from 1.
        line: usize,
        /// The message it expected, pretty.
        expected: String,
    },
    /// The client went on after the recording ended.
    #[error("the recording ended; the client sent:\n{actual}")]
    AfterTheEnd {
        /// What it sent.
        actual: String,
    },
    /// The connection failed.
    #[error("the connection: {0}")]
    Io(#[from] std::io::Error),
}

/// A message the client sent, and the one recorded at that point.
#[derive(Debug)]
pub struct Mismatch {
    /// The recording's line, from 1.
    pub line: usize,
    /// Where they first differ (`/params/prompt/0/text: expected "hello", got "bye"`).
    pub difference: String,
    /// The recorded message, normalised.
    pub expected: Value,
    /// The client's message, normalised.
    pub actual: Value,
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "the client sent something else than recording line {}\n  at {}\nexpected:\n{}\nactual:\n{}",
            self.line,
            self.difference,
            pretty(&self.expected),
            pretty(&self.actual)
        )
    }
}

impl std::error::Error for Mismatch {}

impl Replay {
    /// Reads the recording at `path`.
    ///
    /// # Errors
    ///
    /// When it cannot be read, or is not a recording of a known version.
    pub fn from_file(path: &Path) -> Result<Self, ReplayError> {
        let text = std::fs::read_to_string(path).map_err(|source| ReplayError::Read {
            path: path.display().to_string(),
            source,
        })?;
        Self::parse(&text)
    }

    /// Reads a recording.
    ///
    /// # Errors
    ///
    /// When it is not a recording of a known version.
    pub fn parse(text: &str) -> Result<Self, ReplayError> {
        Ok(Self::new(Recording::parse(text)?))
    }

    /// Plays `recording`.
    #[must_use]
    pub fn new(recording: Recording) -> Self {
        Self {
            recording,
            pace: Pace::Instant,
        }
    }

    /// Sends the agent's messages at `pace`.
    #[must_use]
    pub fn pace(mut self, pace: Pace) -> Self {
        self.pace = pace;
        self
    }

    /// Plays the agent to a client writing to `reader` and reading from `writer`, until the
    /// recording ended and the client hung up. Returning closes the connection.
    ///
    /// # Errors
    ///
    /// When the client sends something else than recorded, hangs up early, or sends more.
    pub async fn serve<R, W>(&self, reader: R, writer: W) -> Result<(), ReplayError>
    where
        R: AsyncRead + Send,
        W: AsyncWrite + Send,
    {
        let mut incoming = BufReader::new(Box::pin(reader)).lines();
        let mut writer = Box::pin(writer);
        let mut normaliser = Normaliser::new(&self.recording.header.root);
        // The recorded time and the moment it stands for: reset by each client message, so a slow
        // client does not make the agent hurry.
        let mut clock = (tokio::time::Instant::now(), 0);
        for (index, line) in self.recording.lines.iter().enumerate() {
            // The header is line 1.
            let number = index + 2;
            match line.from {
                Side::Agent => {
                    if self.pace == Pace::Recorded {
                        let wait = Duration::from_millis(line.ms.saturating_sub(clock.1));
                        tokio::time::sleep_until(clock.0 + wait).await;
                    }
                    let message = normaliser.outgoing(&line.message, number)?;
                    normaliser.answered(&line.message, &message);
                    writer.write_all(format!("{message}\n").as_bytes()).await?;
                    writer.flush().await?;
                }
                Side::Client => {
                    let actual = loop {
                        let Some(actual) = next_message(&mut incoming).await? else {
                            return Err(ReplayError::HungUp {
                                line: number,
                                expected: pretty(&normaliser.expected(&line.message)),
                            });
                        };
                        // The v1 `initialize` repeated after a v2 one a v1 recording answered.
                        match normaliser.repeated_initialize(&actual) {
                            Some(answer) => {
                                writer.write_all(format!("{answer}\n").as_bytes()).await?;
                                writer.flush().await?;
                            }
                            None => break actual,
                        }
                    };
                    normaliser.compare(&line.message, actual, number)?;
                    clock = (tokio::time::Instant::now(), line.ms);
                }
            }
        }
        match next_message(&mut incoming).await? {
            None => Ok(()),
            Some(actual) => Err(ReplayError::AfterTheEnd {
                actual: pretty(&actual),
            }),
        }
    }
}

/// The client's next message; a line that is not JSON is a string.
async fn next_message<R>(incoming: &mut tokio::io::Lines<R>) -> std::io::Result<Option<Value>>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    while let Some(line) = incoming.next_line().await? {
        if !line.trim().is_empty() {
            return Ok(Some(serde_json::from_str(&line).unwrap_or(Value::String(line))));
        }
    }
    Ok(None)
}

/// The live values standing for recorded ones.
struct Normaliser {
    /// How the recording writes the session folder.
    placeholder: String,
    /// The live session folder, once `session/new` or `session/resume` named it.
    root: Option<String>,
    /// The client's request ids: recorded (as JSON) → live.
    ids: HashMap<String, Value>,
    /// The recorded `initialize`'s id when a client asked for v2 where v1 was recorded: its
    /// answer is given again to the client's repeat in v1.
    upgraded: Option<Value>,
    /// That answer, once sent.
    initialized: Option<Value>,
}

impl Normaliser {
    fn new(placeholder: &str) -> Self {
        Self {
            placeholder: placeholder.to_owned(),
            root: None,
            ids: HashMap::new(),
            upgraded: None,
            initialized: None,
        }
    }

    /// Keeps the answer to an upgraded `initialize` (recorded `message`, `sent` live).
    fn answered(&mut self, message: &Value, sent: &Value) {
        if self.upgraded.is_some()
            && self.initialized.is_none()
            && recording::kind(message) == Kind::Response
            && message.get("id") == self.upgraded.as_ref()
        {
            self.initialized = Some(sent.clone());
        }
    }

    /// The answer to `actual` when it is the client's v1 `initialize` repeated after an upgraded
    /// one: the recorded answer again, under its id.
    fn repeated_initialize(&mut self, actual: &Value) -> Option<Value> {
        if actual.get("method").and_then(Value::as_str) != Some("initialize")
            || actual.pointer("/params/protocolVersion") != Some(&serde_json::json!(1))
        {
            return None;
        }
        let mut answer = self.initialized.take()?;
        answer["id"] = actual.get("id").cloned().unwrap_or(Value::Null);
        Some(answer)
    }

    /// A recorded message with the live session folder.
    fn expected(&self, message: &Value) -> Value {
        match &self.root {
            Some(root) => recording::replace(message, &self.placeholder, root),
            None => message.clone(),
        }
    }

    /// A recorded agent message, ready to go: a response goes under the live id.
    fn outgoing(&self, message: &Value, line: usize) -> Result<Value, ReplayError> {
        let mut message = self.expected(message);
        if recording::kind(&message) == Kind::Response {
            let recorded = message.get("id").cloned().unwrap_or(Value::Null);
            let live_id = self.ids.get(&recorded.to_string()).ok_or_else(|| FormatError {
                line,
                message: format!("a response to {recorded}, a request the client did not send before"),
            })?;
            message["id"] = live_id.clone();
        }
        Ok(message)
    }

    /// Compares the client's message with the recorded one; learns its request id and, from
    /// `session/new` or `session/resume`, the session folder.
    fn compare(&mut self, recorded: &Value, mut actual: Value, line: usize) -> Result<(), ReplayError> {
        let both_requests = recording::kind(recorded) == Kind::Request && recording::kind(&actual) == Kind::Request;
        if both_requests {
            let method = recorded.get("method").and_then(Value::as_str);
            if matches!(method, Some("session/new" | "session/resume"))
                && recorded.pointer("/params/cwd").and_then(Value::as_str) == Some(self.placeholder.as_str())
                && let Some(cwd) = actual.pointer("/params/cwd").and_then(Value::as_str)
            {
                self.root = Some(cwd.to_owned());
            }
        }
        let mut expected = self.expected(recorded);
        if both_requests {
            let recorded_id = expected.get("id").cloned().unwrap_or(Value::Null);
            let live_id = std::mem::replace(&mut actual["id"], recorded_id.clone());
            self.ids.insert(recorded_id.to_string(), live_id);
            if expected.get("method").and_then(Value::as_str) == Some("initialize") {
                let version = |message: &Value| message.pointer("/params/protocolVersion").cloned();
                if version(&expected) == Some(serde_json::json!(1)) && version(&actual) == Some(serde_json::json!(2)) {
                    self.upgraded = Some(recorded_id.clone());
                    actual["params"]["protocolVersion"] = serde_json::json!(1);
                }
                for message in [&mut expected, &mut actual] {
                    let version = message.pointer("/params/protocolVersion").cloned();
                    message["params"] = serde_json::json!({ "protocolVersion": version });
                }
            }
        }
        if expected == actual {
            return Ok(());
        }
        Err(Box::new(Mismatch {
            line,
            difference: difference("", &expected, &actual).unwrap_or_default(),
            expected,
            actual,
        })
        .into())
    }
}

/// Where `expected` and `actual` first differ, as a JSON pointer and both values.
fn difference(at: &str, expected: &Value, actual: &Value) -> Option<String> {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => {
            let mut keys: Vec<&String> = expected.keys().chain(actual.keys()).collect();
            keys.sort();
            keys.dedup();
            keys.into_iter().find_map(|key| {
                let at = format!("{at}/{key}");
                match (expected.get(key), actual.get(key)) {
                    (Some(expected), Some(actual)) => difference(&at, expected, actual),
                    (Some(expected), None) => Some(format!("{at}: expected {expected}, missing")),
                    (None, Some(actual)) => Some(format!("{at}: not expected, got {actual}")),
                    (None, None) => None,
                }
            })
        }
        (Value::Array(expected_items), Value::Array(actual_items)) if expected_items.len() == actual_items.len() => {
            expected_items
                .iter()
                .zip(actual_items)
                .enumerate()
                .find_map(|(index, (expected, actual))| difference(&format!("{at}/{index}"), expected, actual))
        }
        _ if expected == actual => None,
        _ => Some(format!(
            "{}: expected {expected}, got {actual}",
            if at.is_empty() { "/" } else { at }
        )),
    }
}

fn pretty(message: &Value) -> String {
    serde_json::to_string_pretty(message).unwrap_or_else(|_| message.to_string())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_first_difference_is_named_by_its_path() {
        let expected = json!({ "params": { "prompt": [{ "text": "hello" }], "sessionId": "s" } });
        let actual = json!({ "params": { "prompt": [{ "text": "bye" }], "sessionId": "s" } });
        assert_eq!(
            difference("", &expected, &actual).unwrap(),
            r#"/params/prompt/0/text: expected "hello", got "bye""#
        );
        assert_eq!(
            difference("", &json!({ "a": 1 }), &json!({})).unwrap(),
            "/a: expected 1, missing"
        );
        assert_eq!(
            difference("", &json!([1]), &json!([1, 2])).unwrap(),
            "/: expected [1], got [1,2]"
        );
    }

    #[test]
    fn request_ids_are_mapped_and_the_root_learnt_from_session_new() {
        let mut normaliser = Normaliser::new("{root}");
        let recorded = json!({ "jsonrpc": "2.0", "id": 1, "method": "session/new", "params": { "cwd": "{root}", "mcpServers": [] } });
        let actual = json!({ "jsonrpc": "2.0", "id": "live-7", "method": "session/new", "params": { "cwd": "/tmp/s", "mcpServers": [] } });
        normaliser.compare(&recorded, actual, 3).unwrap();

        let response = json!({ "jsonrpc": "2.0", "id": 1, "result": { "path": "{root}/a.rs" } });
        assert_eq!(
            normaliser.outgoing(&response, 4).unwrap(),
            json!({ "jsonrpc": "2.0", "id": "live-7", "result": { "path": "/tmp/s/a.rs" } })
        );
    }

    #[test]
    fn initialize_is_compared_on_its_protocol_version_only() {
        let mut normaliser = Normaliser::new("{root}");
        let recorded = json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": 1, "clientInfo": { "name": "recorder" } } });
        let actual =
            json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": 1, "clientCapabilities": {} } });
        normaliser.compare(&recorded, actual, 2).unwrap();

        let other_version = json!({ "id": 1, "method": "initialize", "params": { "protocolVersion": 3 } });
        assert!(normaliser.compare(&recorded, other_version, 2).is_err());
        let recorded_v2 = json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": 2 } });
        let v1 = json!({ "id": 1, "method": "initialize", "params": { "protocolVersion": 1 } });
        assert!(normaliser.compare(&recorded_v2, v1, 2).is_err());
    }

    /// A v1 recording, a client asking for v2: answered as recorded, then its repeat in v1 too.
    #[test]
    fn a_v2_initialize_of_a_v1_recording_is_answered_as_recorded_and_its_v1_repeat_again() {
        let mut normaliser = Normaliser::new("{root}");
        let recorded = json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": 1 } });
        let asked = json!({ "id": "a", "method": "initialize", "params": { "protocolVersion": 2, "info": {} } });
        normaliser.compare(&recorded, asked, 2).unwrap();
        let answer = json!({ "id": 0, "result": { "protocolVersion": 1 } });
        let sent = normaliser.outgoing(&answer, 3).unwrap();
        normaliser.answered(&answer, &sent);
        assert_eq!(sent, json!({ "id": "a", "result": { "protocolVersion": 1 } }));

        let repeat = json!({ "id": "b", "method": "initialize", "params": { "protocolVersion": 1 } });
        assert_eq!(
            normaliser.repeated_initialize(&repeat),
            Some(json!({ "id": "b", "result": { "protocolVersion": 1 } }))
        );
        // Once only.
        assert_eq!(normaliser.repeated_initialize(&repeat), None);
    }

    #[test]
    fn a_response_to_an_unknown_request_is_a_format_error() {
        let normaliser = Normaliser::new("{root}");
        let error = normaliser.outgoing(&json!({ "id": 5, "result": {} }), 9).unwrap_err();
        assert!(
            matches!(error, ReplayError::Format(FormatError { line: 9, .. })),
            "{error}"
        );
    }
}
