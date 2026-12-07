//! The settings window: the connections in `sources.toml`, adding one with its token, checking a
//! token, removing a connection; the feeds of each. A change is saved at once, and the main window
//! starts again on it.

mod feeds;

use std::collections::HashMap;
use std::sync::Arc;

use gargouille_engine::{FoundLoginCli, LoginCliError, LoginClis, NewConnection, SourcesConfig, SourcesFile, account};
use gargouille_source::{Auth, ConnectionConfig, FeedConfig, TokenUse};
use gargouille_ui::{Card, Empty};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::form::{field, v_form};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::label::Label;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{ActiveTheme as _, Disableable as _, IndexPath, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, ElementId, Entity, Role, SharedString, Subscription, Task, TestSupportExt as _,
    TitlebarOptions, WeakEntity, Window, WindowOptions, div,
};

use crate::settings::feeds::{FeedForm, FeedFormEvent};
use crate::{Setup, Workspace, text};

/// Opens the settings window on `setup`; changes restart `workspace`'s engine.
///
/// The window opens asynchronously: the task resolves to it once it is open, or to an error when
/// the platform cannot open one. Dropping the task cancels the window.
pub fn open(
    setup: Arc<Setup>,
    workspace: WeakEntity<Workspace>,
    cx: &mut App,
) -> Task<anyhow::Result<AnyWindowHandle>> {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(text("settings.title")),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    let opening = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| SettingsView::new(setup, workspace, window, cx))
    });
    cx.spawn(async move |_| Ok(opening.await?.0))
}

/// Whether a connection has a token in the vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Stored,
    Missing,
    NotNeeded,
}

/// The settings view.
pub struct SettingsView {
    setup: Arc<Setup>,
    workspace: WeakEntity<Workspace>,
    /// What `sources.toml` says, or why it cannot be read.
    sources: Result<SourcesConfig, SharedString>,
    tokens: HashMap<String, Token>,
    /// The result of each connection's last token check.
    checks: HashMap<String, Result<SharedString, SharedString>>,
    form: Form,
    /// Looking up which tokens are stored.
    lookup: Option<Task<()>>,
    /// Storing or removing tokens after a change; the form waits for it.
    saving: Option<Task<()>>,
    /// The token checks in flight, by connection.
    checking: HashMap<String, Task<()>>,
    /// The "add a feed" form, under its connection, while it is open.
    feed_form: Option<(Entity<FeedForm>, Subscription)>,
    _subscriptions: Vec<Subscription>,
}

/// A connection being added, checked: written to `sources.toml` once its token is kept.
struct Adding {
    id: String,
    public: bool,
    file: SourcesFile,
}

/// The "add a connection" form.
struct Form {
    kind: Entity<SelectState<SearchableVec<SharedString>>>,
    id: Entity<InputState>,
    url: Entity<InputState>,
    email: Entity<InputState>,
    token: Entity<InputState>,
    public: bool,
    error: Option<SharedString>,
    /// The forge's login tool for the kind and address, when it is installed (`gh`, `glab`).
    login_cli: Option<FoundLoginCli>,
    /// Where the login tools are, each looked up once.
    login_clis: LoginClis,
}

impl std::fmt::Debug for SettingsView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsView").finish_non_exhaustive()
    }
}

/// The site most connections of a kind use, to start from.
fn default_url(kind: &str) -> &'static str {
    match kind {
        "github" => "https://github.com",
        "gitlab" => "https://gitlab.com",
        _ => "https://",
    }
}

impl SettingsView {
    fn new(setup: Arc<Setup>, workspace: WeakEntity<Workspace>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let programs = setup.programs.clone();
        let kinds: Vec<SharedString> = setup.kinds.iter().map(|kind| SharedString::from(kind.id())).collect();
        let first = kinds.first().cloned().unwrap_or_default();
        let kind = cx.new(|cx| SelectState::new(SearchableVec::new(kinds), Some(IndexPath::new(0)), window, cx));
        let id = cx.new(|cx| InputState::new(window, cx).default_value(first.clone()));
        let url = cx.new(|cx| InputState::new(window, cx).default_value(default_url(&first)));
        let email = cx.new(|cx| InputState::new(window, cx).placeholder("me@example.com"));
        let token = cx.new(|cx| InputState::new(window, cx).masked(true));
        let subscriptions = vec![
            // A new kind proposes its own id and site.
            cx.subscribe_in(
                &kind,
                window,
                |view, _, event: &SelectEvent<SearchableVec<SharedString>>, window, cx| {
                    let SelectEvent::Confirm(Some(kind)) = event else {
                        return;
                    };
                    let kind = kind.clone();
                    view.form.id.update(cx, |id, cx| id.set_value(kind.clone(), window, cx));
                    view.form
                        .url
                        .update(cx, |url, cx| url.set_value(default_url(&kind), window, cx));
                    view.find_login_cli(cx);
                    cx.notify();
                },
            ),
            // Its login tool, if any, is for the address's host.
            cx.subscribe_in(&url, window, |view, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    view.find_login_cli(cx);
                    cx.notify();
                }
            }),
            cx.subscribe_in(&token, window, |view, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    view.form.error = None;
                    cx.notify();
                }
            }),
        ];
        let mut view = Self {
            setup,
            workspace,
            sources: Err(SharedString::default()),
            tokens: HashMap::new(),
            checks: HashMap::new(),
            form: Form {
                kind,
                id,
                url,
                email,
                token,
                public: false,
                error: None,
                login_cli: None,
                login_clis: LoginClis::new(programs),
            },
            lookup: None,
            saving: None,
            checking: HashMap::new(),
            feed_form: None,
            _subscriptions: subscriptions,
        };
        view.find_login_cli(cx);
        view.reload(cx);
        view
    }

    /// The form's kind and address, as typed.
    fn kind_and_url(&self, cx: &App) -> (String, String) {
        let kind = self
            .form
            .kind
            .read(cx)
            .selected_value()
            .map_or_else(String::new, ToString::to_string);
        (kind, self.form.url.read(cx).value().trim().to_owned())
    }

    /// The login tool for the form's kind and address, shown when installed: on each change of
    /// kind or address, never in `render`.
    fn find_login_cli(&mut self, cx: &App) {
        self.form.login_cli = self.login_cli(cx);
    }

    /// The login tool for the form's kind and address as they are now, if it is installed (its
    /// program looked up on `PATH` the first time only).
    fn login_cli(&mut self, cx: &App) -> Option<FoundLoginCli> {
        let (kind, url) = self.kind_and_url(cx);
        let cli = self.setup.kind(&kind)?.login_cli(&url)?;
        self.form.login_clis.find(cli)
    }

    /// Adds the connection the form describes with the token of the login tool's login: read
    /// once, now, off the UI thread.
    fn add_from_login_cli(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Asked for the address as it is now: the one shown may have been found for an earlier one.
        let Some(cli) = self.login_cli(cx) else {
            return;
        };
        // The connection is checked and captured before the tool is asked: its token goes to this
        // one, whatever the form says by the time it answers.
        let Some(adding) = self.adding(cx) else {
            return;
        };
        let (_, url) = self.kind_and_url(cx);
        let host = url
            .strip_prefix("https://")
            .and_then(|rest| rest.split('/').next())
            .unwrap_or(&url)
            .to_owned();
        self.form.error = None;
        let read = cx.background_spawn(async move { cli.read_token().map_err(|error| (cli.program(), error)) });
        self.saving = Some(cx.spawn_in(window, async move |view, cx| {
            let read = read.await;
            let _ = view.update_in(cx, |view, window, cx| {
                view.saving = None;
                match read {
                    Ok(token) => view.save(adding, token, window, cx),
                    Err((program, error)) => {
                        let message = match error {
                            LoginCliError::NoLogin { said } => {
                                tracing::info!(program, said, "no login for the connection's host");
                                rust_i18n::t!("settings.error.no_login", program = program, host = host)
                            }
                            LoginCliError::Run(error) => rust_i18n::t!("settings.error.login_cli", error = error),
                        };
                        view.form.error = Some(message.into_owned().into());
                        cx.notify();
                    }
                }
            });
        }));
        cx.notify();
    }

    /// Reads `sources.toml` again, and which tokens are stored.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.sources = SourcesConfig::load(&self.setup.sources).map_err(|error| error.to_string().into());
        let Ok(sources) = &self.sources else {
            cx.notify();
            return;
        };
        let asks: Vec<(String, bool)> = sources
            .connections
            .iter()
            .map(|connection| (connection.id.clone(), connection.auth == Auth::Token))
            .collect();
        let vault = Arc::clone(&self.setup.vault);
        self.lookup = Some(cx.spawn(async move |view, cx| {
            let mut tokens = HashMap::new();
            for (id, needs) in asks {
                let token = if needs {
                    match vault.has(account(&id, TokenUse::Read)).await {
                        Ok(true) => Token::Stored,
                        _ => Token::Missing,
                    }
                } else {
                    Token::NotNeeded
                };
                tokens.insert(id, token);
            }
            let _ = view.update(cx, |view, cx| {
                view.tokens = tokens;
                view.lookup = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Adds the connection the form describes with the token typed in it.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let token = self.form.token.read(cx).value().trim().to_owned();
        if !self.form.public && token.is_empty() {
            self.fail(text("settings.error.token"), cx);
            return;
        }
        if let Some(adding) = self.adding(cx) {
            self.save(adding, token, window, cx);
        }
    }

    /// Shows `message` under the form.
    fn fail(&mut self, message: SharedString, cx: &mut Context<Self>) {
        self.form.error = Some(message);
        cx.notify();
    }

    /// The connection the form describes, checked against `sources.toml`; `None` with the reason
    /// shown when it cannot be added.
    fn adding(&mut self, cx: &mut Context<Self>) -> Option<Adding> {
        let read = |input: &Entity<InputState>, cx: &App| input.read(cx).value().trim().to_owned();
        let (kind, url) = self.kind_and_url(cx);
        let (id, email) = (read(&self.form.id, cx), read(&self.form.email, cx));
        let public = self.form.public;
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            self.fail(text("settings.error.id"), cx);
            return None;
        }
        if !url.starts_with("https://") || url.len() <= "https://".len() {
            self.fail(text("settings.error.url"), cx);
            return None;
        }
        let mut options = Vec::new();
        let kind_options = self.setup.kind(&kind).map_or(&[][..], |kind| kind.connection_options());
        if kind_options.contains(&"email") && !email.is_empty() {
            options.push(("email".to_owned(), email));
        }
        let connection = NewConnection {
            id: id.clone(),
            kind,
            url,
            auth: if public { Auth::None } else { Auth::Token },
            options,
        };
        // Checked now; written once the token is kept, so no connection is ever without its token.
        let file = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            file.add_connection(&connection)?;
            Ok(file)
        });
        match file {
            Ok(file) => Some(Adding { id, public, file }),
            Err(error) => {
                self.fail(error.to_string().into(), cx);
                None
            }
        }
    }

    /// Stores `token` for `adding` (none for public data), writes `sources.toml`, and restarts
    /// the engine.
    fn save(&mut self, adding: Adding, token: String, window: &mut Window, cx: &mut Context<Self>) {
        let Adding { id, public, file } = adding;
        self.form.error = None;
        self.form.token.update(cx, |input, cx| input.set_value("", window, cx));
        let vault = Arc::clone(&self.setup.vault);
        self.saving = Some(cx.spawn(async move |view, cx| {
            let stored = if public {
                Ok(())
            } else {
                vault
                    .set(account(&id, TokenUse::Read), token)
                    .await
                    .map_err(|error| format!("{}: {error}", text("settings.error.keychain")))
            };
            let saved = stored.and_then(|()| file.save().map_err(|error| error.to_string()));
            let _ = view.update(cx, |view, cx| {
                view.saving = None;
                match saved {
                    Ok(()) => view.changed(cx),
                    Err(error) => {
                        view.form.error = Some(error.into());
                        cx.notify();
                    }
                }
            });
        }));
        cx.notify();
    }

    /// Removes connection `id`, its feeds and its tokens, after the user confirms.
    fn confirm_remove(id: String, window: &mut Window, cx: &mut Context<Self>) {
        let view = cx.entity().downgrade();
        let title: SharedString = rust_i18n::t!("settings.remove.title", connection = id)
            .into_owned()
            .into();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (view, id) = (view.clone(), id.clone());
            alert
                .title(title.clone())
                .description(text("settings.remove.description"))
                .show_cancel(true)
                .ok_text(text("settings.remove.ok"))
                .on_ok(move |_, _, cx| {
                    let id = id.clone();
                    let _ = view.update(cx, |view, cx| view.remove(&id, cx));
                    true
                })
        });
    }

    fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        let removed = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            file.remove_connection(id)?;
            file.save()
        });
        if let Err(error) = removed {
            self.form.error = Some(error.to_string().into());
            cx.notify();
            return;
        }
        let vault = Arc::clone(&self.setup.vault);
        let id = id.to_owned();
        self.checks.remove(&id);
        self.checking.remove(&id);
        self.changed(cx);
        self.saving = Some(cx.spawn(async move |view, cx| {
            // Both tokens go: nothing is left in the keychain for a connection that is gone.
            for usage in [TokenUse::Read, TokenUse::Write] {
                if let Err(error) = vault.delete(account(&id, usage)).await {
                    tracing::warn!("cannot remove a token of {id}: {error}");
                }
            }
            let _ = view.update(cx, |view, cx| {
                view.saving = None;
                cx.notify();
            });
        }));
    }

    /// Opens the "add a feed" form under connection `id`, in place of any other.
    fn open_feed_form(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(connection) = self
            .sources
            .as_ref()
            .ok()
            .and_then(|sources| sources.connections.iter().find(|connection| connection.id == id))
            .cloned()
        else {
            return;
        };
        let setup = Arc::clone(&self.setup);
        let form = cx.new(|cx| FeedForm::new(setup, connection, window, cx));
        let subscription = cx.subscribe(&form, |view, _, event: &FeedFormEvent, cx| {
            view.feed_form = None;
            if *event == FeedFormEvent::Added {
                view.changed(cx);
            }
            cx.notify();
        });
        self.feed_form = Some((form, subscription));
        cx.notify();
    }

    fn remove_feed(&mut self, id: &str, cx: &mut Context<Self>) {
        let removed = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            file.remove_feed(id)?;
            file.save()
        });
        match removed {
            Ok(()) => self.changed(cx),
            Err(error) => {
                self.form.error = Some(error.to_string().into());
                cx.notify();
            }
        }
    }

    /// Asks the source who `id`'s token belongs to.
    fn check(&mut self, id: String, cx: &mut Context<Self>) {
        let engine = self
            .workspace
            .upgrade()
            .and_then(|workspace| workspace.read(cx).engine().cloned());
        let Some(engine) = engine else {
            self.checks.insert(id, Err(text("settings.check.no_engine")));
            cx.notify();
            return;
        };
        self.checks.insert(id.clone(), Ok(text("settings.check.checking")));
        let task = cx.spawn({
            let id = id.clone();
            async move |view, cx| {
                let outcome = engine.account(id.clone()).await;
                let _ = view.update(cx, |view, cx| {
                    let result = match outcome {
                        Ok(account) => Ok(rust_i18n::t!(
                            if account.can_write {
                                "settings.check.writes"
                            } else {
                                "settings.check.reads"
                            },
                            login = account.login
                        )
                        .into_owned()
                        .into()),
                        Err(error) => Err(error.to_string().into()),
                    };
                    view.checking.remove(&id);
                    view.checks.insert(id, result);
                    cx.notify();
                });
            }
        });
        // A second click starts again: the first check is dropped.
        self.checking.insert(id, task);
        cx.notify();
    }

    /// `sources.toml` or a token changed: read them again, and restart the main window's engine.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
        let _ = self.workspace.update(cx, |workspace, cx| workspace.restart(cx));
    }

    fn render_connections(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sources = match &self.sources {
            Ok(sources) => sources,
            Err(error) => {
                return Empty::new(
                    "settings-unreadable",
                    IconName::CircleAlert,
                    text("settings.unreadable"),
                )
                .description(error.clone())
                .into_any_element();
            }
        };
        if sources.connections.is_empty() {
            return Empty::new("settings-none", IconName::Inbox, text("settings.none"))
                .description(text("settings.none.description"))
                .into_any_element();
        }
        v_flex()
            .gap_3()
            .children(sources.connections.iter().map(|connection| {
                let id = connection.id.clone();
                let token = match self.tokens.get(&connection.id) {
                    Some(Token::Stored) => text("settings.token.stored"),
                    Some(Token::Missing) => text("settings.token.missing"),
                    Some(Token::NotNeeded) => text("settings.token.none"),
                    None => text("settings.token.unknown"),
                };
                let check = self.checks.get(&connection.id).cloned();
                let danger = cx.theme().danger;
                let check_id = id.clone();
                let remove_id = id.clone();
                Card::new(ElementId::Name(format!("connection-{id}").into()))
                    .label(id.clone())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Label::new(id.clone()).font_weight(gpui_kit::FontWeight::SEMIBOLD))
                            .child(gargouille_ui::Label::secondary(format!(
                                "{} · {}",
                                connection.kind, connection.url
                            )))
                            .child(div().flex_1())
                            .child(
                                Button::new(ElementId::Name(format!("check-{id}").into()))
                                    .label(text("settings.check"))
                                    .small()
                                    .ghost()
                                    .on_click(cx.listener(move |view, _, _, cx| view.check(check_id.clone(), cx))),
                            )
                            .child(
                                Button::new(ElementId::Name(format!("remove-{id}").into()))
                                    .label(text("settings.remove"))
                                    .small()
                                    .danger()
                                    .on_click(cx.listener(move |_, _, window, cx| {
                                        Self::confirm_remove(remove_id.clone(), window, cx);
                                    })),
                            ),
                    )
                    .child(gargouille_ui::Label::secondary(token).id(ElementId::Name(format!("token-{id}").into())))
                    .children(check.map(|check| {
                        let (line, color) = match check {
                            Ok(line) => (line, cx.theme().muted_foreground),
                            Err(error) => (error, danger),
                        };
                        Label::new(line)
                            .id(ElementId::Name(format!("check-result-{id}").into()))
                            .text_xs()
                            .text_color(color)
                    }))
                    .child(self.render_feeds(connection, &sources.feeds, cx))
            }))
            .into_any_element()
    }

    /// The feeds of `connection`, among `feeds`; adding one.
    fn render_feeds(
        &self,
        connection: &ConnectionConfig,
        feeds: &[FeedConfig],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = connection.id.clone();
        let feeds: Vec<&FeedConfig> = feeds.iter().filter(|feed| feed.connection == id).collect();
        let feed_kinds = self
            .setup
            .kind(&connection.kind)
            .map_or(&[][..], |kind| kind.feed_kinds());
        let form = self
            .feed_form
            .as_ref()
            .map(|(form, _)| form.clone())
            .filter(|form| form.read(cx).connection_id() == id);
        v_flex()
            .gap_1()
            .when(feeds.is_empty(), |list| {
                list.child(gargouille_ui::Label::secondary(text("settings.feeds.none")))
            })
            .children(feeds.into_iter().map(|feed| {
                let feed_id = feed.id.clone();
                let kind = feed_kinds
                    .iter()
                    .find(|kind| kind.id == feed.kind)
                    .map_or(feed.kind.as_str(), |kind| kind.label);
                let name = feed.name.clone().unwrap_or_else(|| feed.id.clone());
                div()
                    .id(ElementId::Name(format!("feed-{}", feed.id).into()))
                    .test_support()
                    .role(Role::ListItem)
                    .aria_label(name.clone())
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(Label::new(name).text_sm())
                    .child(gargouille_ui::Label::secondary(kind))
                    .child(div().flex_1())
                    .child(
                        Button::new(ElementId::Name(format!("remove-feed-{}", feed.id).into()))
                            .label(text("settings.remove"))
                            .small()
                            .ghost()
                            .on_click(cx.listener(move |view, _, _, cx| view.remove_feed(&feed_id, cx))),
                    )
            }))
            .child(match form {
                Some(form) => form.into_any_element(),
                None => div()
                    .child(
                        Button::new(ElementId::Name(format!("add-feed-{id}").into()))
                            .label(text("settings.feed.add"))
                            .small()
                            .outline()
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.open_feed_form(&id, window, cx);
                            })),
                    )
                    .into_any_element(),
            })
    }

    fn render_form(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let kind = self
            .form
            .kind
            .read(cx)
            .selected_value()
            .map_or_else(String::new, ToString::to_string);
        let wants_email = self
            .setup
            .kind(&kind)
            .is_some_and(|kind| kind.connection_options().contains(&"email"));
        let public = self.form.public;
        Card::new("add-connection")
            .label(text("settings.add"))
            .child(Label::new(text("settings.add")).font_weight(gpui_kit::FontWeight::SEMIBOLD))
            .child(
                v_form()
                    .child(
                        field()
                            .label(text("settings.kind"))
                            .child(Select::new(&self.form.kind).id("add-kind")),
                    )
                    .child(
                        field()
                            .label(text("settings.id"))
                            .description(text("settings.id.description"))
                            .child(Input::new(&self.form.id).id("add-id")),
                    )
                    .child(
                        field()
                            .label(text("settings.url"))
                            .child(Input::new(&self.form.url).id("add-url")),
                    )
                    .child(field().label(text("settings.public")).child(
                        Switch::new("add-public").checked(public).on_change(cx.listener(
                            |view, checked: &bool, _, cx| {
                                view.form.public = *checked;
                                cx.notify();
                            },
                        )),
                    ))
                    .child(
                        field()
                            .label(text("settings.email"))
                            .description(text("settings.email.description"))
                            .visible(wants_email && !public)
                            .child(Input::new(&self.form.email).id("add-email")),
                    )
                    .child(
                        field()
                            .label(text("settings.token"))
                            .description(text("settings.token.description"))
                            .visible(!public)
                            .child(
                                v_flex()
                                    .gap_2()
                                    .child(Input::new(&self.form.token).id("add-token").mask_toggle())
                                    .children(self.form.login_cli.as_ref().map(|cli| {
                                        Button::new("add-from-login-cli")
                                            .label(rust_i18n::t!("settings.token.from_cli", program = cli.program()))
                                            .outline()
                                            .disabled(self.saving.is_some())
                                            .on_click(
                                                cx.listener(|view, _, window, cx| view.add_from_login_cli(window, cx)),
                                            )
                                    })),
                            ),
                    ),
            )
            .children(self.form.error.clone().map(|error| {
                Label::new(error)
                    .id("add-error")
                    .text_sm()
                    .text_color(cx.theme().danger)
            }))
            .child(
                div().flex().justify_end().child(
                    Button::new("add-connection-button")
                        .label(text("settings.add.button"))
                        .primary()
                        .loading(self.saving.is_some())
                        .on_click(cx.listener(|view, _, window, cx| view.add(window, cx))),
                ),
            )
    }
}

impl Render for SettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .id("settings")
            .test_support()
            .role(Role::Main)
            .aria_label(text("settings.title"))
            .size_full()
            .overflow_y_scroll()
            .p_4()
            .gap_4()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(Label::new(text("settings.connections")).text_lg())
            .child(self.render_connections(cx))
            .child(self.render_form(cx))
    }
}
