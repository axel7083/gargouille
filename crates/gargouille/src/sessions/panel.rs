//! A session's tab: what the agent is doing, the conversation, and the composer. Several views
//! may show the same [`SessionModel`]; this one draws it and calls the engine.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::{Engine, Error};
use gargouille_model::ItemKey;
use gargouille_model::agent::{
    PermissionAnswer, QuestionAnswer, RequestId, SessionAbout, SessionState, SessionStatus, ToolCallContent,
};
use gargouille_ui::{
    AgentStatus, Alert, AlertVariant, Button, ButtonVariant, Composer, ComposerEvent, ComposerState, ComposerStatus,
    Conversation, IconName, Label, MessageScrollerState, QuestionEvent, QuestionFormState, Toolbar,
    tokens::{ControlSize, Space, Width},
};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Entity, Role, SharedString, Subscription, Task, TestSupportExt as _, Window, div};

use super::conversation::{self, ConvRow};
use super::{SessionAction, act, agent_state, explain};
use crate::state::{Bridge, SessionModel};
use crate::text;

/// The largest tool call body read to show it in the conversation; larger ones are not shown.
const BODY_SHOWN: u64 = 256 * 1024;

/// The tab of one session.
pub struct SessionPanel {
    engine: Arc<Engine>,
    bridge: Entity<Bridge>,
    model: Entity<SessionModel>,
    scroller: Entity<MessageScrollerState>,
    composer: Entity<ComposerState>,
    rows: Rc<Vec<ConvRow>>,
    context: Rc<conversation::Context>,
    agent: SharedString,
    forms: HashMap<RequestId, Entity<QuestionFormState>>,
    bodies: HashMap<i64, ToolCallContent>,
    /// Bodies asked for, by entry and its last change.
    bodies_asked: HashSet<(i64, i64)>,
    refused: HashMap<RequestId, SharedString>,
    /// The prompt sent, until its turn ends.
    prompting: Option<Task<()>>,
    /// An answer, a cancel or a resume on its way.
    acting: Option<Task<()>>,
    /// Bodies being read.
    reading: Vec<Task<()>>,
    error: Option<SharedString>,
    /// Why it cannot be resumed, once tried.
    not_resumable: Option<SharedString>,
    subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for SessionPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SessionPanel")
            .field("rows", &self.rows.len())
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl SessionPanel {
    /// A tab on `model`, whose agent is called `agent`.
    pub fn new(
        bridge: &Entity<Bridge>,
        model: Entity<SessionModel>,
        agent: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let engine = Arc::clone(bridge.read(cx).engine());
        let home = about(&model, cx);
        let placeholder: SharedString = if agent.is_empty() {
            // Not read yet: named once it is, but the field keeps this.
            text("session.composer.placeholder_unknown").to_string().into()
        } else if let Some(key) = &home {
            rust_i18n::t!(
                "session.composer.placeholder_about",
                agent = agent,
                item = crate::state::reference(key)
            )
        } else {
            rust_i18n::t!("session.composer.placeholder", agent = agent)
        }
        .into_owned()
        .into();
        let composer = cx.new(|cx| {
            let state = ComposerState::new(placeholder, window, cx);
            match home.clone() {
                Some(home) => state.home(home),
                None => state,
            }
        });
        let scroller = cx.new(|cx| MessageScrollerState::new(0, cx));
        let subscriptions = vec![
            cx.observe_in(&model, window, |panel, _, window, cx| panel.model_changed(window, cx)),
            cx.subscribe(&composer, |panel, _, event: &ComposerEvent, cx| match event {
                ComposerEvent::Send(prompt) => panel.send(prompt.text.clone(), cx),
                ComposerEvent::Stop => panel.cancel(cx),
            }),
            // Scrolled to the top: the entries before are read.
            cx.observe(&scroller, |panel, scroller, cx| {
                if scroller.read(cx).logical_scroll_top().item_ix == 0 {
                    panel.model.update(cx, SessionModel::load_before);
                }
            }),
        ];
        let context = Rc::new(conversation::Context {
            agent: agent.clone(),
            home,
            panel: cx.entity().downgrade(),
            bodies: HashMap::new(),
            refused: HashMap::new(),
        });
        let mut panel = Self {
            engine,
            bridge: bridge.clone(),
            model,
            scroller,
            composer,
            rows: Rc::new(Vec::new()),
            context,
            agent,
            forms: HashMap::new(),
            bodies: HashMap::new(),
            bodies_asked: HashSet::new(),
            refused: HashMap::new(),
            prompting: None,
            acting: None,
            reading: Vec::new(),
            error: None,
            not_resumable: None,
            subscriptions,
        };
        panel.model_changed(window, cx);
        panel
    }

    /// The session shown.
    #[must_use]
    pub fn model(&self) -> &Entity<SessionModel> {
        &self.model
    }

    /// Its composer.
    #[must_use]
    pub fn composer(&self) -> &Entity<ComposerState> {
        &self.composer
    }

    /// Whether a turn runs: the agent said so, or a prompt was sent and its turn has not ended
    /// (the agent may not have said it runs yet).
    fn running(&self, cx: &Context<Self>) -> bool {
        self.prompting.is_some() || matches!(self.model.read(cx).state(), Some(SessionState::Running))
    }

    /// The model changed: the rows are built again, and the scroller told which changed.
    fn model_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.agent.is_empty() {
            self.name_agent(cx);
        }
        let (entries, key) = {
            let model = self.model.read(cx);
            (model.entries().to_vec(), model.key())
        };
        // A form per question: created here, with the window, never while drawing.
        for entry in &entries {
            if let gargouille_model::agent::Entry::Question { question, .. } = &entry.entry
                && !self.forms.contains_key(&question.id)
            {
                let form = cx.new(|cx| QuestionFormState::new(question.clone(), window, cx));
                let id = question.id;
                self.subscriptions
                    .push(cx.subscribe(&form, move |panel, _, QuestionEvent::Answer(answer), cx| {
                        panel.answer_question(id, answer.clone(), cx);
                    }));
                self.forms.insert(id, form);
            }
        }
        // Tool calls' bodies, read once shown (again when the call changed).
        for entry in &entries {
            let small = entry.body_bytes.is_some_and(|bytes| bytes <= BODY_SHOWN);
            if matches!(entry.entry, gargouille_model::agent::Entry::ToolCall(_))
                && small
                && self.bodies_asked.insert((entry.seq, entry.updated_at.0))
            {
                let (seq, read) = (entry.seq, self.engine.tool_call_content(key, entry.seq));
                self.reading.push(cx.spawn(async move |panel, cx| {
                    if let Ok(Some(body)) = read.await {
                        let _ = panel.update(cx, |panel, cx| {
                            panel.bodies.insert(seq, body);
                            panel.refresh_context(cx);
                            panel.rebuild_rows(cx);
                        });
                    }
                }));
            }
        }
        if self.reading.len() > 64 {
            self.reading.drain(..32);
        }
        self.rebuild_rows(cx);
        // Everything fits on screen: the entries before are read too.
        if self.scroller.read(cx).logical_scroll_top().item_ix == 0 {
            self.model.update(cx, SessionModel::load_before);
        }
    }

    /// Names the agent once the session and the agents are read.
    fn name_agent(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.model.read(cx).summary().map(|summary| summary.agent.clone()) else {
            return;
        };
        let list = self.bridge.read(cx).sessions().read(cx);
        let name = list
            .agents()
            .iter()
            .find(|agent| agent.id == id)
            .map_or(id, |agent| agent.name.clone());
        self.agent = name.into();
        self.refresh_context(cx);
    }

    /// A body read or an answer refused: the rows draw it, at their new height.
    fn refresh_context(&mut self, cx: &mut Context<Self>) {
        self.context = Rc::new(conversation::Context {
            agent: self.agent.clone(),
            home: self.context.home.clone(),
            panel: self.context.panel.clone(),
            bodies: self.bodies.clone(),
            refused: self.refused.clone(),
        });
        self.scroller.update(cx, |scroller, cx| scroller.remeasure(cx));
    }

    fn rebuild_rows(&mut self, cx: &mut Context<Self>) {
        let running = self.running(cx);
        let model = self.model.read(cx);
        let rows = conversation::rows(
            model.entries(),
            model.more_before(),
            model.paging(),
            running,
            &self.forms,
        );
        if let Some((range, count)) = conversation::splice(&self.rows, &rows) {
            self.scroller
                .update(cx, |scroller, cx| scroller.splice(range, count, cx));
        }
        // Bodies and refusals change rows that compare equal: draw again.
        self.rows = Rc::new(rows);
        cx.notify();
    }

    /// Sends `prompt` to the agent.
    pub fn send(&mut self, prompt: String, cx: &mut Context<Self>) {
        let key = self.model.read(cx).key();
        let turn = self.engine.prompt_text(key, prompt);
        self.error = None;
        self.prompting = Some(cx.spawn(async move |panel, cx| {
            let ended = turn.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.prompting = None;
                if let Err(error) = ended {
                    panel.error = Some(explain(&error));
                }
                panel.rebuild_rows(cx);
            });
        }));
        self.scroller.update(cx, |scroller, cx| scroller.scroll_to_end(cx));
        self.rebuild_rows(cx);
    }

    /// Asks the agent to end its turn.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        let key = self.model.read(cx).key();
        let cancelled = self.engine.cancel_turn(key);
        self.acting = Some(cx.spawn(async move |panel, cx| {
            let outcome = cancelled.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.acting = None;
                if let Err(error) = outcome {
                    panel.error = Some(explain(&error));
                }
                cx.notify();
            });
        }));
    }

    /// Reattaches the session to its agent.
    pub fn resume(&mut self, cx: &mut Context<Self>) {
        let key = self.model.read(cx).key();
        let resumed = self.engine.resume_session(key);
        self.error = None;
        self.acting = Some(cx.spawn(async move |panel, cx| {
            let outcome = resumed.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.acting = None;
                match outcome {
                    Ok(()) => panel.not_resumable = None,
                    Err(Error::NotResumable { why, .. }) => {
                        panel.not_resumable = Some(
                            rust_i18n::t!("session.not_resumable", why = why.to_string())
                                .into_owned()
                                .into(),
                        );
                    }
                    Err(error) => panel.error = Some(explain(&error)),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Answers permission request `request`.
    pub fn answer_permission(&mut self, request: RequestId, answer: PermissionAnswer, cx: &mut Context<Self>) {
        let answered = self.engine.answer_permission(request, answer);
        self.answering(request, answered, cx);
    }

    /// Answers question `request` (checked by its form first).
    pub fn answer_question(&mut self, request: RequestId, answer: QuestionAnswer, cx: &mut Context<Self>) {
        let answered = self.engine.answer_question(request, answer);
        self.answering(request, answered, cx);
    }

    /// Waits for an answer to reach the agent; what refused it shows under the request.
    fn answering(&mut self, request: RequestId, answered: gargouille_engine::Handle<()>, cx: &mut Context<Self>) {
        self.refused.remove(&request);
        self.acting = Some(cx.spawn(async move |panel, cx| {
            let outcome = answered.await;
            let _ = panel.update(cx, |panel, cx| {
                panel.acting = None;
                if let Err(error) = outcome {
                    let said: SharedString = match &error {
                        Error::InvalidAnswer(problems) => problems
                            .iter()
                            .map(ToString::to_string)
                            .collect::<Vec<_>>()
                            .join("\n")
                            .into(),
                        Error::UnknownRequest(_) => text("session.request.gone"),
                        error => explain(error),
                    };
                    panel.refused.insert(request, said);
                }
                panel.refresh_context(cx);
                panel.rebuild_rows(cx);
            });
        }));
    }

    fn composer_status(&self, cx: &mut Context<Self>) -> ComposerStatus {
        let model = self.model.read(cx);
        let status = model.summary().map(|summary| summary.status);
        match status {
            Some(SessionStatus::Detached | SessionStatus::Closed) => {
                let reason = self.not_resumable.clone().unwrap_or_else(|| {
                    text(if status == Some(SessionStatus::Closed) {
                        "session.closed"
                    } else {
                        "session.detached"
                    })
                });
                let action = self.not_resumable.is_none().then(|| {
                    Button::new("session-resume", text("session.resume"))
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Sm)
                        .loading(self.acting.is_some())
                        .on_click(cx.listener(|panel, _, _, cx| panel.resume(cx)))
                        .into_any_element()
                });
                ComposerStatus::Unavailable { reason, action }
            }
            _ if self.rows.iter().any(ConvRow::waits)
                || matches!(model.state(), Some(SessionState::RequiresAction)) =>
            {
                ComposerStatus::Waiting(rust_i18n::t!("session.waiting", agent = self.agent).into_owned().into())
            }
            _ if self.running(cx) => ComposerStatus::Working,
            _ => ComposerStatus::Ready,
        }
    }

    fn render_toolbar(&self, cx: &mut Context<Self>) -> Toolbar {
        let model = self.model.read(cx);
        let summary = model.summary();
        let status = summary.map_or(SessionStatus::Open, |summary| summary.status);
        // A prompt sent runs before its agent says so.
        let state = match model.state() {
            Some(SessionState::RequiresAction) => model.state().cloned(),
            _ if self.running(cx) => Some(SessionState::Running),
            state => state.cloned(),
        };
        let (state, label) = agent_state(status, state.as_ref(), false);
        let done = summary.is_some_and(|summary| summary.done_at.is_some());
        let open = summary.is_some_and(|summary| summary.status == SessionStatus::Open);
        let place = summary.map(|summary| format!("{} · {}", self.agent, summary.folder.display()));
        let title: SharedString = summary.map_or_else(String::new, crate::state::session_title).into();
        let (engine, key) = (Arc::clone(&self.engine), model.key());
        let act = |id: &'static str, icon: IconName, label: SharedString, action: SessionAction| {
            let (engine, title) = (Arc::clone(&engine), title.clone());
            Button::icon(id, icon, label)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |_, window, cx| act(&engine, key, title.clone(), done, action, window, cx))
        };
        let mut toolbar = Toolbar::new("session-toolbar", text("session.toolbar"))
            .start(AgentStatus::new("session-state", state, label))
            .when_some(place, |toolbar, place| {
                toolbar.start(Label::secondary(place).id("session-place").truncate())
            })
            .end(act(
                "session-rename",
                IconName::FilePen,
                text("session.rename"),
                SessionAction::Rename,
            ))
            .end(act(
                "session-done",
                if done { IconName::Undo2 } else { IconName::Check },
                text(if done { "session.not_done" } else { "session.done" }),
                SessionAction::ToggleDone,
            ));
        if open {
            toolbar = toolbar.end(act(
                "session-close",
                IconName::CircleX,
                text("session.close"),
                SessionAction::Close,
            ));
        }
        toolbar.end(act(
            "session-delete",
            IconName::Trash,
            text("session.delete"),
            SessionAction::Delete,
        ))
    }

    /// The turn's end, when it failed or stopped short: why.
    fn turn_problem(&self, cx: &Context<Self>) -> Option<SharedString> {
        match self.model.read(cx).state()? {
            SessionState::Idle { error: Some(error), .. } => Some(error.message.clone().into()),
            _ => None,
        }
    }
}

/// The item `model`'s session is about.
fn about(model: &Entity<SessionModel>, cx: &Context<SessionPanel>) -> Option<ItemKey> {
    match model.read(cx).summary()?.about.as_ref()? {
        SessionAbout::Item(key) => Some(key.clone()),
    }
}

impl Render for SessionPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (rows, context) = (Rc::clone(&self.rows), Rc::clone(&self.context));
        let conversation = Conversation::new(
            "session-conversation",
            &self.scroller,
            text("session.jump"),
            move |index, window, cx| match rows.get(index) {
                Some(row) => conversation::render(row, &context, window, cx),
                None => div().into_any_element(),
            },
        );
        let model_error = self.model.read(cx).error().cloned();
        let problems: Vec<SharedString> = [model_error, self.error.clone(), self.turn_problem(cx)]
            .into_iter()
            .flatten()
            .collect();
        let status = self.composer_status(cx);
        let composer = Composer::new(
            "session-composer",
            &self.composer,
            rust_i18n::t!("session.composer.label", agent = self.agent).into_owned(),
            text("session.composer.send"),
            text("session.composer.stop"),
        )
        .status(status);
        div()
            .id("session-panel")
            .test_support()
            .role(Role::Region)
            .aria_label(text("session.panel"))
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_toolbar(cx))
            .child(div().flex_1().min_h_0().child(conversation))
            .child(
                div()
                    .w_full()
                    .max_w(Width::Reading)
                    .mx_auto()
                    .px(Space::Xl)
                    .pb(Space::Md)
                    .flex()
                    .flex_col()
                    .gap(Space::Xs)
                    .children(problems.into_iter().enumerate().map(|(index, problem)| {
                        Alert::new(("session-problem", index), AlertVariant::Destructive, problem)
                    }))
                    .child(composer),
            )
    }
}
