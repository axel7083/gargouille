//! The item panel: an item's header, what can be done with it, and its details as sections,
//! drawn with the design system's item components.

mod sections;

use gargouille_engine::{Engine, ItemView, Origin};
use gargouille_model::{ItemState, ItemType, Section, SourceIdentity, Timestamp};
use gargouille_ui::tokens::{ControlSize, Space};
use gargouille_ui::{
    Alert, AlertVariant, Button, ButtonVariant, IconName, ItemHeader, ItemMark, Label, LabelTag, StateTag,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Entity, Hsla, Role, SharedString, Subscription, Task, TestSupportExt as _, Window, div,
};

use crate::state::{Bridge, ItemModel};
use crate::text;
use sections::{Part, TimeShown};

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
}

impl Shown {
    fn new(view: &ItemView, engine: &Engine, now: Timestamp) -> Self {
        let item = &view.row.item;
        let sections = view.sections.as_deref().unwrap_or_default();
        Self {
            item_type: item.item_type,
            state: item.state,
            reference: engine.reference(&item.key).into(),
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
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&model, |panel, _, cx| {
            panel.reshow(cx);
            cx.notify();
        });
        let mut panel = Self {
            bridge,
            model,
            source: source.unwrap_or(NO_SOURCE),
            shown: None,
            on_work: None,
            pending: None,
            error: None,
            _model: observe,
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

    fn render_header(&self, shown: &Shown, cx: &mut Context<Self>) -> ItemHeader {
        let mark = ItemMark::new(shown.item_type, shown.state, self.source);
        let mut header = ItemHeader::new("item-header", mark, shown.reference.clone(), shown.title.clone())
            .state(StateTag::new("item-state", shown.state, shown.state_word.clone()));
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

impl Render for ItemPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let load_error = self.model.read(cx).error().cloned();
        let body: AnyElement = match self.shown.clone() {
            None => Label::secondary(load_error.unwrap_or_else(|| text("item.loading")))
                .id("item-loading")
                .into_any_element(),
            Some(shown) => div()
                .flex()
                .flex_col()
                .gap(Space::Lg)
                .child(self.render_header(&shown, cx))
                .children(
                    self.error
                        .clone()
                        .map(|error| Alert::new("item-error", AlertVariant::Destructive, error)),
                )
                .children(
                    shown
                        .parts
                        .iter()
                        .enumerate()
                        .map(|(index, part)| sections::render(index, part)),
                )
                .children(load_error.map(|error| Label::secondary(error).id("item-details-error")))
                .into_any_element(),
        };
        div()
            .id("item-panel")
            .test_support()
            .role(Role::Region)
            .aria_label(text("item.panel"))
            .size_full()
            .overflow_y_scroll()
            .p(Space::Lg)
            .child(body)
    }
}
