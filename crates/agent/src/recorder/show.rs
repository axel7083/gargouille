//! What the agent sends, printed compactly for the developer: messages streamed, everything else
//! one line per update, an unknown update as its type.

use std::io::{self, Write};

use serde_json::Value;

/// The terminal, and the message being streamed.
pub(crate) struct Show<'a> {
    out: &'a mut (dyn Write + Send),
    /// Who speaks in the message being streamed (`agent`, `thought`, `user`).
    streaming: Option<&'static str>,
}

impl<'a> Show<'a> {
    pub(crate) fn new(out: &'a mut (dyn Write + Send)) -> Self {
        Self { out, streaming: None }
    }

    /// One line, after the message being streamed.
    pub(crate) fn line(&mut self, text: &str) -> io::Result<()> {
        self.end_stream()?;
        writeln!(self.out, "{text}")?;
        self.out.flush()
    }

    /// A prompt for input, on its own line.
    pub(crate) fn ask(&mut self, text: &str) -> io::Result<()> {
        self.end_stream()?;
        write!(self.out, "{text}")?;
        self.out.flush()
    }

    fn end_stream(&mut self) -> io::Result<()> {
        if self.streaming.take().is_some() {
            writeln!(self.out)?;
        }
        Ok(())
    }

    fn stream(&mut self, who: &'static str, text: &str) -> io::Result<()> {
        if self.streaming != Some(who) {
            self.end_stream()?;
            write!(self.out, "{who}: ")?;
            self.streaming = Some(who);
        }
        write!(self.out, "{text}")?;
        self.out.flush()
    }

    /// A `session/update`'s `update`.
    pub(crate) fn update(&mut self, update: &Value) -> io::Result<()> {
        let kind = text(update, "sessionUpdate");
        match kind {
            "agent_message_chunk" => self.stream("agent", &content(&update["content"])),
            "agent_thought_chunk" => self.stream("thought", &content(&update["content"])),
            "user_message_chunk" => self.stream("user", &content(&update["content"])),
            "tool_call" | "tool_call_update" => {
                let mut line = format!("[tool {}]", text(update, "toolCallId"));
                for field in ["title", "kind", "status"] {
                    if let Some(value) = update.get(field).and_then(Value::as_str) {
                        line = format!("{line} {value}");
                    }
                }
                self.line(&line)
            }
            "plan" | "plan_update" => {
                let plan_id = update.pointer("/plan/planId").and_then(Value::as_str);
                let entries = update
                    .get("entries")
                    .or_else(|| update.pointer("/plan/entries"))
                    .and_then(Value::as_array)
                    .map_or_default(Vec::as_slice);
                let mut lines = vec![match plan_id {
                    Some(id) => format!("[plan {id}]"),
                    None => "[plan]".to_owned(),
                }];
                lines.extend(entries.iter().map(|entry| {
                    format!(
                        "  [{}] {} ({})",
                        text(entry, "status"),
                        text(entry, "content"),
                        text(entry, "priority")
                    )
                }));
                self.line(&lines.join("\n"))
            }
            "state_update" => self.line(&format!(
                "[state] {}{}{}",
                text(update, "state"),
                update
                    .get("stopReason")
                    .and_then(Value::as_str)
                    .map_or_default(|reason| format!(" {reason}")),
                update
                    .get("background")
                    .filter(|background| !background.is_null())
                    .map_or_default(|background| format!(" background {background}"))
            )),
            "user_message" | "agent_message" | "agent_thought" => self.line(&format!(
                "[{}] {}",
                kind.trim_end_matches("_message"),
                list(update, "content").iter().map(content).collect::<String>()
            )),
            "tool_call_content_chunk" => self.line(&format!("[tool {}] +content", text(update, "toolCallId"))),
            "terminal_update" => self.line(&format!(
                "[terminal {}] {}",
                text(update, "terminalId"),
                compact(update)
            )),
            "terminal_output_chunk" => self.line(&format!("[terminal {}] +output", text(update, "terminalId"))),
            "plan_removed" => self.line(&format!("[plan {} removed]", text(update, "planId"))),
            "available_commands_update" => {
                let commands: Vec<String> = list(update, "availableCommands")
                    .iter()
                    .map(|command| format!("/{}", text(command, "name")))
                    .collect();
                self.line(&format!("[commands] {}", commands.join(" ")))
            }
            "current_mode_update" => self.line(&format!("[mode] {}", text(update, "currentModeId"))),
            "config_option_update" => self.config_options(list(update, "configOptions")),
            "session_info_update" => self.line(&format!("[session] {}", compact(update))),
            "usage_update" => {
                let cost = update
                    .get("cost")
                    .map_or_default(|cost| format!(", cost {} {}", cost["amount"], text(cost, "currency")));
                self.line(&format!("[usage] {}/{}{cost}", update["used"], update["size"]))
            }
            "subagent_update" => self.line(&format!(
                "[subagent {}] {}",
                text(update, "sessionId"),
                update.get("title").and_then(Value::as_str).unwrap_or_default()
            )),
            "notice" | "compaction_update" | "compaction_summary_chunk" => {
                self.line(&format!("[{kind}] {}", compact(update)))
            }
            _ => self.line(&format!("[update {kind}]")),
        }
    }

    /// Config options (`session/new`, `config_option_update`, `session/set_config_option`).
    pub(crate) fn config_options(&mut self, options: &[Value]) -> io::Result<()> {
        let mut lines = vec!["[config]".to_owned()];
        lines.extend(options.iter().map(|option| {
            let values: Vec<String> = list(option, "options")
                .iter()
                .flat_map(|value| match value.get("options") {
                    // A group of values.
                    Some(Value::Array(group)) => group.clone(),
                    _ => vec![value.clone()],
                })
                .map(|value| text(&value, "value").to_owned())
                .collect();
            let category = option
                .get("category")
                .and_then(Value::as_str)
                .map_or_default(|category| format!(" ({category})"));
            let values = if values.is_empty() {
                String::new()
            } else {
                format!(" [{}]", values.join(", "))
            };
            format!(
                "  {} = {}{category}{values}",
                text(option, "id"),
                option.get("currentValue").map_or_default(Value::to_string)
            )
        }));
        self.line(&lines.join("\n"))
    }
}

fn text<'v>(value: &'v Value, field: &str) -> &'v str {
    value.get(field).and_then(Value::as_str).unwrap_or_default()
}

fn list<'v>(value: &'v Value, field: &str) -> &'v [Value] {
    value.get(field).and_then(Value::as_array).map_or_default(Vec::as_slice)
}

/// A content block: its text, or its type.
fn content(block: &Value) -> String {
    match block.get("type").and_then(Value::as_str) {
        Some("text") => text(block, "text").to_owned(),
        Some(other) => format!("[{other}]"),
        None => String::new(),
    }
}

/// An update without its kind, as JSON.
fn compact(update: &Value) -> String {
    let mut update = update.clone();
    if let Some(fields) = update.as_object_mut() {
        fields.remove("sessionUpdate");
    }
    update.to_string()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn shown(updates: &[Value]) -> String {
        let mut out = Vec::new();
        let mut show = Show::new(&mut out);
        for update in updates {
            show.update(update).unwrap();
        }
        show.line("end").unwrap();
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn messages_stream_and_the_rest_is_one_line_each() {
        let text =
            |kind: &str, text: &str| json!({ "sessionUpdate": kind, "content": { "type": "text", "text": text } });
        let shown = shown(&[
            text("agent_message_chunk", "Hello, "),
            text("agent_message_chunk", "world"),
            json!({ "sessionUpdate": "tool_call", "toolCallId": "c1", "title": "Read", "kind": "read", "status": "pending" }),
            json!({ "sessionUpdate": "plan_update", "plan": { "planId": "p", "entries": [{ "content": "Read", "priority": "high", "status": "completed" }] } }),
            json!({ "sessionUpdate": "available_commands_update", "availableCommands": [{ "name": "init" }, { "name": "review" }] }),
            json!({ "sessionUpdate": "usage_update", "used": 10, "size": 100 }),
            json!({ "sessionUpdate": "from_the_future" }),
            text("agent_thought_chunk", "hmm"),
        ]);
        assert_eq!(
            shown,
            "agent: Hello, world\n[tool c1] Read read pending\n[plan p]\n  [completed] Read (high)\n\
             [commands] /init /review\n[usage] 10/100\n[update from_the_future]\nthought: hmm\nend\n"
        );
    }
}
