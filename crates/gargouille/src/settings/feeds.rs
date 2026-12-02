//! Adding a feed to a connection: its kind, a name, and the kind's own settings.

use std::sync::Arc;

use gargouille_engine::{NewFeed, SourcesFile};
use gargouille_source::{ConnectionConfig, SourceKind};
use gargouille_ui::Card;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::form::{field, v_form};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::{ActiveTheme as _, IndexPath};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, ElementId, Entity, EventEmitter, SharedString, Subscription, Window, div};

use crate::{Setup, text};

/// A choice whose label is not its value: a feed kind's label and id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Choice {
    value: SharedString,
    title: SharedString,
}

impl SelectItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &SharedString {
        &self.value
    }
}

/// What the form tells the settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum FeedFormEvent {
    /// A feed was written to `sources.toml`.
    Added,
    /// The user gave up.
    Cancelled,
}

/// The "add a feed" form of one connection.
pub(super) struct FeedForm {
    setup: Arc<Setup>,
    connection: ConnectionConfig,
    kind: Entity<SelectState<SearchableVec<Choice>>>,
    name: Entity<InputState>,
    /// The kind's settings, in the order it declares them.
    options: Vec<(&'static str, Entity<InputState>)>,
    error: Option<SharedString>,
    _subscription: Subscription,
}

impl EventEmitter<FeedFormEvent> for FeedForm {}

impl std::fmt::Debug for FeedForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FeedForm")
            .field("connection", &self.connection.id)
            .finish_non_exhaustive()
    }
}

/// A setting's label, or its name when there is no translation for it.
fn option_label(option: &str) -> SharedString {
    let key = format!("settings.option.{option}");
    let label = rust_i18n::t!(&key).into_owned();
    if label == key {
        option.to_owned().into()
    } else {
        label.into()
    }
}

/// An id for a feed called `name`, not among `taken`: `Team bugs` → `team-bugs`, `team-bugs-2`…
fn feed_id(name: &str, taken: &[String]) -> String {
    let mut base = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() {
            base.push(c.to_ascii_lowercase());
        } else if !base.is_empty() && !base.ends_with('-') {
            base.push('-');
        }
    }
    let base = match base.trim_end_matches('-') {
        "" => "feed".to_owned(),
        base => base.to_owned(),
    };
    let mut id = base.clone();
    let mut n = 2;
    while taken.contains(&id) {
        id = format!("{base}-{n}");
        n += 1;
    }
    id
}

impl FeedForm {
    /// A form adding a feed to `connection`.
    pub(super) fn new(
        setup: Arc<Setup>,
        connection: ConnectionConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let kinds: Vec<Choice> = setup
            .kind(&connection.kind)
            .map_or(&[][..], |kind| kind.feed_kinds())
            .iter()
            .map(|feed| Choice {
                value: feed.id.into(),
                title: feed.label.into(),
            })
            .collect();
        let kind = cx.new(|cx| SelectState::new(SearchableVec::new(kinds), Some(IndexPath::new(0)), window, cx));
        let name = cx.new(|cx| InputState::new(window, cx));
        let subscription = cx.subscribe_in(
            &kind,
            window,
            |form, _, event: &SelectEvent<SearchableVec<Choice>>, window, cx| {
                if matches!(event, SelectEvent::Confirm(Some(_))) {
                    form.kind_changed(window, cx);
                }
            },
        );
        let mut form = Self {
            setup,
            connection,
            kind,
            name,
            options: Vec::new(),
            error: None,
            _subscription: subscription,
        };
        form.kind_changed(window, cx);
        form
    }

    /// The connection the feed is added to.
    pub(super) fn connection_id(&self) -> &str {
        &self.connection.id
    }

    fn source_kind(&self) -> Option<&Arc<dyn SourceKind>> {
        self.setup.kind(&self.connection.kind)
    }

    fn selected_kind(&self, cx: &App) -> Option<SharedString> {
        self.kind.read(cx).selected_value().cloned()
    }

    /// One field per setting of the chosen feed kind.
    fn kind_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let feed = self.selected_kind(cx).unwrap_or_default();
        let names = self.source_kind().map_or(&[][..], |kind| kind.feed_options(&feed));
        self.options = names
            .iter()
            .map(|&name| (name, cx.new(|cx| InputState::new(window, cx))))
            .collect();
        self.error = None;
        cx.notify();
    }

    /// Writes the feed to `sources.toml`.
    fn add(&mut self, cx: &mut Context<Self>) {
        let Some(kind) = self.selected_kind(cx) else { return };
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() {
            self.error = Some(text("settings.error.feed_name"));
            cx.notify();
            return;
        }
        let options: Vec<(String, String)> = self
            .options
            .iter()
            .map(|(option, input)| ((*option).to_owned(), input.read(cx).value().trim().to_owned()))
            .filter(|(_, value)| !value.is_empty())
            .collect();
        let added = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            let taken: Vec<String> = file.config()?.feeds.into_iter().map(|feed| feed.id).collect();
            file.add_feed(&NewFeed {
                id: feed_id(&name, &taken),
                connection: self.connection.id.clone(),
                kind: kind.to_string(),
                name: Some(name),
                options,
            })?;
            file.save()
        });
        match added {
            Ok(()) => cx.emit(FeedFormEvent::Added),
            Err(error) => {
                self.error = Some(error.to_string().into());
                cx.notify();
            }
        }
    }
}

impl Render for FeedForm {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = &self.connection.id;
        let title: SharedString = rust_i18n::t!("settings.feed.add.title", connection = id)
            .into_owned()
            .into();
        Card::new(ElementId::Name(format!("add-feed-{id}").into()))
            .label(title.clone())
            .child(Label::new(title).font_weight(gpui_kit::FontWeight::SEMIBOLD))
            .child(
                v_form()
                    .child(
                        field()
                            .label(text("settings.feed.kind"))
                            .child(Select::new(&self.kind).id("feed-kind")),
                    )
                    .child(
                        field()
                            .label(text("settings.feed.name"))
                            .child(Input::new(&self.name).id("feed-name")),
                    )
                    .children(self.options.iter().map(|(option, input)| {
                        field()
                            .label(option_label(option))
                            .child(Input::new(input).id(ElementId::Name(format!("feed-option-{option}").into())))
                    })),
            )
            .children(self.error.clone().map(|error| {
                Label::new(error)
                    .id("feed-error")
                    .text_sm()
                    .text_color(cx.theme().danger)
            }))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("feed-cancel")
                            .label(text("settings.feed.cancel"))
                            .ghost()
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(FeedFormEvent::Cancelled))),
                    )
                    .child(
                        Button::new("feed-add")
                            .label(text("settings.add.button"))
                            .primary()
                            .on_click(cx.listener(|form, _, _, cx| form.add(cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::feed_id;

    #[test]
    fn a_feed_id_comes_from_its_name_and_is_not_taken() {
        assert_eq!(feed_id("Team bugs!", &[]), "team-bugs");
        assert_eq!(feed_id("  ", &[]), "feed");
        let taken = vec!["team-bugs".to_owned(), "team-bugs-2".to_owned()];
        assert_eq!(feed_id("Team bugs", &taken), "team-bugs-3");
    }
}
