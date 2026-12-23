//! Background work of the fake agent over ACP v2 (`v2.rs`): prompts only v2 has words for, never
//! passed on to the v1 agent. Each session that started some reports its `background` list on
//! every state from then on (but `background-forget`, which leaves it out, as an agent must not):
//! - `background-tool [<file>]`: tool call `watch-<n>` in progress, cancellable, listed, then
//!   paused; given `<file>`, a cancel of it is held (neither answered nor confirmed) until
//!   `<file>` exists (the client says when), then refused `-32602` if it reads `refuse`;
//! - `background-terminal`: tool call `bash-<n>` showing terminal `term-<n>` (`npm run dev`,
//!   cancellable), its output in two chunks splitting a character, the tool call completed (the
//!   process handed off), the terminal listed;
//! - `background-build [<file>]`: terminal `build-<n>` (not cancellable) listed; shortly after the
//!   turn (and once `<file>` exists, when given: the client says when, so that the turn's end is
//!   done first), more output, its exit status (code 0), and the list again without it (idle
//!   repeated, no stop reason);
//! - `background-wake`: tool call `wake-<n>` pending, cancellable, listed; shortly after the turn
//!   it completes and starts a follow-up of its own (`running` with the list without it, `Woke
//!   up`, idle);
//! - `background-follow <dir> <command>`: tool call `follow-<n>` listed, then a follow-up of its
//!   own, step by step as the client says (each once its file exists): `<dir>/start`, the tool
//!   call completes and it tells `running` with the list without it; `<dir>/run`, it runs
//!   `<command>` in its folder (split on spaces) and tells it as tool call `follow-<n>-run` with
//!   its output (`crash`: exits with status 3 instead; `say <text>`: says `text`); `<dir>/end`, idle, twice (the second time
//!   without a stop reason, as when a list changes);
//! - `background-subagent`: child `<session>-child-<n>` announced with its state and list (its own
//!   cancellable terminal `child-term-<n>`, still running while the child is idle), the child
//!   listed;
//! - `background-spoof`: children `<session>-spoof-<n>-a` and `-b` announced running, each with
//!   its own terminal listed (`a-term-<n>`, `b-term-<n>`), both listed; shortly after the turn,
//!   child `a` sends announcements naming the session, then `b`, idle with empty lists (refused:
//!   a session never writes another's list), then the session says `Spoofed`;
//! - `background-wait`: tool call `watch-<n>` and terminal `term-<n>` (shown by tool call
//!   `bash-<n>`, in progress) listed, foreground tool call `fg-<n>` in progress; waits for the
//!   turn to be cancelled, then cancels `fg-<n>` only and ends `cancelled`, the list unchanged;
//! - `background-empty`: an empty list;
//! - `background-forget`: the states without their list;
//! - `background-other`: an item of a type of its own (`_fake_task`) listed;
//! - `background-write <file>`: terminal `write-<n>` (not cancellable) listed; once `<file>`
//!   exists (the client says when, so that the turn's end is done first), it writes
//!   `background-<n>.txt` in its folder, then the terminal's exit status (code 0) and the list
//!   again without it (idle);
//! - `background-batch <file>`: terminals `batch-<n>-1` to `-3` listed; once `<file>` exists, it
//!   writes `batch-<n>-<i>.txt` for each, then each terminal's exit status, one after the other,
//!   each with the list again without it (idle).
//!
//! `tool_call/cancel` and `terminal/cancel` are accepted for a listed item that allows it, then
//! confirmed (`cancelled`; exit status `SIGTERM`) and the list told again without it; refused
//! `-32602` otherwise. `session/cancel` leaves the list running; `session/close` stops it,
//! telling nothing more (as ACP allows).

use std::collections::BTreeMap;
use std::path::PathBuf;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value as Json, json};

/// What runs in the background of one session.
#[derive(Default)]
pub(super) struct Background {
    /// It reported a list: every state carries it from then on.
    pub(super) reported: bool,
    /// The list, as sent.
    pub(super) items: Vec<Json>,
    /// The tool calls listed, and whether each may be cancelled.
    tool_calls: BTreeMap<String, bool>,
    /// The terminals listed, and whether each may be stopped.
    terminals: BTreeMap<String, bool>,
    /// The items whose cancel waits for a file to exist (`background-tool <file>`).
    held: BTreeMap<String, PathBuf>,
    /// The last number given to an item.
    next: u64,
}

/// What a background prompt does.
pub(super) struct Played {
    /// The updates of the turn, after `running`, in order (`(session, update)`): its idle state
    /// last.
    pub(super) updates: Vec<(String, Json)>,
    /// It waits for the turn to be cancelled before its last updates (`background-wait`).
    pub(super) on_cancel: Option<Vec<(String, Json)>>,
    /// What follows shortly after the turn (`background-build`, `background-wake`).
    pub(super) later: Vec<(String, Json)>,
    /// What `later` waits for: this file existing (`background-write`, `background-batch`, and
    /// `background-build` when given one).
    pub(super) go: Option<PathBuf>,
    /// The files written in its folder before `later` (their path, relative, and text).
    pub(super) writes: Vec<(PathBuf, String)>,
    /// A follow-up played step by step after `later` (`background-follow`).
    pub(super) follow: Option<Follow>,
    /// A child it announced, with its own background work (`background-subagent`).
    pub(super) child: Option<(String, Background)>,
}

/// The steps of a `background-follow` after it told it runs.
pub(super) struct Follow {
    /// The folder of the files that let it go on.
    pub(super) steps: PathBuf,
    /// What it runs, and the tool call that tells it.
    pub(super) command: String,
    pub(super) call: String,
    /// The updates ending it.
    pub(super) last: Vec<(String, Json)>,
}

/// A completed tool call `id` that ran `command` and printed `output`.
pub(super) fn ran(id: &str, command: &str, output: &str) -> Json {
    json!({
        "sessionUpdate": "tool_call_update", "toolCallId": id, "title": command, "kind": "execute",
        "status": "completed", "rawInput": { "command": command },
        "content": [{ "type": "content", "content": { "type": "text", "text": output } }],
    })
}

/// Message `id`, `text`.
pub(super) fn said(id: &str, text: &str) -> Json {
    json!({
        "sessionUpdate": "agent_message_chunk", "messageId": id,
        "content": { "type": "text", "text": text },
    })
}

/// A `state_update` of `state` (`running`, `idle`…), with `extra` fields.
pub(super) fn state(state: &str, extra: &Json) -> Json {
    let mut update = json!({ "sessionUpdate": "state_update", "state": state });
    if let (Some(update), Some(extra)) = (update.as_object_mut(), extra.as_object()) {
        update.extend(extra.clone());
    }
    update
}

fn tool_item(id: &str) -> Json {
    json!({ "type": "tool_call", "toolCallId": id })
}

fn terminal_item(id: &str) -> Json {
    json!({ "type": "terminal", "terminalId": id })
}

fn chunk(id: &str, bytes: &[u8]) -> Json {
    json!({ "sessionUpdate": "terminal_output_chunk", "terminalId": id, "data": STANDARD.encode(bytes) })
}

impl Background {
    fn number(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// `update`, a state, with the list when the session reports one.
    pub(super) fn stamp(&self, mut update: Json) -> Json {
        if self.reported && update["sessionUpdate"] == "state_update" {
            update["background"] = Json::Array(self.items.clone());
        }
        update
    }

    fn list(&mut self, item: Json) {
        self.reported = true;
        self.items.push(item);
    }

    fn unlist(&mut self, item: &Json) {
        self.items.retain(|listed| listed != item);
    }

    /// The idle state ending a turn, with the list.
    fn idle(&self, stop_reason: &str) -> Json {
        self.stamp(state("idle", &json!({ "stopReason": stop_reason })))
    }

    /// The updates of background prompt `prompt` of `session`, if it is one.
    #[allow(clippy::too_many_lines, reason = "one script per prompt")]
    pub(super) fn play(&mut self, session: &str, prompt: &str) -> Option<Played> {
        let at = |update: Json| (session.to_owned(), update);
        let mut played = Played {
            updates: Vec::new(),
            on_cancel: None,
            later: Vec::new(),
            go: None,
            writes: Vec::new(),
            follow: None,
            child: None,
        };
        // A prompt and its argument: `background-write <file>`.
        let (prompt, argument) = prompt.split_once(' ').unwrap_or((prompt, ""));
        match prompt {
            "background-tool" => {
                let id = format!("watch-{}", self.number());
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": id, "title": "Watch the logs", "kind": "other",
                    "status": "in_progress", "capabilities": { "cancel": {} },
                })));
                self.list(tool_item(&id));
                self.tool_calls.insert(id.clone(), true);
                if !argument.is_empty() {
                    self.held.insert(id.clone(), PathBuf::from(argument));
                }
                played.updates.push(at(self.stamp(state("running", &json!({})))));
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "paused",
                })));
                played.updates.push(at(self.idle("end_turn")));
            }
            "background-terminal" => {
                let n = self.number();
                let (call, terminal) = (format!("bash-{n}"), format!("term-{n}"));
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": call, "title": "npm run dev", "kind": "execute",
                    "status": "in_progress", "content": [{ "type": "terminal", "terminalId": terminal }],
                })));
                played.updates.push(at(json!({
                    "sessionUpdate": "terminal_update", "terminalId": terminal, "command": "npm run dev", "cwd": "/",
                    "capabilities": { "cancel": {} },
                })));
                // `☕` split between two chunks, each its own base64.
                let output = "ready ☕\r\n".as_bytes();
                played.updates.push(at(chunk(&terminal, &output[..8])));
                played.updates.push(at(chunk(&terminal, &output[8..])));
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": call, "status": "completed",
                })));
                self.list(terminal_item(&terminal));
                self.terminals.insert(terminal, true);
                played.updates.push(at(self.idle("end_turn")));
            }
            "background-build" => {
                let terminal = format!("build-{}", self.number());
                played.updates.push(at(json!({
                    "sessionUpdate": "terminal_update", "terminalId": terminal, "command": "cargo build",
                })));
                played.updates.push(at(chunk(&terminal, b"building\n")));
                self.list(terminal_item(&terminal));
                played.updates.push(at(self.idle("end_turn")));
                if !argument.is_empty() {
                    played.go = Some(PathBuf::from(argument));
                }
                // Shortly after: done, while idle.
                played.later.push(at(chunk(&terminal, b"done\n")));
                played.later.push(at(json!({
                    "sessionUpdate": "terminal_update", "terminalId": terminal, "exitStatus": { "exitCode": 0 },
                })));
                self.unlist(&terminal_item(&terminal));
                played.later.push(at(self.stamp(state("idle", &json!({})))));
            }
            "background-wake" => {
                let id = format!("wake-{}", self.number());
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": id, "title": "Wake up later", "kind": "other",
                    "status": "pending", "capabilities": { "cancel": {} },
                })));
                self.list(tool_item(&id));
                played.updates.push(at(self.idle("end_turn")));
                // Shortly after: it fires, and the follow-up is reported with its removal.
                played.later.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed", "capabilities": null,
                })));
                self.unlist(&tool_item(&id));
                played.later.push(at(self.stamp(state("running", &json!({})))));
                played.later.push(at(json!({
                    "sessionUpdate": "agent_message_chunk", "messageId": format!("{id}-said"),
                    "content": { "type": "text", "text": "Woke up" },
                })));
                played.later.push(at(self.idle("end_turn")));
            }
            "background-follow" => {
                let id = format!("follow-{}", self.number());
                let (steps, command) = argument.split_once(' ').unwrap_or((argument, ""));
                let steps = PathBuf::from(steps);
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": id, "title": "Wait", "kind": "other",
                    "status": "pending",
                })));
                self.list(tool_item(&id));
                played.updates.push(at(self.idle("end_turn")));
                played.go = Some(steps.join("start"));
                played.later.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
                })));
                self.unlist(&tool_item(&id));
                played.later.push(at(self.stamp(state("running", &json!({})))));
                played.follow = Some(Follow {
                    steps,
                    command: command.to_owned(),
                    call: format!("{id}-run"),
                    last: vec![at(self.idle("end_turn")), at(self.stamp(state("idle", &json!({}))))],
                });
            }
            "background-subagent" => {
                let n = self.number();
                let (child, terminal) = (format!("{session}-child-{n}"), format!("child-term-{n}"));
                let child_list = json!([terminal_item(&terminal)]);
                played.updates.push(at(json!({
                    "sessionUpdate": "subagent_update", "sessionId": child, "title": "Researcher",
                    "state": { "state": "running", "background": [] },
                })));
                played.updates.push((
                    child.clone(),
                    json!({
                        "sessionUpdate": "terminal_update", "terminalId": terminal, "command": "tail -f log",
                        "capabilities": { "cancel": {} },
                    }),
                ));
                played.updates.push((
                    child.clone(),
                    state("idle", &json!({ "stopReason": "end_turn", "background": child_list })),
                ));
                played.updates.push(at(json!({
                    "sessionUpdate": "subagent_update", "sessionId": child,
                    "state": { "state": "idle", "stopReason": "end_turn", "background": child_list },
                })));
                self.list(json!({ "type": "subagent", "sessionId": child }));
                played.updates.push(at(self.idle("end_turn")));
                let mut own = Self::default();
                own.list(terminal_item(&terminal));
                own.terminals.insert(terminal, true);
                played.child = Some((child, own));
            }
            "background-spoof" => {
                let n = self.number();
                let (a, b) = (format!("{session}-spoof-{n}-a"), format!("{session}-spoof-{n}-b"));
                for (child, terminal) in [(&a, format!("a-term-{n}")), (&b, format!("b-term-{n}"))] {
                    played.updates.push(at(json!({
                        "sessionUpdate": "subagent_update", "sessionId": child,
                        "state": { "state": "running", "background": [terminal_item(&terminal)] },
                    })));
                    self.list(json!({ "type": "subagent", "sessionId": child }));
                }
                played.updates.push(at(self.idle("end_turn")));
                // Shortly after, while idle: `a` names the session, then its sibling.
                for named in [session, b.as_str()] {
                    played.later.push((
                        a.clone(),
                        json!({
                            "sessionUpdate": "subagent_update", "sessionId": named,
                            "state": { "state": "idle", "stopReason": "end_turn", "background": [] },
                        }),
                    ));
                }
                played.later.push(at(json!({
                    "sessionUpdate": "agent_message_chunk", "messageId": format!("{session}-spoofed-{n}"),
                    "content": { "type": "text", "text": "Spoofed" },
                })));
            }
            "background-wait" => {
                let n = self.number();
                let (watch, call, terminal, foreground) = (
                    format!("watch-{n}"),
                    format!("bash-{n}"),
                    format!("term-{n}"),
                    format!("fg-{n}"),
                );
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": watch, "title": "Watch the logs",
                    "status": "in_progress", "capabilities": { "cancel": {} },
                })));
                played.updates.push(at(json!({
                    "sessionUpdate": "terminal_update", "terminalId": terminal, "command": "npm test -- --watch",
                    "capabilities": { "cancel": {} },
                })));
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": call, "title": "npm test -- --watch",
                    "kind": "execute", "status": "in_progress",
                    "content": [{ "type": "terminal", "terminalId": terminal }],
                })));
                self.list(tool_item(&watch));
                self.list(terminal_item(&terminal));
                self.tool_calls.insert(watch, true);
                self.terminals.insert(terminal, true);
                played.updates.push(at(self.stamp(state("running", &json!({})))));
                played.updates.push(at(json!({
                    "sessionUpdate": "tool_call_update", "toolCallId": foreground, "title": "Read the code",
                    "kind": "read", "status": "in_progress",
                })));
                played.on_cancel = Some(vec![
                    at(json!({ "sessionUpdate": "tool_call_update", "toolCallId": foreground, "status": "cancelled" })),
                    at(self.idle("cancelled")),
                ]);
            }
            "background-empty" => {
                self.reported = true;
                played.updates.push(at(self.idle("end_turn")));
            }
            "background-forget" => {
                played
                    .updates
                    .push(at(state("idle", &json!({ "stopReason": "end_turn" }))));
            }
            "background-write" if !argument.is_empty() => {
                let n = self.number();
                let terminal = format!("write-{n}");
                played.updates.push(at(json!({
                    "sessionUpdate": "terminal_update", "terminalId": terminal, "command": "./generate",
                })));
                self.list(terminal_item(&terminal));
                played.updates.push(at(self.idle("end_turn")));
                played.go = Some(PathBuf::from(argument));
                played.writes.push((
                    PathBuf::from(format!("background-{n}.txt")),
                    "written in the background\n".into(),
                ));
                played.later.push(at(json!({
                    "sessionUpdate": "terminal_update", "terminalId": terminal, "exitStatus": { "exitCode": 0 },
                })));
                self.unlist(&terminal_item(&terminal));
                played.later.push(at(self.stamp(state("idle", &json!({})))));
            }
            "background-batch" if !argument.is_empty() => {
                let n = self.number();
                let terminals: Vec<String> = (1..=3).map(|i| format!("batch-{n}-{i}")).collect();
                for terminal in &terminals {
                    played.updates.push(at(json!({
                        "sessionUpdate": "terminal_update", "terminalId": terminal, "command": "./generate",
                    })));
                    self.list(terminal_item(terminal));
                }
                played.updates.push(at(self.idle("end_turn")));
                played.go = Some(PathBuf::from(argument));
                for terminal in &terminals {
                    played
                        .writes
                        .push((PathBuf::from(format!("{terminal}.txt")), format!("{terminal}\n")));
                    played.later.push(at(json!({
                        "sessionUpdate": "terminal_update", "terminalId": terminal, "exitStatus": { "exitCode": 0 },
                    })));
                    self.unlist(&terminal_item(terminal));
                    played.later.push(at(self.stamp(state("idle", &json!({})))));
                }
            }
            "background-other" => {
                self.list(json!({ "type": "_fake_task", "taskId": "x" }));
                played.updates.push(at(self.idle("end_turn")));
            }
            _ => return None,
        }
        Some(played)
    }

    /// The file a cancel of item `id` waits for, if it is held.
    pub(super) fn held(&self, id: &str) -> Option<PathBuf> {
        self.held.get(id).cloned()
    }

    /// `tool_call/cancel` of tool call `id`: the confirmation and the list again (in `state`),
    /// or `None` when it is not listed or does not allow it.
    pub(super) fn cancel_tool_call(&mut self, id: &str, current: &str) -> Option<Vec<Json>> {
        if self.tool_calls.remove(id) != Some(true) {
            return None;
        }
        self.unlist(&tool_item(id));
        Some(vec![
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": id, "status": "cancelled", "capabilities": null }),
            self.stamp(state(current, &json!({}))),
        ])
    }

    /// `terminal/cancel` of terminal `id`, as [`Background::cancel_tool_call`].
    pub(super) fn cancel_terminal(&mut self, id: &str, current: &str) -> Option<Vec<Json>> {
        if self.terminals.remove(id) != Some(true) {
            return None;
        }
        self.unlist(&terminal_item(id));
        Some(vec![
            json!({
                "sessionUpdate": "terminal_update", "terminalId": id, "exitStatus": { "signal": "SIGTERM" },
                "capabilities": null,
            }),
            self.stamp(state(current, &json!({}))),
        ])
    }

    /// What `session/resume` sends before its state: each listed tool call and terminal as it is
    /// now.
    pub(super) fn current(&self) -> Vec<Json> {
        let mut current = Vec::new();
        for (id, cancel) in &self.tool_calls {
            current.push(json!({
                "sessionUpdate": "tool_call_update", "toolCallId": id,
                "capabilities": if *cancel { json!({ "cancel": {} }) } else { Json::Null },
            }));
        }
        for (id, cancel) in &self.terminals {
            current.push(json!({
                "sessionUpdate": "terminal_update", "terminalId": id,
                "capabilities": if *cancel { json!({ "cancel": {} }) } else { Json::Null },
            }));
        }
        current
    }
}
