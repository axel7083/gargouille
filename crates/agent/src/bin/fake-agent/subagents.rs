//! The fake agent's sub-agents: child sessions it announces on a session, only to a client that
//! advertised `subagents`. A session `s` has the children `s-child` (cancellable) and `s-other`
//! (not), and `s-child` has `s-grandchild`. Prompts:
//!
//! - `subagents`: announces `s-child` (title, description, a folder of its own and no additional
//!   directories, cancellable), sends it a message (`session_message` both ways: the outgoing view
//!   on `s`, the incoming one on `s-child`, streamed in two chunks, then linked), runs it: a message
//!   in two chunks, a tool call, a plan, then `s-grandchild` announced by `s-child` and saying
//!   `Deep`; `s-other` announced (not cancellable); usages (`s-grandchild` USD 0.10, `s-child` USD
//!   0.30 and commands, `s` USD 1.20: each includes its children's); `s-child` answers `s`; a
//!   tool call on `s` naming `s-child` (`session` content); then the children idle: `s-grandchild`
//!   and `s-child` ended, `s-other` failed (`error`, `-32000`); `s` says `Delegated`;
//! - `subagent-ask`: `s-child` running, then `requires_action` while it asks a permission and
//!   (to a client advertising forms) a question, running again in between, idle at the end; `s`
//!   says both answers (`child permission <outcome>, question <answer>`);
//! - `subagent-wait`: `s-child` (cancellable) and `s-other` (not) running; `s-child` starts a tool
//!   call, asks a permission and waits: when `s-child` is cancelled (`session/cancel` naming it)
//!   it goes idle `cancelled`, and `s` says `child cancelled, permission <outcome>` and ends;
//!   when `s`'s turn is cancelled, `s-child` goes idle `cancelled` (the work `s` waited on),
//!   `s-other` keeps running, and `s` says `parent cancelled, permission <outcome>` and ends
//!   `Cancelled`;
//! - `subagent-late`: `s-child` (cancellable) running; once it is cancelled (`session/cancel`
//!   naming it), what was already on its way: `s-child` `requires_action`, then a permission it
//!   asks and waits for; then `s-child` idle `cancelled`, and `s` says `late permission
//!   <outcome>`;
//! - `subagent-flood <n>`: announces `n` children, `s-flood-1` to `s-flood-<n>`, then says
//!   `flooded`;
//! - `subagent-team`: seven children (`s-team-1` to `s-team-7`), the turn over at once: the first
//!   four run (the first two with a checklist, the first cancellable), the fifth waits for the
//!   user, the sixth is done, the seventh failed;
//! - `subagent-team-done`: the first five are done;
//! - `subagent-misbehave`: what a client must refuse, between what it must take: a message on
//!   `s-early` before its announcement, then announced and a message after; `s-child` announced,
//!   then announced again by `s-early` (another parent) as `Stolen`; `s` announced as its own child,
//!   and as `s-early`'s; a message and a permission request on `s-ghost`, never announced; a
//!   message on `s-child`; `s` says `misbehaved, ghost permission <outcome>`;
//! - `subagent-claim <id>`: announces session `<id>` (someone else's) as its child, and a message
//!   on it;
//! - `subagents-again`: `s-child` running and cancellable again (after a resume);
//! - `cancels`: the sessions a `session/cancel` named, in order (JSON);
//! - `misdirected`: the requests that named a child (refused `-32602`), as `<method> <session>`
//!   (JSON).
//!
//! With [`super::Options::subagents_at_resume`], resuming `s` announces `s-child` and
//! `s-grandchild` again before answering (ancestors first, without capabilities or state, as
//! history), and `s-grandchild` says `Resumed`; then `s-child` running and cancellable after.

use std::collections::HashSet;
use std::sync::Mutex;

use agent_client_protocol::Client;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::v1::schema::{
    ContentBlock, Cost, ErrorStopReason, IdleStateUpdate, IdleStopReason, MessageId, PlanEntry, PlanEntryPriority,
    PlanEntryStatus, PlanUpdate, PlanUpdateContent, RequiresActionStateUpdate, RunningStateUpdate,
    SessionCancelCapabilities, SessionId, SessionMessage, SessionMessageChunk, SessionNotification, SessionReference,
    SessionUpdate, StateUpdate, StopReason, SubagentSessionCapabilities, SubagentUpdate, ToolCall, ToolCallContent,
    ToolCallStatus, ToolKind, UsageUpdate,
};
use serde_json::json;
use tokio::sync::Notify;

use super::{Asked, advertised, elicitation, forms, lock, message, outcome_said, permission_request};

/// What the fake agent knows of its sub-agents across its sessions.
#[derive(Debug, Default)]
pub struct Subagents {
    /// The children it announced.
    children: Mutex<HashSet<String>>,
    /// The sessions a `session/cancel` named, in order.
    cancels: Mutex<Vec<String>>,
    /// The requests that named a child: `<method> <session>`.
    misdirected: Mutex<Vec<String>>,
    /// A `session/cancel` named a child.
    child_cancelled: Notify,
}

impl Subagents {
    /// A `session/cancel` for `session`: true when it names a child (its own cancel, not a turn's).
    pub fn cancelled(&self, session: &str) -> bool {
        lock(&self.cancels).push(session.to_owned());
        let child = lock(&self.children).contains(session);
        if child {
            self.child_cancelled.notify_one();
        }
        child
    }

    /// Whether `method` names a child, which a client must never send: recorded then.
    pub fn misdirected(&self, method: &str, session: &str) -> bool {
        let child = lock(&self.children).contains(session);
        if child {
            lock(&self.misdirected).push(format!("{method} {session}"));
        }
        child
    }

    fn known(&self, child: &str) {
        lock(&self.children).insert(child.to_owned());
    }
}

/// `-32602`: what an agent answers a request a client may not send for a child.
pub fn refused() -> agent_client_protocol::Error {
    agent_client_protocol::Error::invalid_params().data("not permitted for a sub-agent's session")
}

fn child_of(session: &str) -> String {
    format!("{session}-child")
}

fn cancellable() -> SubagentSessionCapabilities {
    SubagentSessionCapabilities::new().cancel(SessionCancelCapabilities::new())
}

fn idle(reason: IdleStopReason) -> StateUpdate {
    StateUpdate::Idle(IdleStateUpdate::new().stop_reason(reason))
}

fn running() -> StateUpdate {
    StateUpdate::Running(RunningStateUpdate::new())
}

/// Tells `update` about `session`.
fn tell(cx: &ConnectionTo<Client>, session: &str, update: SessionUpdate) -> agent_client_protocol::Result<()> {
    cx.send_notification(SessionNotification::new(SessionId::new(session), update))
}

fn text(text: &str) -> ContentBlock {
    ContentBlock::from(text)
}

/// Whether `prompt` is one of these.
pub fn is_prompt(prompt: &str) -> bool {
    matches!(
        prompt,
        "subagents"
            | "subagent-ask"
            | "subagent-wait"
            | "subagent-misbehave"
            | "subagents-again"
            | "subagent-late"
            | "subagent-team"
            | "subagent-team-done"
            | "cancels"
            | "misdirected"
    ) || prompt.starts_with("subagent-claim ")
        || prompt.starts_with("subagent-flood ")
}

/// A turn of one of these prompts: how it ends.
pub async fn turn(
    cx: &ConnectionTo<Client>,
    session: &SessionId,
    prompt: &str,
    asked: &Asked,
) -> agent_client_protocol::Result<StopReason> {
    let turn = Turn {
        cx,
        session,
        s: session.0.to_string(),
        asked,
    };
    match prompt {
        "cancels" => {
            return turn
                .say(&json!(*lock(&asked.subagents.cancels)).to_string())
                .map(|()| StopReason::EndTurn);
        }
        "misdirected" => {
            return turn
                .say(&json!(*lock(&asked.subagents.misdirected)).to_string())
                .map(|()| StopReason::EndTurn);
        }
        _ => {}
    }
    if !advertised(asked.client.as_ref(), "/subagents") {
        turn.say("no subagents")?;
        return Ok(StopReason::EndTurn);
    }
    match prompt {
        "subagents" => turn.delegate()?,
        "subagent-ask" => turn.ask().await?,
        "subagent-wait" => return turn.wait().await,
        "subagent-misbehave" => turn.misbehave().await?,
        "subagents-again" => turn.again()?,
        "subagent-late" => turn.late().await?,
        "subagent-team" => turn.team()?,
        "subagent-team-done" => turn.team_done()?,
        flood if flood.starts_with("subagent-flood ") => {
            turn.flood(flood.trim_start_matches("subagent-flood ").parse().unwrap_or(0))?;
        }
        claim => turn.claim(claim.trim_start_matches("subagent-claim "))?,
    }
    Ok(StopReason::EndTurn)
}

/// A turn of session `s`, with what it may tell.
struct Turn<'a> {
    cx: &'a ConnectionTo<Client>,
    session: &'a SessionId,
    s: String,
    asked: &'a Asked,
}

impl Turn<'_> {
    fn say(&self, said: &str) -> agent_client_protocol::Result<()> {
        tell(self.cx, &self.s, message(said, "msg-1"))
    }

    /// `parent` announces (or patches) a child.
    fn announce(&self, parent: &str, update: SubagentUpdate) -> agent_client_protocol::Result<()> {
        self.asked.subagents.known(&update.session_id.0);
        tell(self.cx, parent, SessionUpdate::SubagentUpdate(update))
    }

    /// `parent` tells child `of`'s state.
    fn state(&self, parent: &str, of: &str, state: StateUpdate) -> agent_client_protocol::Result<()> {
        tell(
            self.cx,
            parent,
            SessionUpdate::SubagentUpdate(SubagentUpdate::new(of.to_owned()).state(state)),
        )
    }

    /// `s-child`, `s-other` and `s-grandchild`.
    fn names(&self) -> (String, String, String) {
        let s = &self.s;
        (child_of(s), format!("{s}-other"), format!("{s}-grandchild"))
    }

    /// `subagents`.
    fn delegate(&self) -> agent_client_protocol::Result<()> {
        let Self { cx, session, s, .. } = self;
        let (child, _, _) = self.names();
        self.announce(
            s,
            SubagentUpdate::new(child.clone())
                .title("Test investigator")
                .description("Investigates the failing tests.")
                .capabilities(cancellable())
                .cwd(std::path::PathBuf::from("/project/.worktrees/child"))
                .additional_directories(Vec::new()),
        )?;
        let task = "Find out why the tests fail.";
        tell(
            cx,
            s,
            SessionUpdate::SessionMessage(
                SessionMessage::new("to-child")
                    .recipient_session_id(SessionId::new(child.as_str()))
                    .content(vec![text(task)]),
            ),
        )?;
        tell(
            cx,
            &child,
            SessionUpdate::SessionMessage(
                SessionMessage::new("from-parent")
                    .sender_session_id((*session).clone())
                    .recipient_session_id(SessionId::new(child.as_str()))
                    .sender_message_id(MessageId::new("to-child")),
            ),
        )?;
        for piece in ["Find out ", "why the tests fail."] {
            tell(
                cx,
                &child,
                SessionUpdate::SessionMessageChunk(SessionMessageChunk::new("from-parent", text(piece))),
            )?;
        }
        tell(
            cx,
            s,
            SessionUpdate::SessionMessage(
                SessionMessage::new("to-child").recipient_message_id(MessageId::new("from-parent")),
            ),
        )?;
        self.state(s, &child, running())?;
        self.work()
    }

    /// The rest of `subagents`: the child works, announces its own, reports back; all idle.
    fn work(&self) -> agent_client_protocol::Result<()> {
        let Self { cx, session, s, .. } = self;
        let (child, other, grandchild) = self.names();
        tell(cx, &child, message("Looking", "child-msg-1"))?;
        tell(cx, &child, message(" closer", "child-msg-1"))?;
        tell(
            cx,
            &child,
            SessionUpdate::ToolCall(
                ToolCall::new("call-1", "Run the tests")
                    .kind(ToolKind::Execute)
                    .status(ToolCallStatus::Completed),
            ),
        )?;
        tell(
            cx,
            &child,
            SessionUpdate::PlanUpdate(PlanUpdate::new(PlanUpdateContent::items(
                "plan-1",
                vec![PlanEntry::new(
                    "Fix the test",
                    PlanEntryPriority::High,
                    PlanEntryStatus::InProgress,
                )],
            ))),
        )?;
        self.announce(&child, SubagentUpdate::new(grandchild.clone()).title("Helper"))?;
        tell(cx, &grandchild, message("Deep", "grandchild-msg-1"))?;
        self.announce(s, SubagentUpdate::new(other.clone()).title("Other").state(running()))?;
        let usage =
            |used, cost| SessionUpdate::UsageUpdate(UsageUpdate::new(used, 200_000).cost(Cost::new(cost, "USD")));
        tell(cx, &grandchild, usage(1_000, 0.10))?;
        tell(cx, &child, usage(2_000, 0.30))?;
        tell(cx, s, usage(50_000, 1.20))?;
        tell(
            cx,
            &child,
            SessionUpdate::AvailableCommandsUpdate(agent_client_protocol::v1::schema::AvailableCommandsUpdate::new(
                vec![agent_client_protocol::v1::schema::AvailableCommand::new(
                    "echo",
                    "Say it again",
                )],
            )),
        )?;
        tell(
            cx,
            &child,
            SessionUpdate::SessionMessage(
                SessionMessage::new("to-parent")
                    .recipient_session_id((*session).clone())
                    .content(vec![text("Found it.")]),
            ),
        )?;
        tell(
            cx,
            s,
            SessionUpdate::SessionMessage(
                SessionMessage::new("from-child")
                    .sender_session_id(SessionId::new(child.as_str()))
                    .recipient_session_id((*session).clone())
                    .sender_message_id(MessageId::new("to-parent"))
                    .content(vec![text("Found it.")]),
            ),
        )?;
        tell(
            cx,
            s,
            SessionUpdate::ToolCall(
                ToolCall::new("delegate-1", "Delegate")
                    .kind(ToolKind::Other)
                    .status(ToolCallStatus::Completed)
                    .content(vec![ToolCallContent::from(SessionReference::new(child.clone()))]),
            ),
        )?;
        self.state(&child, &grandchild, idle(IdleStopReason::EndTurn))?;
        self.state(s, &child, idle(IdleStopReason::EndTurn))?;
        let failed = agent_client_protocol::v1::schema::Error::new(-32000, "Authentication required");
        self.state(s, &other, idle(ErrorStopReason::new().error(failed).into()))?;
        self.say("Delegated")?;
        Ok(())
    }

    /// `subagent-ask`.
    async fn ask(&self) -> agent_client_protocol::Result<()> {
        let Self { cx, s, asked, .. } = self;
        let (child, _, _) = self.names();
        self.announce(s, SubagentUpdate::new(child.clone()).title("Asker").state(running()))?;
        self.state(s, &child, StateUpdate::RequiresAction(RequiresActionStateUpdate::new()))?;
        let child_id = SessionId::new(child.as_str());
        let permission = cx.send_request(permission_request(&child_id)).block_task().await?;
        self.state(s, &child, running())?;
        let question = if forms(asked.client.as_ref()) {
            self.state(s, &child, StateUpdate::RequiresAction(RequiresActionStateUpdate::new()))?;
            let answer = cx
                .send_request(elicitation(
                    &json!({ "sessionId": child }),
                    &json!({ "properties": { "why": { "type": "string" } } }),
                ))
                .block_task()
                .await?;
            self.state(s, &child, running())?;
            super::action_said(&answer)
        } else {
            "not asked".to_owned()
        };
        self.state(s, &child, idle(IdleStopReason::EndTurn))?;
        self.say(&format!(
            "child permission {}, question {question}",
            outcome_said(&permission.outcome)
        ))?;
        Ok(())
    }

    /// `subagent-wait`.
    async fn wait(&self) -> agent_client_protocol::Result<StopReason> {
        let Self { cx, s, asked, .. } = self;
        let (child, other, _) = self.names();
        self.announce(
            s,
            SubagentUpdate::new(child.clone())
                .title("Cancellable")
                .capabilities(cancellable())
                .state(running()),
        )?;
        self.announce(
            s,
            SubagentUpdate::new(other.clone())
                .title("Not cancellable")
                .state(running()),
        )?;
        tell(
            cx,
            &child,
            SessionUpdate::ToolCall(
                ToolCall::new("call-1", "Run the tests")
                    .kind(ToolKind::Execute)
                    .status(ToolCallStatus::InProgress),
            ),
        )?;
        self.state(s, &child, StateUpdate::RequiresAction(RequiresActionStateUpdate::new()))?;
        let permission = cx.send_request(permission_request(&SessionId::new(child.as_str())));
        let stop = tokio::select! {
            () = asked.subagents.child_cancelled.notified() => StopReason::EndTurn,
            () = asked.cancelled.notified() => StopReason::Cancelled,
        };
        // The work stopped: the child is idle, cancelled, whoever cancelled it.
        self.state(s, &child, idle(IdleStopReason::Cancelled))?;
        let outcome = outcome_said(&permission.block_task().await?.outcome);
        let who = if stop == StopReason::Cancelled {
            "parent"
        } else {
            "child"
        };
        self.say(&format!("{who} cancelled, permission {outcome}"))?;
        Ok(stop)
    }

    /// `subagent-misbehave`.
    async fn misbehave(&self) -> agent_client_protocol::Result<()> {
        let Self { cx, s, .. } = self;
        let (child, _, _) = self.names();
        let (early, ghost) = (format!("{s}-early"), format!("{s}-ghost"));
        tell(cx, &early, message("too early", "early-msg-1"))?;
        self.announce(s, SubagentUpdate::new(early.clone()).title("Early"))?;
        tell(cx, &early, message("after", "early-msg-2"))?;
        self.announce(s, SubagentUpdate::new(child.clone()).title("Mine"))?;
        tell(
            cx,
            &early,
            SessionUpdate::SubagentUpdate(SubagentUpdate::new(child.clone()).title("Stolen")),
        )?;
        tell(
            cx,
            s,
            SessionUpdate::SubagentUpdate(SubagentUpdate::new(s.clone()).title("Myself")),
        )?;
        tell(
            cx,
            &early,
            SessionUpdate::SubagentUpdate(SubagentUpdate::new(s.clone()).title("Cycle")),
        )?;
        tell(cx, &ghost, message("boo", "ghost-msg-1"))?;
        let outcome = cx
            .send_request(permission_request(&SessionId::new(ghost.as_str())))
            .block_task()
            .await?
            .outcome;
        tell(cx, &child, message("mine", "child-msg-1"))?;
        self.say(&format!("misbehaved, ghost permission {}", outcome_said(&outcome)))?;
        Ok(())
    }

    /// `subagent-late`.
    async fn late(&self) -> agent_client_protocol::Result<()> {
        let Self { cx, s, asked, .. } = self;
        let (child, _, _) = self.names();
        self.announce(
            s,
            SubagentUpdate::new(child.clone())
                .title("Late")
                .capabilities(cancellable())
                .state(running()),
        )?;
        asked.subagents.child_cancelled.notified().await;
        // Sent as if before the cancel was read: the child still asks.
        self.state(s, &child, StateUpdate::RequiresAction(RequiresActionStateUpdate::new()))?;
        let permission = cx
            .send_request(permission_request(&SessionId::new(child.as_str())))
            .block_task()
            .await?;
        self.state(s, &child, idle(IdleStopReason::Cancelled))?;
        self.say(&format!("late permission {}", outcome_said(&permission.outcome)))?;
        Ok(())
    }

    /// `subagent-team`.
    fn team(&self) -> agent_client_protocol::Result<()> {
        let failed =
            ErrorStopReason::new().error(agent_client_protocol::v1::schema::Error::new(-32000, "Out of credit"));
        let waits = StateUpdate::RequiresAction(RequiresActionStateUpdate::new());
        let team = [
            ("Read the cache", running()),
            ("Write the tests", running()),
            ("Update the docs", running()),
            ("Check the licences", running()),
            ("Publish a draft", waits),
            ("List the callers", idle(IdleStopReason::EndTurn)),
            ("Measure the reads", idle(failed.into())),
        ];
        for (at, (title, state)) in team.into_iter().enumerate() {
            let child = format!("{}-team-{}", self.s, at + 1);
            let mut update = SubagentUpdate::new(child.clone()).title(title).state(state);
            if at == 0 {
                update = update.capabilities(cancellable());
            }
            self.announce(&self.s, update)?;
            // The first has one step done, the second none yet.
            if at < 2 {
                let steps = ["Find the reads", "Follow one", "Say what it keeps"];
                let entries = steps.into_iter().enumerate().map(|(step, content)| {
                    let status = match step + at {
                        0 => PlanEntryStatus::Completed,
                        1 => PlanEntryStatus::InProgress,
                        _ => PlanEntryStatus::Pending,
                    };
                    PlanEntry::new(content, PlanEntryPriority::Medium, status)
                });
                tell(
                    self.cx,
                    &child,
                    SessionUpdate::PlanUpdate(PlanUpdate::new(PlanUpdateContent::items("plan-1", entries.collect()))),
                )?;
            }
        }
        self.say("The team works")
    }

    /// `subagent-team-done`.
    fn team_done(&self) -> agent_client_protocol::Result<()> {
        for at in 1..=5 {
            self.state(&self.s, &format!("{}-team-{at}", self.s), idle(IdleStopReason::EndTurn))?;
        }
        self.say("The team is done")
    }

    /// `subagent-flood <n>`.
    fn flood(&self, n: usize) -> agent_client_protocol::Result<()> {
        let s = &self.s;
        for i in 1..=n {
            self.announce(s, SubagentUpdate::new(format!("{s}-flood-{i}")).title("Flood"))?;
        }
        self.say("flooded")
    }

    /// `subagents-again`.
    fn again(&self) -> agent_client_protocol::Result<()> {
        let s = &self.s;
        let (child, _, _) = self.names();
        self.announce(
            s,
            SubagentUpdate::new(child.clone())
                .capabilities(cancellable())
                .state(running()),
        )?;
        self.say("again")?;
        Ok(())
    }

    /// `subagent-claim <claimed>`.
    fn claim(&self, claimed: &str) -> agent_client_protocol::Result<()> {
        let Self { cx, s, .. } = self;
        self.announce(s, SubagentUpdate::new(claimed.to_owned()).title("Claimed"))?;
        tell(cx, claimed, message("claimed", "claimed-msg-1"))?;
        self.say("claimed")?;
        Ok(())
    }
}

/// What resuming `session` tells with [`super::Options::subagents_at_resume`]: before the answer,
/// its child and grandchild announced again, ancestors first, without capabilities or state, and
/// the grandchild saying `Resumed`.
pub fn before_resume(
    cx: &ConnectionTo<Client>,
    subagents: &Subagents,
    session: &str,
) -> agent_client_protocol::Result<()> {
    let child = child_of(session);
    let grandchild = format!("{session}-grandchild");
    subagents.known(&child);
    subagents.known(&grandchild);
    tell(
        cx,
        session,
        SessionUpdate::SubagentUpdate(SubagentUpdate::new(child.clone()).title("Test investigator")),
    )?;
    tell(
        cx,
        &child,
        SessionUpdate::SubagentUpdate(SubagentUpdate::new(grandchild.clone()).title("Helper")),
    )?;
    tell(cx, &grandchild, message("Resumed", "grandchild-resume-msg"))
}

/// After the answer: the child running and cancellable again.
pub fn after_resume(cx: &ConnectionTo<Client>, session: &str) -> agent_client_protocol::Result<()> {
    tell(
        cx,
        session,
        SessionUpdate::SubagentUpdate(
            SubagentUpdate::new(child_of(session))
                .capabilities(cancellable())
                .state(running()),
        ),
    )
}
