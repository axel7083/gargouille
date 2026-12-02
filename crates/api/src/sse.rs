//! Server-sent events, as `GET /events` streams them: one [`Event`] per frame.
//!
//! ```text
//! id: 42
//! event: changes
//! data: {"event":"changes","revision":42,…}
//!
//! ```
//!
//! A frame's `id` is the revision of a `changes` event, which a client sends back as
//! `Last-Event-ID` to resume. Only the parts of the format the service writes are read.

use crate::Event;

/// `event` as one SSE frame, blank line included.
///
/// # Panics
///
/// Never: an event always serializes.
#[must_use]
pub fn encode(event: &Event) -> String {
    let data = serde_json::to_string(event).expect("an event serializes");
    let id = match event {
        Event::Changes { revision, .. } => format!("id: {}\n", revision.0),
        _ => String::new(),
    };
    format!("{id}event: {}\ndata: {data}\n\n", event.name())
}

/// Reads frames out of the bytes of a stream, as they arrive in any chunks.
#[derive(Debug, Default)]
pub struct Decoder {
    pending: String,
    last_id: Option<String>,
}

impl Decoder {
    /// Takes the next chunk of the stream and returns the events it completes. A frame that is
    /// not an event of this contract is an error for that frame only.
    pub fn feed(&mut self, chunk: &str) -> Vec<Result<Event, String>> {
        self.pending.push_str(chunk);
        let mut events = Vec::new();
        while let Some(end) = self.pending.find("\n\n") {
            let frame: String = self.pending.drain(..end + 2).collect();
            let mut data = String::new();
            for line in frame.lines() {
                if let Some(value) = line.strip_prefix("data:") {
                    if !data.is_empty() {
                        data.push('\n');
                    }
                    data.push_str(value.strip_prefix(' ').unwrap_or(value));
                } else if let Some(value) = line.strip_prefix("id:") {
                    self.last_id = Some(value.trim().to_owned());
                }
            }
            // Comments (`: keep-alive`) and frames without data carry nothing.
            if !data.is_empty() {
                events.push(serde_json::from_str(&data).map_err(|error| format!("not an event: {error}")));
            }
        }
        events
    }

    /// The last `id` seen: what to send as `Last-Event-ID` when reconnecting.
    #[must_use]
    pub fn last_id(&self) -> Option<&str> {
        self.last_id.as_deref()
    }
}
