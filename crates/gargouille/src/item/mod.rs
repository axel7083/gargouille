//! The item panel: an item's header, what can be done with it, and its details as sections,
//! drawn with the design system's item components. It sits in the margin of a tab's page, beside
//! the conversation, under the items linked to it.
//!
//! What can be done is what the item's source offers ([`ItemView::actions`]): each action is
//! performed through the engine (logged) after a click, the outward ones once confirmed; the item
//! is read again after it, and the margin says how it went.

mod actions;
mod sections;

use gargouille_engine::{BriefOutcome, Engine, ItemView, Origin};
use gargouille_model::{Action, ItemState, ItemType, Section, SourceIdentity, Timestamp};
use gargouille_ui::tokens::{ControlSize, Space};
use gargouille_ui::{
    Alert, AlertDialog, AlertVariant, Brief, Button, ButtonVariant, CommentEditor, CommentEditorEvent,
    CommentEditorState, IconName, ItemHeader, ItemMark, Label, LabelTag, StateTag, open_alert_dialog,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, Hsla, Role, SharedString, Subscription, Task, TestSupportExt as _, Window, div,
};

use crate::state::{Bridge, ItemModel};
use crate::text;
use actions::{ActionShown, Place};
use sections::{Extras, Part, TimeShown};
pub(crate) use sections::{full_time, short_time};

/// The items `view` links, each with how it relates ("fixes"), in the source's order.
#[must_use]
pub fn links(view: &ItemView) -> Vec<(gargouille_model::ItemKey, SharedString)> {
    view.sections
        .iter()
        .flatten()
        .filter_map(|section| match section {
            Section::Links(links) => Some(links),
            _ => None,
        })
        .flatten()
        .map(|link| (link.key.clone(), sections::relation_word(link.relation)))
        .collect()
}

/// `url` when it is a page on the web (`http` or `https`): the only links opened, or given to
/// an agent.
#[must_use]
pub fn web_url(url: &str) -> Option<SharedString> {
    sections::web_url(url)
}

/// Things to ask about `view` before a conversation starts, as the translation keys of their
/// words: reviewing a change, why its checks fail when one did, what is left, the discussion
/// summed up when there is one.
#[must_use]
pub fn suggestions(view: &ItemView) -> Vec<&'static str> {
    let sections = view.sections.as_deref().unwrap_or_default();
    let change = matches!(view.row.item.item_type, ItemType::PullRequest | ItemType::MergeRequest);
    let failed = sections.iter().any(|section| match section {
        Section::Checks(checks) => checks
            .iter()
            .any(|check| sections::check_state(check.status, check.conclusion) == gargouille_ui::CheckState::Failure),
        _ => false,
    });
    let discussed = sections
        .iter()
        .any(|section| matches!(section, Section::Discussion(comments) if !comments.is_empty()));
    [
        (failed, "start.suggest.checks"),
        (change, "start.suggest.review"),
        (true, "start.suggest.left"),
        (discussed, "start.suggest.sum_up"),
    ]
    .into_iter()
    .filter_map(|(shown, key)| shown.then_some(key))
    .collect()
}

/// What starting a session about an item does.
type WorkHandler = std::rc::Rc<dyn Fn(&gargouille_model::ItemKey, &mut Window, &mut gpui_kit::App)>;

/// The source shown when the item's kind is not configured any more: no mark.
const NO_SOURCE: SourceIdentity = SourceIdentity {
    id: "unknown",
    name: "",
    mark: b"<svg xmlns='http://www.w3.org/2000/svg'/>",
    color_light: 0,
    color_dark: 0,
};

/// The colour of a label its source gives none: a neutral grey (a value of the data).
const NO_COLOR: Hsla = Hsla {
    h: 0.,
    s: 0.,
    l: 0.6,
    a: 1.,
};

/// What a panel shows of its item.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Shows {
    /// All of it: its head, what can be done with it, its sections.
    #[default]
    Whole,
    /// A view's preview of it, on top of the margin: its head, "Start a session" and "Open",
    /// × closing the preview.
    PreviewHead,
    /// A view's preview of it, under its head: its description and its details.
    PreviewBody,
}

/// What closes a preview.
type CloseHandler = std::rc::Rc<dyn Fn(&mut Window, &mut gpui_kit::App)>;

/// The panel showing one item. Several panels may show the same [`ItemModel`].
pub struct ItemPanel {
    bridge: Entity<Bridge>,
    model: Entity<ItemModel>,
    /// Where the item comes from, for its mark.
    source: SourceIdentity,
    /// The item, in the words its components take; redone when the model changes.
    shown: Option<Shown>,
    /// "Work on this with an agent".
    on_work: Option<WorkHandler>,
    /// What a click on its reference does: open it in a tab of its own.
    on_reference: Option<WorkHandler>,
    /// Its links are listed above it, in the margin: not again as a section.
    links_on_top: bool,
    /// What it shows of the item.
    shows: Shows,
    /// What closes it, as a view's preview.
    on_close: Option<CloseHandler>,
    /// Facts its view knows of the item, after its own: why it is there, its board's column.
    view_facts: Vec<(SharedString, SharedString)>,
    /// The write in flight (done, reopen): dropping the panel cancels waiting for it.
    pending: Option<Task<()>>,
    /// What the last write said went wrong.
    error: Option<SharedString>,
    /// Where a comment is written.
    editor: Entity<CommentEditorState>,
    /// The action in flight: one at a time; dropping the panel cancels waiting for it.
    writing: Option<Task<()>>,
    /// What the last action did.
    notice: Option<SharedString>,
    /// Held while it is shown: its running checks are read again.
    watch: Option<gargouille_engine::DetailsWatch>,
    /// While it is shown, redraws it every second a check runs: how long it has run.
    ticking: Option<Task<()>>,
    _model: Subscription,
    _editor: Subscription,
}

impl std::fmt::Debug for ItemPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemPanel")
            .field("pending", &self.pending.is_some())
            .field("error", &self.error)
            .field("writing", &self.writing.is_some())
            .field("notice", &self.notice)
            .finish_non_exhaustive()
    }
}

/// An item, in the words and states its header and sections take.
#[derive(Debug, Clone)]
struct Shown {
    item_type: ItemType,
    state: ItemState,
    reference: SharedString,
    title: SharedString,
    state_word: SharedString,
    /// Its page, when it is on the web.
    url: Option<SharedString>,
    /// Who opened it, and what it wants.
    byline: Option<SharedString>,
    created: Option<TimeShown>,
    labels: Vec<(SharedString, Hsla)>,
    done: bool,
    parts: Vec<Part>,
    /// What its source lets a click do.
    actions: Vec<ActionShown>,
    /// What the model wrote of it, when it did.
    brief: Option<BriefShown>,
}

/// `text`, unless there is nothing in it: a brief's empty body or why is left out, not drawn as an
/// empty line.
fn non_empty(text: &str) -> Option<SharedString> {
    (!text.trim().is_empty()).then(|| SharedString::from(text.to_owned()))
}

/// What the user accepted of a brief with a click (the brief, the outcome): recorded once the
/// write it asks for starts, not when it is cancelled or refused.
type Accepting = Option<(i64, BriefOutcome)>;

/// An item's brief, in the words its card takes.
#[derive(Debug, Clone)]
struct BriefShown {
    /// Its id, for what the user does with it.
    id: i64,
    title: SharedString,
    body: Option<SharedString>,
    why: Option<SharedString>,
    /// When it was written: "brief · 20 min ago".
    meta: SharedString,
    /// Who sees it and who wrote it.
    provenance: SharedString,
    /// What it suggests, each as the panel offers it.
    actions: Vec<(SuggestedShown, bool)>,
}

/// A suggested action, as a click does it.
#[derive(Debug, Clone)]
enum SuggestedShown {
    /// The item's own Done.
    Done,
    /// An action of its source, as the panel offers it.
    Action(ActionShown),
}

impl SuggestedShown {
    fn label(&self) -> SharedString {
        match self {
            Self::Done => text("item.done"),
            Self::Action(action) => action.label.clone(),
        }
    }

    /// Its name, recorded when it is clicked.
    fn name(&self) -> &'static str {
        match self {
            Self::Done => Action::MarkDone.name(),
            Self::Action(action) => action.actions.first().map_or("", Action::name),
        }
    }
}

impl BriefShown {
    /// The brief of `view`'s item, when the model wrote one: its suggestions those of `offered`
    /// (what the panel offers now) they name, a suggestion it no longer offers left out.
    fn new(view: &ItemView, offered: &[ActionShown], now: Timestamp) -> Option<Self> {
        let brief = view.row.brief.as_ref()?;
        let written = brief.written.as_ref()?;
        let actions = brief
            .actions
            .iter()
            .filter_map(|suggested| {
                let shown = if suggested.actions == [Action::MarkDone] {
                    (!view.row.done).then_some(SuggestedShown::Done)
                } else {
                    offered
                        .iter()
                        .find(|shown| shown.actions == suggested.actions && !shown.disabled)
                        .cloned()
                        .map(SuggestedShown::Action)
                }?;
                Some((shown, suggested.primary))
            })
            .collect();
        Some(Self {
            id: brief.id,
            title: written.title.clone().into(),
            body: non_empty(&written.body),
            why: non_empty(&written.why),
            meta: rust_i18n::t!("brief.meta", time = short_time(brief.at, now))
                .into_owned()
                .into(),
            provenance: rust_i18n::t!("brief.provenance", model = written.model.as_str())
                .into_owned()
                .into(),
            actions,
        })
    }
}

impl Shown {
    fn new(view: &ItemView, engine: &Engine, now: Timestamp) -> Self {
        let item = &view.row.item;
        let sections = view.sections.as_deref().unwrap_or_default();
        let reference = engine.reference(&item.key);
        let actions = actions::shown(&view.actions, sections, &reference);
        Self {
            brief: BriefShown::new(view, &actions, now),
            item_type: item.item_type,
            state: item.state,
            actions,
            reference: reference.into(),
            title: item.title.clone().into(),
            state_word: text(&format!("state.{}", item.state.as_str())),
            url: sections::web_url(&item.url),
            byline: byline(item.author.as_deref(), sections),
            created: item.created_at.map(|at| TimeShown::new(at, now)),
            labels: item
                .labels
                .iter()
                .map(|label| {
                    let color = label.color.as_deref().and_then(color).unwrap_or(NO_COLOR);
                    (SharedString::from(label.name.clone()), color)
                })
                .collect(),
            done: view.row.done,
            parts: sections::parts(sections, engine, now),
        }
    }
}

/// "ada wants to merge cache into main" when the facts name the branches, "opened by ada"
/// otherwise; nothing without an author.
fn byline(author: Option<&str>, sections: &[Section]) -> Option<SharedString> {
    let author = author?;
    let fact = |names: [&str; 2]| {
        sections.iter().find_map(|section| match section {
            Section::Facts(facts) => facts
                .iter()
                .find(|fact| names.contains(&fact.label.as_str()))
                .map(|fact| fact.value.as_str()),
            _ => None,
        })
    };
    let line = if let (Some(head), Some(base)) = (fact(["head", "source"]), fact(["base", "target"])) {
        rust_i18n::t!("item.byline.change", author = author, head = head, base = base)
    } else {
        rust_i18n::t!("item.byline.opened", author = author)
    };
    Some(line.into_owned().into())
}

/// How a write went, said in the margin: announced as `role`, read by its words.
fn said(id: &'static str, role: Role, variant: AlertVariant, words: SharedString) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .role(role)
        .aria_label(words.clone())
        .child(Alert::new((gpui_kit::ElementId::from(id), "alert"), variant, words))
}

/// The colour of a label as its source writes it (`d73a4a`), grey when it gives none.
pub(crate) fn label_color(written: Option<&str>) -> Hsla {
    written.and_then(color).unwrap_or(NO_COLOR)
}

/// A label's colour as a source writes it (`d73a4a`, `#d73a4a`).
#[allow(
    clippy::disallowed_methods,
    reason = "a label's colour is the forge's, a value of the data that LabelTag takes, not a theme role"
)]
fn color(hex: &str) -> Option<Hsla> {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    u32::from_str_radix(hex, 16)
        .ok()
        .map(|value| gpui_kit::rgb(value).into())
}

impl ItemPanel {
    /// A panel on `model`, from `source` (`None` when its kind is not configured).
    pub fn new(
        bridge: Entity<Bridge>,
        model: Entity<ItemModel>,
        source: Option<SourceIdentity>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&model, |panel, _, cx| {
            panel.reshow(cx);
            cx.notify();
        });
        let home = model.read(cx).key().clone();
        let editor = cx.new(|cx| CommentEditorState::new(text("action.comment_placeholder"), window, cx).home(home));
        let submitted = cx.subscribe_in(&editor, window, |panel, _, event: &CommentEditorEvent, window, cx| {
            let CommentEditorEvent::Submit(body) = event;
            let comment = Action::Comment { body: body.clone() };
            panel.perform(
                vec![comment],
                text("action.done.comment"),
                Some(body.clone()),
                None,
                window,
                cx,
            );
        });
        let mut panel = Self {
            bridge,
            model,
            source: source.unwrap_or(NO_SOURCE),
            shown: None,
            on_work: None,
            on_reference: None,
            links_on_top: false,
            shows: Shows::Whole,
            on_close: None,
            view_facts: Vec::new(),
            pending: None,
            error: None,
            editor,
            writing: None,
            notice: None,
            watch: None,
            ticking: None,
            _model: observe,
            _editor: submitted,
        };
        panel.reshow(cx);
        panel
    }

    /// Offers "Work on this with an agent", which `handler` does (it starts a session about the
    /// item).
    #[must_use]
    pub fn on_work_with_agent(
        mut self,
        handler: impl Fn(&gargouille_model::ItemKey, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_work = Some(std::rc::Rc::new(handler));
        self
    }

    /// Opens the item in a tab of its own on a click on its reference, which `handler` does.
    #[must_use]
    pub fn on_reference(
        mut self,
        handler: impl Fn(&gargouille_model::ItemKey, &mut Window, &mut gpui_kit::App) + 'static,
    ) -> Self {
        self.on_reference = Some(std::rc::Rc::new(handler));
        self
    }

    /// Leaves its links out: the margin lists them above it.
    #[must_use]
    pub fn links_on_top(mut self, on_top: bool) -> Self {
        self.links_on_top = on_top;
        self
    }

    /// Shows the item as a view's preview does, on top of the margin: its head, "Start a
    /// session" ([`on_work_with_agent`](Self::on_work_with_agent)) and "Open"
    /// ([`on_reference`](Self::on_reference)), × doing `on_close`.
    #[must_use]
    pub fn preview_head(mut self, on_close: impl Fn(&mut Window, &mut gpui_kit::App) + 'static) -> Self {
        self.shows = Shows::PreviewHead;
        self.on_close = Some(std::rc::Rc::new(on_close));
        self
    }

    /// Shows the item as a view's preview does, under its head: its description, then its
    /// details with `facts` (what the view knows of it) after its own.
    #[must_use]
    pub fn preview_body(mut self, facts: Vec<(SharedString, SharedString)>) -> Self {
        self.shows = Shows::PreviewBody;
        self.view_facts = facts;
        self
    }

    /// Sets what its view knows of the item now, after its own facts.
    pub fn set_view_facts(&mut self, facts: Vec<(SharedString, SharedString)>, cx: &mut Context<Self>) {
        if self.view_facts != facts {
            self.view_facts = facts;
            cx.notify();
        }
    }

    /// The item shown.
    #[must_use]
    pub fn model(&self) -> &Entity<ItemModel> {
        &self.model
    }

    /// Maps the item, as it is now, to what its components take.
    fn reshow(&mut self, cx: &Context<Self>) {
        let engine = self.bridge.read(cx).engine();
        self.shown = self
            .model
            .read(cx)
            .view()
            .map(|view| Shown::new(view, engine, Timestamp::now()));
    }

    /// Whether it is on screen: while it is, its running checks are read again and how long they
    /// have run is redrawn every second; a while after it is not, they are left alone.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if shown == self.watch.is_some() {
            return;
        }
        if !shown {
            self.watch = None;
            self.ticking = None;
            return;
        }
        let key = self.model.read(cx).key().clone();
        self.watch = Some(self.bridge.read(cx).engine().watch_details(key));
        self.ticking = Some(cx.spawn(async move |panel, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                let ticked = panel.update(cx, |panel, cx| {
                    if panel.running() {
                        panel.reshow(cx);
                        cx.notify();
                    }
                });
                if ticked.is_err() {
                    break;
                }
            }
        }));
    }

    /// Whether something it shows moves with time: how long a running check has run.
    fn running(&self) -> bool {
        self.shown.as_ref().is_some_and(|shown| sections::ticks(&shown.parts))
    }

    /// Marks the item done, or takes it out of done.
    pub fn toggle_done(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let Some(view) = model.view() else { return };
        let (key, done) = (model.key().clone(), view.row.done);
        let engine = std::sync::Arc::clone(self.bridge.read(cx).engine());
        self.error = None;
        self.notice = None;
        self.pending = Some(cx.spawn(async move |panel, cx| {
            let outcome = if done {
                engine.reopen(key).await
            } else {
                engine.mark_done(key, Origin::Click).await
            };
            let _ = panel.update(cx, |panel, cx| {
                panel.pending = None;
                panel.error = outcome
                    .err()
                    .map(|error| text("item.write_failed").replace("{}", &error.to_string()).into());
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// The brief of its item, for the top of the conversation column, when the model wrote one:
    /// its suggested actions performed as the panel performs them (the outward ones asked
    /// first), 👍 and 👎 at its foot; what the user does with it is recorded.
    #[must_use]
    pub fn brief(panel: &Entity<Self>, cx: &gpui_kit::App) -> Option<Brief> {
        let shown = panel.read(cx).shown.as_ref()?.brief.clone()?;
        let rate = |up: bool| {
            let panel = panel.downgrade();
            move |_: &gpui_kit::ClickEvent, _: &mut Window, cx: &mut gpui_kit::App| {
                let _ = panel.update(cx, |panel, cx| panel.rate_brief(up, cx));
            }
        };
        let mut card = Brief::new("brief", text("brief.author"), shown.title.clone())
            .meta(shown.meta.clone())
            .when_some(shown.body.clone(), Brief::summary)
            .when_some(shown.why.clone(), Brief::why)
            .provenance(shown.provenance.clone())
            .rating(text("brief.up"), text("brief.down"), rate(true), rate(false));
        for (index, (suggested, primary)) in shown.actions.iter().enumerate() {
            let panel = panel.downgrade();
            let label = suggested.label();
            card = card.action(label, *primary, move |_, window, cx| {
                let _ = panel.update(cx, |panel, cx| panel.accept_brief(index, window, cx));
            });
        }
        Some(card)
    }

    /// The user clicked the brief's suggestion `index`: done as its button in the panel does it,
    /// recorded as accepted once its write starts.
    fn accept_brief(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(brief) = self.shown.as_ref().and_then(|shown| shown.brief.clone()) else {
            return;
        };
        let Some((suggested, _)) = brief.actions.get(index).cloned() else {
            return;
        };
        let accepted = (brief.id, BriefOutcome::Accepted(suggested.name().to_owned()));
        match suggested {
            SuggestedShown::Done => {
                // Done always starts its write.
                self.record(accepted.0, accepted.1, cx);
                self.toggle_done(cx);
            }
            SuggestedShown::Action(action) => self.act(&action, Some(accepted), window, cx),
        }
    }

    /// The user rated the brief: 👍 (`up`) or 👎.
    fn rate_brief(&mut self, up: bool, cx: &mut Context<Self>) {
        let Some(id) = self
            .shown
            .as_ref()
            .and_then(|shown| shown.brief.as_ref())
            .map(|brief| brief.id)
        else {
            return;
        };
        self.record(id, if up { BriefOutcome::Up } else { BriefOutcome::Down }, cx);
        self.notice = Some(text("brief.rated"));
        cx.notify();
    }

    /// Records `outcome` of brief `id`; a failure is only logged: it never stands in the way.
    fn record(&self, id: i64, outcome: BriefOutcome, cx: &mut Context<Self>) {
        let call = self.bridge.read(cx).engine().record_outcome(id, outcome);
        #[allow(
            clippy::disallowed_methods,
            reason = "one-shot engine call; a failure is logged, the user's click went on"
        )]
        cx.spawn(async move |_, _| {
            if let Err(error) = call.await {
                tracing::warn!("cannot record what was done with a brief: {error}");
            }
        })
        .detach();
    }

    /// Performs `action`'s writes, after asking when it is an outward one; `accepted` is recorded
    /// once they start.
    fn act(&mut self, action: &ActionShown, accepted: Accepting, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = action.confirm.clone() else {
            self.perform(action.actions.clone(), action.done.clone(), None, accepted, window, cx);
            return;
        };
        let panel = cx.entity().downgrade();
        let (verb, actions, done) = (action.label.clone(), action.actions.clone(), action.done.clone());
        open_alert_dialog(window, cx, move |_, _| {
            let (panel, actions, done, accepted) = (panel.clone(), actions.clone(), done.clone(), accepted.clone());
            let dialog = AlertDialog::new(
                confirm.title.clone(),
                confirm.description.clone(),
                verb.clone(),
                text("action.cancel"),
            )
            .on_confirm(move |window, cx| {
                let _ = panel.update(cx, |panel, cx| {
                    panel.perform(actions.clone(), done.clone(), None, accepted.clone(), window, cx);
                });
            });
            if confirm.destructive {
                dialog.destructive()
            } else {
                dialog
            }
        });
    }

    /// Performs `actions` at the item's source, in order, through the engine (each one logged);
    /// says `done` when they all were, or what the source refused, putting `unsent` (a
    /// comment's text) back in the editor; then reads the item again. What the user `accepted`
    /// of a brief is recorded once the writes start.
    fn perform(
        &mut self,
        actions: Vec<Action>,
        done: SharedString,
        unsent: Option<String>,
        accepted: Accepting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.writing.is_some() {
            // One at a time: what was written stays.
            if let Some(unsent) = unsent {
                self.restore(&unsent, window, cx);
            }
            return;
        }
        if let Some((brief, outcome)) = accepted {
            self.record(brief, outcome, cx);
        }
        let key = self.model.read(cx).key().clone();
        let engine = std::sync::Arc::clone(self.bridge.read(cx).engine());
        self.error = None;
        self.notice = None;
        self.writing = Some(cx.spawn_in(window, async move |panel, cx| {
            let mut outcome = Ok(());
            for action in actions {
                if let Err(error) = engine.perform(key.clone(), action, Origin::Click).await {
                    outcome = Err(error);
                    break;
                }
            }
            // Said at once; the actions wait for the item as its source has it now (the change
            // comes back through the bridge), or they would offer what it was.
            let _ = panel.update_in(cx, |panel, window, cx| {
                match outcome {
                    Ok(()) => panel.notice = Some(done),
                    Err(error) => {
                        panel.error = Some(text("item.action_failed").replace("{}", &error.to_string()).into());
                        if let Some(unsent) = unsent {
                            panel.restore(&unsent, window, cx);
                        }
                    }
                }
                cx.notify();
            });
            let refreshed = engine.refresh_details(key).await;
            let _ = panel.update(cx, |panel, cx| {
                panel.writing = None;
                if let Err(error) = refreshed
                    && panel.error.is_none()
                {
                    panel.error = Some(text("item.reread_failed").replace("{}", &error.to_string()).into());
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Puts `text` back in the comment editor, when it is empty.
    fn restore(&self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editor.read(cx).is_empty(cx) {
            return;
        }
        let input = self.editor.read(cx).input().clone();
        input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
    }

    /// The button of `action`: a tool with an icon in a section's title, a button elsewhere.
    fn action_button(&self, action: &ActionShown, cx: &mut Context<Self>) -> Button {
        let button = if action.place == Place::Checks {
            Button::icon(action.id.clone(), IconName::Repeat, action.label.clone()).variant(ButtonVariant::Ghost)
        } else if action.primary {
            Button::new(action.id.clone(), action.label.clone()).variant(ButtonVariant::Primary)
        } else {
            Button::new(action.id.clone(), action.label.clone())
        };
        let clicked = action.clone();
        button
            .size(ControlSize::Sm)
            .disabled(action.disabled || self.writing.is_some())
            .on_click(cx.listener(move |panel, _, window, cx| panel.act(&clicked, None, window, cx)))
    }

    /// Where each of `shown`'s actions goes: the header's are returned; a merge box's or the
    /// checks' join the header when the item has no such section.
    fn extras(&self, shown: &Shown, cx: &mut Context<Self>) -> (Vec<Button>, Extras) {
        let has = |wanted: fn(&Part) -> bool| shown.parts.iter().any(wanted);
        let (merge_box, checks) = (
            has(|part| matches!(part, Part::Merge(_))),
            has(|part| matches!(part, Part::Checks(_))),
        );
        let mut header = Vec::new();
        let mut extras = Extras::default();
        for action in &shown.actions {
            match action.place {
                Place::Editor => {
                    let label = text("action.comment");
                    extras.editor = Some(
                        CommentEditor::new("item-comment", &self.editor, label.clone(), label)
                            .hint(text("action.comment_hint"))
                            .into_any_element(),
                    );
                }
                Place::Merge if merge_box => extras.merge.push(self.action_button(action, cx).into_any_element()),
                Place::Checks if checks => extras.checks = Some(self.action_button(action, cx).into_any_element()),
                Place::Header | Place::Merge | Place::Checks => header.push(self.action_button(action, cx)),
            }
        }
        (header, extras)
    }

    fn render_header(&self, shown: &Shown, actions: Vec<Button>, cx: &mut Context<Self>) -> ItemHeader {
        let preview = self.shows == Shows::PreviewHead;
        let mark = ItemMark::new(shown.item_type, shown.state, self.source);
        let mut header = ItemHeader::new(
            if preview { "preview-header" } else { "item-header" },
            mark,
            shown.reference.clone(),
            shown.title.clone(),
        );
        // A preview says its state in its byline, as a list row does.
        if !preview {
            header = header.state(StateTag::new("item-state", shown.state, shown.state_word.clone()));
        }
        if let Some(handler) = self.on_reference.clone() {
            let key = self.model.read(cx).key().clone();
            header = header.on_reference(move |_, window, cx| handler(&key, window, cx));
        }
        // Only a page on the web opens: never what another scheme would start.
        if let Some(url) = shown.url.clone() {
            header = header.tool(
                Button::icon("item-open", IconName::ExternalLink, text("item.open"))
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            );
        }
        if shown.byline.is_some() || shown.created.is_some() {
            header = header.byline(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(Space::Xs)
                    .children(
                        shown
                            .byline
                            .clone()
                            .map(|line| Label::secondary(line).id("item-byline")),
                    )
                    .when(shown.byline.is_some() && shown.created.is_some(), |line| {
                        line.child(Label::secondary("·").id("item-byline-dot"))
                    })
                    .children(shown.created.as_ref().map(|created| created.element("item-created"))),
            );
        }
        for (index, (name, color)) in shown.labels.iter().enumerate() {
            header = header.label_tag(LabelTag::new(("item-label", index), name.clone(), *color));
        }
        if preview {
            return self.preview_actions(header, cx);
        }
        let done = shown.done;
        header = header.action(
            Button::new("item-done", if done { text("item.reopen") } else { text("item.done") })
                .variant(if done {
                    ButtonVariant::Outline
                } else {
                    ButtonVariant::Primary
                })
                .size(ControlSize::Sm)
                .loading(self.pending.is_some())
                .on_click(cx.listener(|panel, _, _, cx| panel.toggle_done(cx))),
        );
        for action in actions {
            header = header.action(action);
        }
        if let Some(handler) = self.on_work.clone() {
            let key = self.model.read(cx).key().clone();
            header = header.action(
                Button::new("item-work", text("item.work"))
                    .leading_icon(IconName::Sparkles)
                    .size(ControlSize::Sm)
                    .on_click(move |_, window, cx| handler(&key, window, cx)),
            );
        }
        header
    }
}

impl ItemPanel {
    /// A preview's head ends with × (closing it), and offers starting a session about the item
    /// and opening it in its tab.
    fn preview_actions(&self, mut header: ItemHeader, cx: &mut Context<Self>) -> ItemHeader {
        if let Some(close) = self.on_close.clone() {
            header = header.tool(
                Button::icon("preview-close", IconName::Close, text("views.preview.close"))
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm)
                    .on_click(move |_, window, cx| close(window, cx)),
            );
        }
        let key = self.model.read(cx).key().clone();
        if let Some(handler) = self.on_work.clone() {
            let key = key.clone();
            header = header.action(
                Button::new("preview-session", text("views.preview.session"))
                    .leading_icon(IconName::Bot)
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Sm)
                    .on_click(move |_, window, cx| handler(&key, window, cx)),
            );
        }
        if let Some(handler) = self.on_reference.clone() {
            header = header.action(
                Button::new("preview-open", text("views.preview.open"))
                    .size(ControlSize::Sm)
                    .on_click(move |_, window, cx| handler(&key, window, cx)),
            );
        }
        header
    }

    /// A preview's body: the item's description, then its details with the view's facts after
    /// its own.
    fn render_preview_body(&self, shown: &Shown) -> AnyElement {
        let mut parts: Vec<Part> = shown
            .parts
            .iter()
            .filter(|part| matches!(part, Part::Description(_) | Part::Facts(_)))
            .cloned()
            .collect();
        if !self.view_facts.is_empty() {
            match parts.iter_mut().find_map(|part| match part {
                Part::Facts(facts) => Some(facts),
                _ => None,
            }) {
                Some(facts) => facts.extend(self.view_facts.iter().cloned()),
                None => parts.push(Part::Facts(self.view_facts.clone())),
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(Space::Lg)
            .children(
                parts
                    .iter()
                    .enumerate()
                    .map(|(index, part)| sections::render(index, part, &mut Extras::default())),
            )
            .into_any_element()
    }
}

impl Render for ItemPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let load_error = self.model.read(cx).error().cloned();
        let body: AnyElement = match self.shown.clone() {
            // Its body shows once it is read: its head says it is loading.
            None if self.shows == Shows::PreviewBody => div().into_any_element(),
            // Not read (yet): its reference still opens it in its tab.
            None => {
                let key = self.model.read(cx).key().clone();
                let mark = ItemMark::new(sections::item_type_of(&key), ItemState::Unknown, self.source);
                let reference = self.bridge.read(cx).engine().reference(&key);
                let header = ItemHeader::new(
                    "item-header",
                    mark,
                    reference,
                    load_error.unwrap_or_else(|| text("item.loading")),
                );
                match self.on_reference.clone() {
                    Some(handler) => header.on_reference(move |_, window, cx| handler(&key, window, cx)),
                    None => header,
                }
                .into_any_element()
            }
            Some(shown) if self.shows == Shows::PreviewBody => self.render_preview_body(&shown),
            Some(shown) if self.shows == Shows::PreviewHead => {
                self.render_header(&shown, Vec::new(), cx).into_any_element()
            }
            Some(shown) => {
                let (actions, mut extras) = self.extras(&shown, cx);
                let parts: Vec<AnyElement> = shown
                    .parts
                    .iter()
                    .enumerate()
                    .filter(|(_, part)| !(self.links_on_top && matches!(part, Part::Links(_))))
                    .map(|(index, part)| sections::render(index, part, &mut extras))
                    .collect();
                // Nobody said anything yet: the discussion is its editor.
                let editor = extras
                    .editor
                    .take()
                    .map(|editor| sections::render_discussion(&[], Some(editor)));
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::Lg)
                    .child(self.render_header(&shown, actions, cx))
                    .children(
                        self.error
                            .clone()
                            .map(|error| said("item-error", Role::Alert, AlertVariant::Destructive, error)),
                    )
                    .children(
                        self.notice
                            .clone()
                            .map(|notice| said("item-action-result", Role::Status, AlertVariant::Success, notice)),
                    )
                    .children(parts)
                    .children(editor)
                    .children(load_error.map(|error| Label::secondary(error).id("item-details-error")))
                    .into_any_element()
            }
        };
        let id = match self.shows {
            Shows::Whole => "item-panel",
            Shows::PreviewHead => "preview-head",
            Shows::PreviewBody => "preview-body",
        };
        div()
            .id(id)
            .test_support()
            .role(Role::Region)
            .aria_label(text("item.panel"))
            .w_full()
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_text_of_a_brief_is_left_out() {
        assert_eq!(non_empty(""), None);
        assert_eq!(non_empty("  \n"), None);
        assert_eq!(
            non_empty("The lint fails."),
            Some(SharedString::from("The lint fails."))
        );
    }
}
