//! A recorded session: JSONL, a header, then every JSON-RPC message in the order seen.
//!
//! ```text
//! {"version":1,"agent":{"name":"…","version":"…"},"scenario":"…","root":"{root}"}
//! {"from":"client","ms":0,"message":{"jsonrpc":"2.0","id":0,"method":"initialize",…}}
//! {"from":"agent","ms":12,"message":{"jsonrpc":"2.0","id":0,"result":{…}}}
//! ```
//!
//! `ms` counts from the start of the recording. Paths under the session folder are written with
//! [`ROOT`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The format's version. A recording without one, or with a newer one, is refused.
pub const VERSION: u64 = 1;

/// The session folder, in a recording.
pub const ROOT: &str = "{root}";

/// The first line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    /// The format's version, [`VERSION`].
    pub version: u64,
    /// The agent recorded, as it introduced itself.
    pub agent: AgentInfo,
    /// What the recording covers (`permission`, `cancel`…).
    pub scenario: String,
    /// How the session folder is written in the messages: [`ROOT`].
    pub root: String,
}

/// An agent's name and version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentInfo {
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
}

/// Who sent a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// The client: the recorder, Gargouille.
    Client,
    /// The agent.
    Agent,
}

/// One message.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// Who sent it.
    pub from: Side,
    /// When, in milliseconds since the recording started.
    pub ms: u64,
    /// The JSON-RPC message, as sent.
    pub message: Value,
}

/// A whole recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Recording {
    /// Its header.
    pub header: Header,
    /// The messages, in order.
    pub lines: Vec<Line>,
}

/// A recording that cannot be read.
#[derive(Debug, thiserror::Error)]
#[error("recording line {line}: {message}")]
pub struct FormatError {
    /// The line, from 1.
    pub line: usize,
    /// What is wrong.
    pub message: String,
}

impl Recording {
    /// Reads a recording. Blank lines are skipped; unknown keys are ignored.
    ///
    /// # Errors
    ///
    /// When the header has no version or a newer one, or a line is not a message.
    pub fn parse(text: &str) -> Result<Self, FormatError> {
        let mut lines = text
            .lines()
            .enumerate()
            .map(|(index, line)| (index + 1, line))
            .filter(|(_, line)| !line.trim().is_empty());
        let error = |line: usize, message: String| FormatError { line, message };
        let (number, first) = lines.next().ok_or_else(|| error(1, "empty".to_owned()))?;
        let header: Value = serde_json::from_str(first).map_err(|e| error(number, e.to_string()))?;
        match header.get("version").map(Value::as_u64) {
            None => return Err(error(number, "the header has no version".to_owned())),
            Some(None) => return Err(error(number, "the version is not a number".to_owned())),
            Some(Some(version)) if version > VERSION => {
                return Err(error(
                    number,
                    format!("version {version}: recorded by a newer Gargouille (this one reads {VERSION})"),
                ));
            }
            Some(Some(_)) => {}
        }
        let header: Header = serde_json::from_value(header).map_err(|e| error(number, e.to_string()))?;
        let lines = lines
            .map(|(number, line)| serde_json::from_str(line).map_err(|e| error(number, e.to_string())))
            .collect::<Result<_, _>>()?;
        Ok(Self { header, lines })
    }

    /// The recording as JSONL, one line per message, each ending with a newline.
    #[must_use]
    pub fn to_jsonl(&self) -> String {
        std::iter::once(serde_json::to_string(&self.header))
            .chain(self.lines.iter().map(serde_json::to_string))
            // Plain values and strings: serialising them cannot fail.
            .map(|line| line.unwrap_or_default() + "\n")
            .collect()
    }
}

/// What a JSON-RPC message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Request,
    Notification,
    Response,
}

pub(crate) fn kind(message: &Value) -> Kind {
    match (message.get("method").is_some(), message.get("id").is_some()) {
        (true, true) => Kind::Request,
        (true, false) => Kind::Notification,
        (false, _) => Kind::Response,
    }
}

/// `message` with `from` replaced by `to` in every string and key.
#[cfg(feature = "test-support")]
pub(crate) fn replace(message: &Value, from: &str, to: &str) -> Value {
    map_strings(message, &|text| {
        if text.contains(from) {
            text.replace(from, to)
        } else {
            text.to_owned()
        }
    })
}

/// `message` with `map` applied to every string and key.
pub(crate) fn map_strings(message: &Value, map: &impl Fn(&str) -> String) -> Value {
    match message {
        Value::String(text) => Value::String(map(text)),
        Value::Array(items) => Value::Array(items.iter().map(|item| map_strings(item, map)).collect()),
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, value)| (map(key), map_strings(value, map)))
                .collect(),
        ),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEADER: &str =
        r#"{"version":1,"agent":{"name":"fake-agent","version":"0.1.0"},"scenario":"hello","root":"{root}"}"#;

    #[test]
    fn a_recording_reads_back_as_written() {
        let text = format!(
            "{HEADER}\n{}\n",
            r#"{"from":"client","ms":3,"message":{"id":0,"method":"initialize"}}"#
        );
        let recording = Recording::parse(&text).unwrap();
        assert_eq!(recording.header.scenario, "hello");
        assert_eq!(recording.lines[0].from, Side::Client);
        assert_eq!(recording.to_jsonl(), text);
    }

    #[test]
    fn a_recording_without_a_version_is_refused() {
        let error =
            Recording::parse(r#"{"agent":{"name":"a","version":"1"},"scenario":"s","root":"{root}"}"#).unwrap_err();
        assert!(error.to_string().contains("no version"), "{error}");
    }

    #[test]
    fn a_newer_recording_is_refused() {
        let error = Recording::parse(&HEADER.replace(r#""version":1"#, r#""version":2"#)).unwrap_err();
        assert!(error.to_string().contains("newer Gargouille"), "{error}");
    }

    #[test]
    fn a_line_that_is_not_a_message_names_its_number() {
        let error = Recording::parse(&format!("{HEADER}\n\nnot json\n")).unwrap_err();
        assert_eq!(error.line, 3);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn replacing_reaches_nested_strings_and_keys() {
        let message = serde_json::json!({ "cwd": "{root}", "a": [{ "{root}/x": "{root}/y" }], "n": 1 });
        assert_eq!(
            replace(&message, ROOT, "/tmp/s"),
            serde_json::json!({ "cwd": "/tmp/s", "a": [{ "/tmp/s/x": "/tmp/s/y" }], "n": 1 })
        );
    }
}
