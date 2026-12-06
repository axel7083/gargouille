//! The item panel: an item's header, what can be done with it, and its details as sections.

use gargouille_engine::{ItemView, Origin};
use gargouille_model::{CheckConclusion, CheckStatus, MergeStatus, ReviewState, Section};
use gargouille_ui::{Card, ItemIcon, StateTag};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, Sizable as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, ElementId, Entity, Role, SharedString, Subscription, Task, TestSupportExt as _, Window, div,
};

use crate::state::{Bridge, ItemModel};
use crate::text;

/// What starting a session about an item does.
type WorkHandler = std::rc::Rc<dyn Fn(&gargouille_model::ItemKey, &mut Window, &mut gpui_kit::App)>;

/// The panel showing one item. Several panels may show the same [`ItemModel`].
pub struct ItemPanel {
    bridge: Entity<Bridge>,
    model: Entity<ItemModel>,
    /// "Work on this with an agent".
    on_work: Option<WorkHandler>,
    /// The write in flight (done, reopen): dropping the panel cancels waiting for it.
    pending: Option<Task<()>>,
    /// What the last write said went wrong.
    error: Option<SharedString>,
    _model: Subscription,
}

impl std::fmt::Debug for ItemPanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemPanel")
            .field("pending", &self.pending.is_some())
            .field("error", &self.error)
            .finish_non_exhaustive()
    }
}

impl ItemPanel {
    /// A panel on `model`.
    pub fn new(bridge: Entity<Bridge>, model: Entity<ItemModel>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            bridge,
            model,
            on_work: None,
            pending: None,
            error: None,
            _model: observe,
        }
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

    /// The item shown.
    #[must_use]
    pub fn model(&self) -> &Entity<ItemModel> {
        &self.model
    }

    /// Marks the item done, or takes it out of done.
    pub fn toggle_done(&mut self, cx: &mut Context<Self>) {
        let model = self.model.read(cx);
        let Some(view) = model.view() else { return };
        let (key, done) = (model.key().clone(), view.row.done);
        let engine = std::sync::Arc::clone(self.bridge.read(cx).engine());
        self.error = None;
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

    fn render_header(&self, view: &ItemView, cx: &mut Context<Self>) -> impl IntoElement {
        let item = &view.row.item;
        let done = view.row.done;
        let url = item.url.clone();
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(ItemIcon::new(item.item_type, item.state))
                    .child(Label::new(item.title.clone()).id("item-title").text_lg())
                    .child(StateTag::new(
                        "item-state",
                        item.state,
                        text(&format!("state.{}", item.state.as_str())),
                    )),
            )
            .child(gargouille_ui::Label::secondary(item.key.to_string()).id("item-key"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("item-done")
                            .label(if done { text("item.reopen") } else { text("item.done") })
                            .small()
                            .loading(self.pending.is_some())
                            .when(!done, |button| button.primary())
                            .on_click(cx.listener(|panel, _, _, cx| panel.toggle_done(cx))),
                    )
                    .child(
                        Button::new("item-open")
                            .label(text("item.open"))
                            .small()
                            .ghost()
                            .on_click(move |_, _, cx| cx.open_url(&url)),
                    )
                    .children(self.on_work.clone().map(|handler| {
                        let key = item.key.clone();
                        Button::new("item-work")
                            .label(text("item.work"))
                            .small()
                            .ghost()
                            .on_click(move |_, window, cx| handler(&key, window, cx))
                    })),
            )
            .children(self.error.clone().map(|error| {
                Label::new(error)
                    .id("item-error")
                    .text_sm()
                    .text_color(cx.theme().danger)
            }))
    }
}

impl Render for ItemPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let model = self.model.read(cx);
        let view = model.view().cloned();
        let load_error = model.error().cloned();
        let body: AnyElement = match &view {
            None => gargouille_ui::Label::secondary(load_error.unwrap_or_else(|| text("item.loading")))
                .id("item-loading")
                .into_any_element(),
            Some(view) => div()
                .flex()
                .flex_col()
                .gap_4()
                .child(self.render_header(view, cx))
                .children(
                    view.sections
                        .iter()
                        .flatten()
                        .enumerate()
                        .map(|(ix, section)| section_card(ix, section)),
                )
                .children(load_error.map(|error| gargouille_ui::Label::secondary(error).id("item-details-error")))
                .into_any_element(),
        };
        div()
            .id("item-panel")
            .test_support()
            .role(Role::Region)
            .aria_label(text("item.panel"))
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .child(body)
    }
}

/// The description lines shown; the rest is in the browser.
const DESCRIPTION_LINES: usize = 40;

/// A section as a card: the same components for every source.
fn section_card(ix: usize, section: &Section) -> Card {
    let (title, lines): (&str, Vec<SharedString>) = match section {
        Section::Facts(facts) => (
            "section.facts",
            facts
                .iter()
                .map(|fact| format!("{}: {}", fact.label, fact.value).into())
                .collect(),
        ),
        Section::Merge(merge) => ("section.merge", vec![merge_line(&merge.status)]),
        Section::Reviews(reviews) => (
            "section.reviews",
            reviews
                .iter()
                .map(|review| format!("{} · {}", review.reviewer, review_state(review.state)).into())
                .collect(),
        ),
        Section::Checks(checks) => (
            "section.checks",
            checks
                .iter()
                .map(|check| format!("{} · {}", check.name, check_state(check.status, check.conclusion)).into())
                .collect(),
        ),
        Section::Discussion(comments) => (
            "section.discussion",
            comments
                .iter()
                .map(|comment| {
                    let body: String = comment
                        .body
                        .lines()
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(160)
                        .collect();
                    format!("{}: {body}", comment.author).into()
                })
                .collect(),
        ),
        // Shown as plain text, as written; long descriptions are cut, the browser has the rest.
        Section::Description(text) => (
            "section.description",
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .take(DESCRIPTION_LINES)
                .map(|line| SharedString::from(line.to_owned()))
                .collect(),
        ),
        Section::Links(links) => (
            "section.links",
            links.iter().map(|link| link.key.to_string().into()).collect(),
        ),
    };
    let title = text(title);
    let empty = lines.is_empty();
    Card::new(ElementId::NamedInteger("section".into(), ix as u64))
        .label(title.clone())
        .child(Label::new(title).text_sm().font_semibold())
        .children(lines.into_iter().map(|line| Label::new(line).text_sm()))
        .when(empty, |card| {
            card.child(gargouille_ui::Label::secondary(text("section.empty")))
        })
}

fn merge_line(status: &MergeStatus) -> SharedString {
    match status {
        MergeStatus::Blocked(reason) => format!("{} ({reason})", text("merge.blocked")).into(),
        MergeStatus::Clean => text("merge.clean"),
        MergeStatus::Unstable => text("merge.unstable"),
        MergeStatus::Behind => text("merge.behind"),
        MergeStatus::Conflicts => text("merge.conflicts"),
        MergeStatus::Draft => text("merge.draft"),
        MergeStatus::Checking => text("merge.checking"),
    }
}

fn review_state(state: ReviewState) -> SharedString {
    text(match state {
        ReviewState::Requested => "review.requested",
        ReviewState::Commented => "review.commented",
        ReviewState::Approved => "review.approved",
        ReviewState::ChangesRequested => "review.changes_requested",
        ReviewState::Dismissed => "review.dismissed",
    })
}

fn check_state(status: CheckStatus, conclusion: Option<CheckConclusion>) -> SharedString {
    text(match (status, conclusion) {
        (CheckStatus::Queued, _) => "check.queued",
        (CheckStatus::InProgress, _) => "check.running",
        (CheckStatus::Completed, Some(CheckConclusion::Success)) => "check.success",
        (CheckStatus::Completed, Some(CheckConclusion::Skipped | CheckConclusion::Neutral)) => "check.skipped",
        (CheckStatus::Completed, Some(CheckConclusion::Cancelled)) => "check.cancelled",
        (CheckStatus::Completed, _) => "check.failure",
    })
}
