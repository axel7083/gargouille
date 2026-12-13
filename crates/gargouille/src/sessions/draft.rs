//! A new session's tab before its first message: a draft (#693). It costs nothing: no agent
//! runs, no folder is made, nothing is stored; closing it leaves nothing. Its first message starts
//! the session ([`Engine::start_with_message`]) with the agent chosen (the default one until the
//! user chooses) in a new scratch folder under the root Settings names, linked to the items it
//! was opened with; then its tab shows the session ([`DraftEvent::Started`]). When the session
//! cannot start, why is said and the message stays in the composer as it was written (its
//! mentions items still); while it starts, nothing more is sent, and what is written meanwhile
//! follows into the session's composer. Closed while its session
//! starts, the start stops and leaves nothing: the draft's wait on it goes with the draft, and a
//! session that started meanwhile is not kept ([`Started`]).
//!
//! Where it works is chosen under its composer, with its agent ([`super::workplace`]): a scratch
//! folder until the user picks one of their clones or a repository to clone, and then a new
//! worktree or the clone itself. Nothing is made before the first message: a repository not
//! cloned is cloned then.

use std::sync::Arc;

use gargouille_engine::{Engine, Started};
use gargouille_model::ItemKey;
use gargouille_model::agent::{Attachment, ConfiguredAgent, FirstMessage, SessionDraft, StartOptions};
use gargouille_ui::tokens::{Space, Width};
use gargouille_ui::{
    Alert, AlertVariant, Composer, ComposerEvent, ComposerState, ComposerStatus, ConversationStart, DocumentHead,
    IconName, Prompt, SearchListEvent, SearchListState,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Context, Entity, EventEmitter, Role, SharedString, Subscription, Task, TestSupportExt as _,
    Window, div,
};

use super::attachments::{Attachments, AttachmentsChanged};
use super::workplace::{self, Checkout, Place, WorkIn};
use super::{Reads, conversation_start, explain, start_picker_label};
use crate::settings::Settings;
use crate::state::{Bridge, ChoicesRead, RepositoryChoices};
use crate::text;

/// What a draft tells its tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftEvent {
    /// Its first message started the session: [`DraftPanel::take_started`] gives it.
    Started,
    /// The user asked for Settings › Agents, from its agent picker.
    AgentsSettings,
}

/// A session started from a draft, for its tab to show.
#[derive(Debug)]
pub struct DraftStarted {
    /// The session, and its first turn going on: deleted unless its tab keeps it
    /// ([`Started::keep`]).
    pub started: Started,
    /// Its agent's name.
    pub agent: SharedString,
}

/// A new session's tab before its first message.
pub struct DraftPanel {
    bridge: Entity<Bridge>,
    engine: Arc<Engine>,
    composer: Entity<ComposerState>,
    /// What the user attached to the first message: kept until the session started.
    attachments: Entity<Attachments>,
    /// The agent the user chose in its picker; the default one until they do.
    agent: Option<String>,
    /// The items its agent reads with the first message, linked to the session; each removable.
    items: Vec<ItemKey>,
    /// The settings: where its scratch folder is made, read when it is.
    settings: Entity<Settings>,
    /// Where it works, chosen under its composer: a scratch folder until the user picks another.
    place: Place,
    /// How it works in a repository: a new worktree until the user says.
    checkout: Checkout,
    /// The field its places are found in, and what is typed there.
    places: Entity<SearchListState>,
    query: SharedString,
    /// The places it can work in, as the bridge reads them.
    choices: Entity<RepositoryChoices>,
    /// The start its first message asked for, until it answers.
    starting: Option<Task<()>>,
    /// The repository being cloned for it, while it is.
    cloning: Option<String>,
    /// The session started, until its tab takes it.
    started: Option<DraftStarted>,
    /// Why the session did not start.
    error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<DraftEvent> for DraftPanel {}

impl std::fmt::Debug for DraftPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DraftPanel")
            .field("agent", &self.agent)
            .field("items", &self.items)
            .field("starting", &self.starting.is_some())
            .finish_non_exhaustive()
    }
}

impl DraftPanel {
    /// A draft whose agent reads `items` with its first message, its scratch folder made under
    /// the root `settings` names when it is sent.
    pub fn new(
        bridge: &Entity<Bridge>,
        settings: Entity<Settings>,
        items: Vec<ItemKey>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let engine = Arc::clone(bridge.read(cx).engine());
        let composer = cx.new(|cx| ComposerState::new(placeholder(None, bridge, cx), window, cx));
        let list = bridge.read(cx).sessions().clone();
        let attachments = cx.new(|_| Attachments::default());
        let choices = bridge.update(cx, |bridge, cx| bridge.repository_choices(cx));
        let places = cx.new(|cx| SearchListState::new(text("workplace.placeholder"), window, cx));
        let subscriptions = vec![
            cx.subscribe_in(
                &places,
                window,
                |draft, _, event: &SearchListEvent, _, cx| match event {
                    SearchListEvent::Query(query) => {
                        draft.query = query.clone();
                        cx.notify();
                    }
                    SearchListEvent::Confirm(at) => draft.choose_place(*at, cx),
                    SearchListEvent::Dismiss => {}
                },
            ),
            cx.observe(&choices, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &composer,
                window,
                |draft, _, event: &ComposerEvent, window, cx| match event {
                    ComposerEvent::Send(prompt) => draft.send(prompt, window, cx),
                    ComposerEvent::Attach(attached) => {
                        let attached = attached.clone();
                        draft
                            .attachments
                            .update(cx, |attachments, cx| attachments.attach(attached, cx));
                    }
                    ComposerEvent::Stop => {}
                },
            ),
            cx.subscribe(&attachments, |_, _, AttachmentsChanged, cx| cx.notify()),
            // The agents, once read, are named in it.
            cx.observe_in(&list, window, |draft, _, window, cx| {
                draft.refresh_placeholder(window, cx);
            }),
        ];
        Self {
            bridge: bridge.clone(),
            engine,
            composer,
            attachments,
            agent: None,
            items,
            settings,
            place: Place::default(),
            checkout: Checkout::default(),
            places,
            query: SharedString::default(),
            choices,
            starting: None,
            cloning: None,
            started: None,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// What went wrong, said under it: the start, else the file chooser.
    fn problem(&self, cx: &App) -> Option<SharedString> {
        self.error
            .clone()
            .or_else(|| self.attachments.read(cx).error().cloned())
    }

    /// Its composer.
    #[must_use]
    pub fn composer(&self) -> &Entity<ComposerState> {
        &self.composer
    }

    /// Nothing done in it yet: no item to read, nothing written, no start asked.
    #[must_use]
    pub fn untouched(&self, cx: &App) -> bool {
        self.items.is_empty()
            && self.place == Place::Scratch
            && self.starting.is_none()
            && self.composer.read(cx).is_empty(cx)
            && self.attachments.read(cx).pending().is_empty()
    }

    /// The session its first message started, for its tab to show; once.
    pub fn take_started(&mut self) -> Option<DraftStarted> {
        self.started.take()
    }

    /// Names in the placeholder the agent it starts with, as known now.
    fn refresh_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = placeholder(self.agent.as_deref(), &self.bridge, cx);
        let input = self.composer.read(cx).input().clone();
        input.update(cx, |input, cx| input.set_placeholder(placeholder, window, cx));
        cx.notify();
    }

    /// The agent it starts with: `id`, chosen in its picker.
    fn choose_agent(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        // While its session starts, its agent is decided.
        if self.starting.is_some() {
            return;
        }
        self.agent = Some(id);
        // Why the last one could not start is no longer what holds.
        self.error = None;
        self.refresh_placeholder(window, cx);
    }

    /// The places found for what is typed in its picker, in its order.
    fn found(&self, cx: &App) -> Vec<Place> {
        match self.choices.read(cx).read() {
            ChoicesRead::Read(choices) => workplace::found(choices, &self.query),
            ChoicesRead::Reading | ChoicesRead::Failed(_) => workplace::found(&[], &self.query),
        }
    }

    /// Where it works: the place at `at` among those found, chosen in its picker.
    fn choose_place(&mut self, at: usize, cx: &mut Context<Self>) {
        // While its session starts, where it starts is decided.
        if self.starting.is_some() {
            return;
        }
        if let Some(place) = self.found(cx).into_iter().nth(at) {
            self.place = place;
            // Why the last one could not start is no longer what holds.
            self.error = None;
            cx.notify();
        }
    }

    /// How it works in a repository: `checkout`, chosen under its composer.
    fn choose_checkout(&mut self, checkout: Checkout, cx: &mut Context<Self>) {
        if self.starting.is_some() {
            return;
        }
        self.checkout = checkout;
        self.error = None;
        cx.notify();
    }

    /// Leaves `item` out of what its agent reads: nothing exists yet, nothing else changes.
    fn leave_out(&mut self, item: &ItemKey, cx: &mut Context<Self>) {
        self.items.retain(|kept| kept != item);
        cx.notify();
    }

    /// The first message: the session starts with it. The composer keeps it until the session
    /// started, then the message leaves it (what was written after it stays); while it starts the
    /// composer says so and sends nothing more. Refused, it stays as it was written.
    fn send(&mut self, prompt: &Prompt, window: &mut Window, cx: &mut Context<Self>) {
        // The composer sends nothing while the session starts: this is a refusal all the same.
        if self.starting.is_some() {
            return;
        }
        // What keeps an attachment from going is known before any agent starts (Send is
        // blocked then: should a message reach here, it is refused, said why).
        if let Some(refusal) = self.attachments.read(cx).refusal(None, prompt.text.len()) {
            self.error = Some(refusal);
            cx.notify();
            return;
        }
        let agent = {
            let list = self.bridge.read(cx).sessions().read(cx);
            agent_to_start(list.agents(), self.agent.as_deref()).cloned()
        };
        let agent = match agent {
            Ok(agent) => agent,
            Err(said) => {
                self.error = Some(said);
                cx.notify();
                return;
            }
        };
        let mut items = self.items.clone();
        for item in &prompt.items {
            if !items.contains(item) {
                items.push(item.clone());
            }
        }
        let work = workplace::work_in(&self.place, self.checkout, self.settings.read(cx).sessions_root(cx));
        let options = StartOptions {
            links: self.items.clone(),
            ..StartOptions::default()
        };
        let sent: Vec<Attachment> = self
            .attachments
            .read(cx)
            .pending()
            .iter()
            .map(|pending| pending.attachment().clone())
            .collect();
        let message = FirstMessage {
            text: prompt.text.clone(),
            attachments: sent.clone(),
            items,
        };
        let engine = Arc::clone(&self.engine);
        let (id, name) = (agent.id, SharedString::from(agent.name));
        let prompt = prompt.clone();
        self.error = None;
        self.cloning = match &work {
            WorkIn::AfterCloning { repository, .. } => Some(repository.clone()),
            WorkIn::Now(_) => None,
        };
        self.starting = Some(cx.spawn_in(window, async move |draft, cx| {
            // A repository not cloned yet is cloned first, where the user keeps their clones:
            // closed meanwhile, the draft starts nothing (the clone stays, among their clones).
            let workplace = workplace::workplace_of(&engine, work).await;
            let outcome = match workplace {
                Ok(workplace) => {
                    let _ = draft.update(cx, |draft, cx| {
                        draft.cloning = None;
                        cx.notify();
                    });
                    let start = engine.start_with_message(
                        SessionDraft {
                            agent: id,
                            workplace,
                            options,
                        },
                        message,
                    );
                    start.await.map_err(|error| explain(&error))
                }
                Err(why) => Err(why),
            };
            let _ = draft.update_in(cx, |draft, window, cx| {
                draft.starting = None;
                draft.cloning = None;
                match outcome {
                    Ok(started) => {
                        draft
                            .composer
                            .update(cx, |composer, cx| composer.accept(&prompt, window, cx));
                        // What was sent leaves; what was attached meanwhile stays.
                        draft.attachments.update(cx, |attachments, cx| {
                            let rest: Vec<_> = attachments
                                .take(cx)
                                .into_iter()
                                .filter(|pending| !sent.contains(pending.attachment()))
                                .collect();
                            attachments.put_back(rest, cx);
                        });
                        draft.started = Some(DraftStarted { started, agent: name });
                        cx.emit(DraftEvent::Started);
                    }
                    // Refused: the message stays in the composer as it was written.
                    Err(why) => draft.error = Some(why),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
}

/// The composer's placeholder: asking agent `chosen` (or the default one), once the agents are
/// read.
fn placeholder(chosen: Option<&str>, bridge: &Entity<Bridge>, cx: &App) -> SharedString {
    let list = bridge.read(cx).sessions().read(cx);
    match list.agent_for(chosen) {
        Some(agent) => rust_i18n::t!("session.composer.placeholder", agent = agent.name)
            .into_owned()
            .into(),
        None => text("session.composer.placeholder_unknown"),
    }
}

/// The agent a draft starts with, among `agents`: `chosen`, else the default one; why not when
/// the agents are not read yet, none is configured, or it is not installed.
fn agent_to_start<'a>(
    agents: &'a [ConfiguredAgent],
    chosen: Option<&str>,
) -> Result<&'a ConfiguredAgent, SharedString> {
    // Gargouille's own agents are always configured: none is that they are not read yet.
    if agents.is_empty() {
        return Err(text("start.agent.loading"));
    }
    match crate::state::agent_for(agents, chosen) {
        Some(agent) if agent.installed => Ok(agent),
        Some(agent) => Err(rust_i18n::t!("session.error.not_installed", command = agent.command)
            .into_owned()
            .into()),
        None => Err(text("session.new.no_agent")),
    }
}

impl DraftPanel {
    /// Its tab's head, as a session's says its agent and where it works: the agent it starts
    /// with, then where it will run and, in a repository, how.
    pub fn head(&self, head: DocumentHead, cx: &App) -> DocumentHead {
        let agent = start_picker_label(self.bridge.read(cx).sessions().read(cx).agents(), self.agent.as_deref());
        let head = head.part(IconName::Bot, agent);
        let head = match &self.place {
            Place::Scratch => head.part(IconName::Folder, self.place.name()),
            place => head.part(IconName::FolderGit2, place.name()),
        };
        match workplace::checkout_in(&self.place, self.checkout) {
            Some(Checkout::NewWorktree) => head.part(IconName::GitBranchPlus, text("workplace.worktree.new")),
            // As the session's head says it once started.
            Some(Checkout::Local) => head.part(IconName::GitBranch, text("session.details.in_clone")),
            None => head,
        }
    }

    /// Where it works and how, after its agent under its composer.
    fn workplace_settings(&self, start: ConversationStart, cx: &mut Context<Self>) -> ConversationStart {
        let found = self.found(cx);
        let retrying = self.choices.clone();
        let settings = self.settings.read(cx);
        let setup = settings.setup();
        let source = |connection: &str| {
            settings
                .connection(connection)
                .and_then(|connection| setup.kind(&connection.kind))
                .map(|kind| kind.identity())
        };
        let shown = workplace::Shown {
            home: setup.home.as_deref(),
            source: &source,
        };
        let place = workplace::place_setting(
            "draft-place",
            &self.place,
            &self.places,
            (&found, &self.query),
            self.choices.read(cx).read(),
            move |_, cx| retrying.update(cx, |choices, cx| choices.refresh(cx)),
            &shown,
        );
        let start = start.setting(place);
        match workplace::checkout_in(&self.place, self.checkout) {
            Some(checkout) => {
                let draft = cx.entity().downgrade();
                start.setting(workplace::checkout_setting(
                    "draft-worktree",
                    checkout,
                    workplace::worktree_possible(&self.place),
                    move |chosen, _, cx| {
                        let _ = draft.update(cx, |draft, cx| draft.choose_checkout(chosen, cx));
                    },
                ))
            }
            None => start,
        }
    }
}

impl Render for DraftPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let agent = self
            .bridge
            .read(cx)
            .sessions()
            .read(cx)
            .agent_for(self.agent.as_deref())
            .map(|agent| SharedString::from(agent.name.clone()));
        let composer_label: SharedString = match &agent {
            Some(agent) => rust_i18n::t!("session.composer.label", agent = agent)
                .into_owned()
                .into(),
            None => text("start.composer"),
        };
        let status = match (&self.cloning, &self.starting) {
            (Some(repository), _) => ComposerStatus::Progress(
                rust_i18n::t!("session.draft.cloning", repository = repository)
                    .into_owned()
                    .into(),
            ),
            (None, Some(_)) => ComposerStatus::Progress(text("session.draft.starting")),
            (None, None) => ComposerStatus::Ready,
        };
        let list = self.bridge.read(cx).sessions().clone();
        let (choosing, to_settings) = (cx.entity().downgrade(), cx.entity().downgrade());
        let agent_setting = super::agent_setting(
            "draft-agent",
            list,
            self.agent.clone(),
            move |id, window, cx| {
                let _ = choosing.update(cx, |draft, cx| draft.choose_agent(id, window, cx));
            },
            move |_, cx| {
                let _ = to_settings.update(cx, |_, cx| cx.emit(DraftEvent::AgentsSettings));
            },
            cx,
        );
        let composer = Composer::new(
            "draft-composer",
            &self.composer,
            composer_label,
            text("session.composer.send"),
            text("session.composer.stop"),
        )
        .hint(text("session.composer.hint"))
        .status(status);
        let written = self.composer.read(cx).input().read(cx).value().len();
        // What the user attached comes first, before the items the agent reads.
        let composer = super::attachments::attach_to(composer, &self.attachments, None, written, "draft-attach", cx);
        let bridge = self.bridge.read(cx);
        let start = conversation_start(
            "draft-start",
            super::start::items_label(bridge, &self.items),
            composer,
            Reads {
                items: &self.items,
                chips: "draft-chip",
            },
            bridge,
            |key| cx.listener(move |draft, _: &ClickEvent, _, cx| draft.leave_out(&key, cx)),
            cx,
        )
        .settings_label(text("session.draft.settings"))
        .setting(agent_setting);
        let start = self.workplace_settings(start, cx);
        div()
            .id("draft-panel")
            .test_support()
            .role(Role::Region)
            .aria_label(text("session.draft.panel"))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .child(super::start::start_column("draft-start-column", Vec::new(), start)),
            )
            .child(
                div()
                    .w_full()
                    .max_w(Width::Reading)
                    .mx_auto()
                    .px(Space::Xl)
                    .pb(Space::Md)
                    // Found by its id and named by its words: the design system's alert is neither.
                    .children(self.problem(cx).map(|problem| {
                        div()
                            .id("draft-problem")
                            .test_support()
                            .role(Role::Alert)
                            .aria_label(problem.clone())
                            .child(Alert::new("draft-problem-alert", AlertVariant::Destructive, problem))
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, installed: bool, is_default: bool) -> ConfiguredAgent {
        ConfiguredAgent {
            id: id.into(),
            name: id.into(),
            command: format!("{id}-acp"),
            installed,
            is_default,
            built_in: false,
            provider: None,
            outdated_sessions: 0,
        }
    }

    #[test]
    fn a_draft_starts_with_the_agent_chosen_else_the_default_or_says_why_not() {
        let agents = [agent("one", true, false), agent("two", true, true)];
        assert_eq!(agent_to_start(&agents, None).map(|agent| agent.id.as_str()), Ok("two"));
        let missing = [agent("one", true, false), agent("two", false, true)];
        assert_eq!(
            agent_to_start(&missing, None).map(|agent| agent.id.as_str()),
            Err(SharedString::from("two-acp is not installed."))
        );
        assert_eq!(
            agent_to_start(&[], None).map(|agent| agent.id.as_str()),
            Err(text("start.agent.loading")),
            "not read yet: not \"choose an agent\""
        );
        assert_eq!(
            agent_to_start(&agents, Some("one")).map(|agent| agent.id.as_str()),
            Ok("one")
        );
    }
}
