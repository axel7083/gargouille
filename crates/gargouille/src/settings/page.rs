//! A settings tab's page: the connections, one connection (its account and feeds), the agents
//! and one agent (in `agents_page`), the appearance (in `appearance_page`), or the notifications
//! (in `notifications_page`).

use std::rc::Rc;

use gargouille_engine::ConnectionCheck;
use gargouille_model::Timestamp;
use gargouille_source::{Account, Auth, ConnectionConfig, FeedConfig, Scopes};
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use gargouille_ui::{
    Button, ButtonVariant, DropdownMenu, Empty, IconName, Item, ItemGroup, ItemSize, Label, Menu, MenuItem, SourceMark,
    Switch, Tag, TagVariant,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Entity, SharedString, Subscription, Window, div};

use super::layout::{column, form_section, page, surface};
use super::{
    Check, OpenPage, Settings, Token, add_connection, add_feed, confirm_remove, confirm_remove_write_token, host,
    write_token,
};
use crate::open_tabs::{Section, SettingsPage};
use crate::shared_notifications::SharedNotifications;
use crate::text;

/// The page of a settings tab, drawn from the shared [`Settings`].
pub struct SettingsPageView {
    pub(super) settings: Entity<Settings>,
    page: SettingsPage,
    pub(super) open: OpenPage,
    _settings: Subscription,
    /// The Notifications page follows its settings, a pause, what the desktop allows.
    _notices: Option<Subscription>,
    /// The AI providers' page: the select of the briefs' model.
    pub(super) model_select: Option<super::providers_page::ModelSelect>,
    /// The Appearance page: its selects.
    pub(super) appearance: Option<super::appearance_page::AppearanceSelects>,
    /// An agent's page: its "How it starts", edited.
    pub(super) start: Option<Entity<super::agent_start::StartEditor>>,
    _start: Option<Subscription>,
}

impl std::fmt::Debug for SettingsPageView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsPageView")
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

impl SettingsPageView {
    /// The page `page` of `settings`; its rows open other pages through `open`.
    pub fn new(
        settings: Entity<Settings>,
        page: SettingsPage,
        open: OpenPage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let observe = cx.observe(&settings, |_, _, cx| cx.notify());
        let notices = (page == SettingsPage::Section(Section::Notifications))
            .then(|| SharedNotifications::global(cx))
            .flatten()
            .map(|notices| cx.observe(&notices, |_, _, cx| cx.notify()));
        let model_select = (page == SettingsPage::Section(Section::Providers))
            .then(|| super::providers_page::ModelSelect::new(&settings, window, cx));
        let appearance = (page == SettingsPage::Section(Section::Appearance))
            .then(|| super::appearance_page::AppearanceSelects::new(&settings, window, cx));
        let start = match &page {
            SettingsPage::Agent(id) => {
                let (agents, id) = (settings.read(cx).agents().clone(), id.clone());
                Some(cx.new(|_| super::agent_start::StartEditor::new(agents, id)))
            }
            _ => None,
        };
        let start_changes = start.as_ref().map(|start| cx.observe(start, |_, _, cx| cx.notify()));
        Self {
            settings,
            page,
            open,
            _settings: observe,
            _notices: notices,
            model_select,
            appearance,
            start,
            _start: start_changes,
        }
    }
}

/// An element id made of a name and a connection's or a feed's id.
pub(super) fn eid(name: &str, id: &str) -> ElementId {
    ElementId::Name(format!("{name}-{id}").into())
}

/// A quiet fact at the end of a row: "Read only".
pub(super) fn note(id: ElementId, line: SharedString) -> Label {
    Label::secondary(line).id(id)
}

/// A line saying what is wrong, in the row it is about.
pub(super) fn problem_line(id: ElementId, line: SharedString, cx: &App) -> Label {
    Label::new(line)
        .id(id)
        .typography(Typography::Sm)
        .text_color(cx.colors().danger)
}

/// What a token may do, at the end of its row: "Can write", "Read only", or that a fine-grained
/// token does not list its scopes; nothing when the source does not say.
fn access(account: &Account) -> Option<SharedString> {
    match (account.can_write(), &account.scopes) {
        (Some(true), _) => Some(text("settings.access.write")),
        (Some(false), _) => Some(text("settings.access.read")),
        (None, Scopes::FineGrained) => Some(text("settings.access.fine_grained")),
        (None, _) => None,
    }
}

/// What a connection may do, with the token it acts with: its write token when one is stored
/// (one that failed cannot act), else its read token.
fn connection_access(check: &ConnectionCheck) -> Option<SharedString> {
    match &check.write {
        Some(Ok(write)) => access(write),
        Some(Err(_)) => Some(text("settings.access.read")),
        None => access(&check.read),
    }
}

/// The scopes a token lacks, said in its row: "missing repo"; nothing when it lacks none.
pub(super) fn missing(scopes: &[String]) -> Option<String> {
    (!scopes.is_empty()).then(|| rust_i18n::t!("settings.scopes.missing", scopes = scopes.join(", ")).into_owned())
}

/// How long ago `at` was, said of a test: "tested just now", "tested 3 min ago".
fn tested(at: Timestamp, now: Timestamp) -> SharedString {
    let minutes = (now.0 - at.0).max(0) / 60_000;
    let line = match minutes {
        0 => rust_i18n::t!("settings.tested.now").into_owned(),
        1..=59 => rust_i18n::t!("settings.tested.minutes", minutes = minutes).into_owned(),
        _ => rust_i18n::t!("settings.tested.hours", hours = minutes / 60).into_owned(),
    };
    line.into()
}

/// What a feed reads, in a few words: "Notifications of the last 14 days", "Project board
/// acme/3, by Status", "Issues matching is:open assignee:@me"; its kind's label (`label`) when its options say nothing more.
pub(crate) fn feed_about(feed: &FeedConfig, label: &str) -> SharedString {
    let option = |name: &str| {
        feed.options
            .get(name)
            .map(|value| value.as_str().map_or_else(|| value.to_string(), str::to_owned))
    };
    let line = if let Some(days) = option("days") {
        rust_i18n::t!("settings.feed.about.days", kind = label, days = days)
    } else if let (Some(owner), Some(number)) = (option("owner"), option("number")) {
        if let Some(status) = option("status_field") {
            rust_i18n::t!(
                "settings.feed.about.project_by",
                owner = owner,
                number = number,
                status = status
            )
        } else {
            rust_i18n::t!("settings.feed.about.project", owner = owner, number = number)
        }
    } else if let Some(query) = option("query") {
        rust_i18n::t!("settings.feed.about.query", query = query)
    } else if let Some(search) = option("search") {
        rust_i18n::t!("settings.feed.about.query", query = search)
    } else if let Some(filter) = option("filter") {
        rust_i18n::t!("settings.feed.about.filter", filter = filter)
    } else if let Some(board) = option("board") {
        rust_i18n::t!("settings.feed.about.board", board = board)
    } else {
        return label.to_owned().into();
    };
    line.into_owned().into()
}

/// A feed's name: the one the user gave it, or its id.
pub(super) fn feed_name(feed: &FeedConfig) -> String {
    feed.name.clone().unwrap_or_else(|| feed.id.clone())
}

impl SettingsPageView {
    /// The connections: kind, host, account and feeds, what each can do; a problem in its row.
    fn connections(&self, settings: &Settings, cx: &App) -> AnyElement {
        if let Err(error) = &settings.sources {
            return Empty::new(
                "settings-unreadable",
                IconName::CircleAlert,
                text("settings.unreadable"),
            )
            .description(error.clone())
            .into_any_element();
        }
        let connections = settings.connections();
        let list = if connections.is_empty() {
            Label::secondary(text("settings.none"))
                .id("connections-none")
                .into_any_element()
        } else {
            let rows = connections.iter().fold(
                ItemGroup::new("connections", text("settings.section.connections")),
                |group, connection| group.item(self.connection_row(settings, connection, cx)),
            );
            surface("connections", text("settings.section.connections"), rows, cx)
        };
        let entity = self.settings.clone();
        page(
            "connections-page",
            text("settings.section.connections"),
            [form_section(
                "connections-section",
                text("settings.section.connections"),
                column().gap(Space::Md).child(list).child(
                    div().flex().child(
                        Button::new("add-connection", text("settings.add.open"))
                            .leading_icon(IconName::Plus)
                            .on_click(move |_, window, cx| add_connection(&entity, window, cx)),
                    ),
                ),
            )],
        )
        .into_any_element()
    }

    /// One connection's row; a click opens its tab.
    fn connection_row(&self, settings: &Settings, connection: &ConnectionConfig, cx: &App) -> Item {
        let id = connection.id.as_str();
        let host = host(&connection.url);
        let public = connection.auth == Auth::None;
        let open = {
            let (open, id) = (Rc::clone(&self.open), id.to_owned());
            move |window: &mut Window, cx: &mut App| open(SettingsPage::Connection(id.clone()), window, cx)
        };
        let open = Rc::new(open);
        let item = Item::new(eid("connection", id))
            .size(ItemSize::Sm)
            .title(host.clone())
            .on_click({
                let open = Rc::clone(&open);
                move |_, window, cx| open(window, cx)
            })
            .context_menu(self.connection_menu(connection, true));
        let item = match settings.setup.kind(&connection.kind) {
            Some(kind) => item.media(SourceMark::new(eid("connection-mark", id), kind.identity())),
            None => item,
        };
        let item = if let Some(problem) = settings.problem(id, cx) {
            let item = item.description_element(problem_line(eid("connection-problem", id), problem, cx));
            if public {
                item
            } else {
                let (entity, key) = (self.settings.clone(), id.to_owned());
                item.action(
                    Button::new(eid("connection-fix", id), text("settings.token.replace"))
                        .size(ControlSize::Sm)
                        .on_click(move |_, window, cx| {
                            // The button's, not the row's: the connection's tab stays closed.
                            cx.stop_propagation();
                            super::replace_token(&entity, &key, window, cx);
                        }),
                )
            }
        } else {
            let check = settings.checks.get(id);
            let who: Option<SharedString> = if public {
                Some(text("settings.account.none"))
            } else if let Some(Check::Signed { check, .. }) = check {
                Some(check.read.login.clone().into())
            } else {
                None
            };
            let feeds: Vec<String> = settings.feeds_of(id).map(feed_name).collect();
            let feeds: SharedString = if feeds.is_empty() {
                text("settings.feeds.none.short")
            } else {
                feeds.join(", ").into()
            };
            let about: SharedString = match who {
                Some(who) => format!("{who} · {feeds}").into(),
                None => feeds,
            };
            let item = item.description(about);
            let can = match check {
                _ if public => Some(text("settings.access.read")),
                Some(Check::Signed { check, .. }) => connection_access(check),
                _ => None,
            };
            match can {
                Some(can) => item.action(note(eid("connection-access", id), can)),
                None => item,
            }
        };
        item.action(
            Button::icon(
                eid("connection-open", id),
                IconName::ChevronRight,
                rust_i18n::t!("settings.connection.open", connection = host).into_owned(),
            )
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| {
                // Opened once: not again by the row.
                cx.stop_propagation();
                open(window, cx);
            }),
        )
    }

    /// What can be done to `connection`, from its row's menu (`row`) or its account's.
    fn connection_menu(
        &self,
        connection: &ConnectionConfig,
        row: bool,
    ) -> impl Fn(&mut Window, &mut App) -> Menu + 'static {
        let settings = self.settings.clone();
        let id = connection.id.clone();
        let token = connection.auth == Auth::Token;
        move |_, _| {
            let mut menu = Menu::new();
            // Without an account there is nobody to sign in as: nothing to test.
            if row && token {
                let (settings, id) = (settings.clone(), id.clone());
                menu = menu.item(MenuItem::new(text("settings.check")).on_click(move |_, _, cx| {
                    settings.update(cx, |settings, cx| settings.check(&id, cx));
                }));
            }
            if token {
                let (settings, id) = (settings.clone(), id.clone());
                menu = menu.item(
                    MenuItem::new(text("settings.token.replace")).on_click(move |_, window, cx| {
                        super::replace_token(&settings, &id, window, cx);
                    }),
                );
            }
            if row {
                let (settings, id) = (settings.clone(), id.clone());
                menu = menu.item(MenuItem::new(text("settings.feed.add")).on_click(move |_, window, cx| {
                    add_feed(&settings, &id, window, cx);
                }));
            }
            let (settings, id) = (settings.clone(), id.clone());
            menu.separator().item(
                MenuItem::new(text(if row {
                    "settings.remove.open"
                } else {
                    "settings.remove.connection"
                }))
                .destructive()
                .on_click(move |_, window, cx| confirm_remove(&settings, &id, window, cx)),
            )
        }
    }

    /// One connection: its account, then its feeds.
    fn connection(&self, settings: &Settings, id: &str, cx: &App) -> AnyElement {
        let Some(connection) = settings.connection(id) else {
            return Empty::new("connection-gone", IconName::Plug, text("settings.connection.gone")).into_any_element();
        };
        let host = host(&connection.url);
        let account =
            ItemGroup::new("account", text("settings.account")).item(self.account_row(settings, connection, cx));
        let account = match self.write_token_row(settings, connection, cx) {
            Some(row) => account.item(row),
            None => account,
        };
        let feeds = self.feed_rows(settings, connection, cx);
        let views = self.default_view_rows(settings, connection, cx).map(|rows| {
            form_section(
                "views-section",
                text("settings.default_views"),
                column()
                    .gap(Space::Md)
                    .child(Label::secondary(text("settings.default_views.description")))
                    .child(rows),
            )
        });
        let (entity, key) = (self.settings.clone(), id.to_owned());
        page(
            "connection-page",
            host,
            [
                Some(form_section(
                    "account-section",
                    text("settings.account"),
                    surface("account", text("settings.account"), account, cx),
                )),
                Some(form_section(
                    "feeds-section",
                    text("settings.feeds"),
                    column().gap(Space::Md).child(feeds).child(
                        div().flex().child(
                            Button::new("add-feed", text("settings.feed.add"))
                                .leading_icon(IconName::Plus)
                                .on_click(move |_, window, cx| add_feed(&entity, &key, window, cx)),
                        ),
                    ),
                )),
                views,
            ]
            .into_iter()
            .flatten(),
        )
        .into_any_element()
    }

    /// A connection's account: who it signs in as and how, whether it can act; testing it, and
    /// its menu.
    fn account_row(&self, settings: &Settings, connection: &ConnectionConfig, cx: &App) -> Item {
        let id = connection.id.as_str();
        let host = host(&connection.url);
        let public = connection.auth == Auth::None;
        let check = settings.checks.get(id);
        let source = settings.setup.kind(&connection.kind).map(|kind| kind.identity());
        let how = if public {
            text("settings.account.none")
        } else {
            match settings.tokens.get(id) {
                Some(Token::Missing) => text("settings.token.missing"),
                _ => text("settings.token.stored"),
            }
        };
        let title: SharedString = match check {
            Some(Check::Signed { check, .. }) => check.read.login.clone().into(),
            _ if public => text("settings.account.public"),
            _ => host.clone().into(),
        };
        let mut about = vec![host.clone(), how.to_string()];
        if let Some(Check::Signed { check, at }) = check {
            about.push(tested(*at, Timestamp::now()).to_string());
            // What it lacks to act matters only while it is the token acting.
            let mut lacks = check.read.missing_to_read.clone();
            if check.write.is_none() {
                lacks.extend(check.read.missing_to_write.iter().cloned());
            }
            about.extend(missing(&lacks));
        }
        let row = Item::new("account-row").size(ItemSize::Sm).title(title);
        let row = match source {
            Some(source) => row.media(SourceMark::new("account-mark", source)),
            None => row,
        };
        let row = match (settings.problem(id, cx), check) {
            (Some(problem), _) => row.description_element(problem_line("account-problem".into(), problem, cx)),
            (None, Some(Check::Failed(error))) => {
                row.description_element(problem_line("account-problem".into(), error.clone(), cx))
            }
            (None, Some(Check::Checking)) => row.description(text("settings.check.checking")),
            (None, Some(Check::Signed { check, .. })) if !check.unreadable.is_empty() => row.description_element(
                problem_line("account-problem".into(), check.unreadable.join(" · ").into(), cx),
            ),
            _ => row.description(about.join(" · ")),
        };
        let row = match check {
            Some(Check::Signed { check, .. }) => match access(&check.read) {
                Some(access) => row.action(note("account-access".into(), access)),
                None => row,
            },
            _ if public => row.action(note("account-access".into(), text("settings.access.read"))),
            _ => row,
        };
        // Without an account there is nobody to sign in as: nothing to test.
        let row = if public {
            row
        } else {
            let (entity, key) = (self.settings.clone(), id.to_owned());
            row.action(
                Button::new("account-test", text("settings.check"))
                    .size(ControlSize::Sm)
                    .loading(matches!(check, Some(Check::Checking)))
                    .on_click(move |_, _, cx| entity.update(cx, |settings, cx| settings.check(&key, cx))),
            )
        };
        row.action(DropdownMenu::new(
            Button::icon("account-more", IconName::Ellipsis, text("settings.more"))
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm),
            self.connection_menu(connection, false),
        ))
    }

    /// A connection's write token, when its kind acts and it signs in with a token: none (it acts
    /// with its read token) or kept, and what its last test said; adding, replacing or removing
    /// it. The token itself is never shown.
    fn write_token_row(&self, settings: &Settings, connection: &ConnectionConfig, cx: &App) -> Option<Item> {
        let id = connection.id.as_str();
        let writes = settings.setup.kind(&connection.kind).is_some_and(|kind| kind.writes());
        if !writes || connection.auth != Auth::Token {
            return None;
        }
        let stored = settings.write_tokens.contains(id);
        let row = Item::new("write-token-row")
            .size(ItemSize::Sm)
            .media(IconName::Pencil)
            .title(text("settings.write_token"));
        let check = settings.checks.get(id);
        let written = match check {
            Some(Check::Signed { check, .. }) if stored => check.write.as_ref(),
            _ => None,
        };
        let row = match (stored, written, check) {
            (false, _, _) => row.description(text("settings.write_token.none")),
            (true, Some(Ok(account)), _) => {
                let mut about = vec![account.login.clone(), text("settings.token.stored").to_string()];
                // Only what acting needs: reading is the read token's.
                about.extend(missing(&account.missing_to_write));
                let row = row.description(about.join(" · "));
                match access(account) {
                    Some(access) => row.action(note("write-token-access".into(), access)),
                    None => row,
                }
            }
            (true, Some(Err(error)), _) => {
                row.description_element(problem_line("write-token-problem".into(), error.clone().into(), cx))
            }
            (true, None, Some(Check::Checking)) => row.description(text("settings.check.checking")),
            (true, None, _) => row.description(text("settings.write_token.stored")),
        };
        let (entity, key) = (self.settings.clone(), id.to_owned());
        let open = move |_: &gpui_kit::ClickEvent, window: &mut Window, cx: &mut App| {
            write_token(&entity, &key, window, cx);
        };
        if !stored {
            return Some(
                row.action(
                    Button::new("write-token-add", text("settings.write_token.add"))
                        .size(ControlSize::Sm)
                        .on_click(open),
                ),
            );
        }
        let (entity, key) = (self.settings.clone(), id.to_owned());
        let menu = move |_: &mut Window, _: &mut App| {
            let (entity, key) = (entity.clone(), key.clone());
            Menu::new().item(
                MenuItem::new(text("settings.write_token.remove"))
                    .destructive()
                    .on_click(move |_, window, cx| confirm_remove_write_token(&entity, &key, window, cx)),
            )
        };
        Some(
            row.action(
                Button::new("write-token-replace", text("settings.write_token.replace"))
                    .size(ControlSize::Sm)
                    .on_click(open),
            )
            .action(DropdownMenu::new(
                Button::icon("write-token-more", IconName::Ellipsis, text("settings.more"))
                    .variant(ButtonVariant::Ghost)
                    .size(ControlSize::Sm),
                menu.clone(),
            ))
            .context_menu(menu),
        )
    }

    /// A connection's default views (#420), each with its switch: shown, or hidden. `None` when
    /// it has none: its kind gives none, or it has no account.
    fn default_view_rows(&self, settings: &Settings, connection: &ConnectionConfig, cx: &App) -> Option<AnyElement> {
        let views = settings.setup.kind(&connection.kind)?.default_views();
        if views.is_empty() || connection.auth == Auth::None {
            return None;
        }
        let rows = views.iter().fold(
            ItemGroup::new("default-views", text("settings.default_views")),
            |group, view| {
                let shown = !connection.hidden_views.iter().any(|hidden| hidden == view.id);
                let (settings, id, name) = (self.settings.clone(), connection.id.clone(), view.id);
                group.item(
                    Item::new(eid("default-view-row", view.id))
                        .size(ItemSize::Sm)
                        .title(view.name)
                        .action(
                            Switch::new(eid("default-view", view.id), view.name)
                                .label_hidden(true)
                                .checked(shown)
                                .on_change(move |on, window, cx| {
                                    settings.update(cx, |settings, cx| {
                                        settings.set_view_hidden(&id, name, !*on, window, cx)
                                    });
                                }),
                        ),
                )
            },
        );
        Some(surface("default-views", text("settings.default_views"), rows, cx))
    }

    /// A connection's feeds: what each reads, or what went wrong reading it; its menu.
    fn feed_rows(&self, settings: &Settings, connection: &ConnectionConfig, cx: &App) -> AnyElement {
        let id = connection.id.as_str();
        let kinds = settings
            .setup
            .kind(&connection.kind)
            .map_or(&[][..], |kind| kind.feed_kinds());
        let errors = settings.feed_errors(cx);
        let feeds: Vec<&FeedConfig> = settings.feeds_of(id).collect();
        if feeds.is_empty() {
            Label::secondary(text("settings.feeds.none"))
                .id("feeds-none")
                .into_any_element()
        } else {
            let rows = feeds
                .into_iter()
                .fold(ItemGroup::new("feeds", text("settings.feeds")), |group, feed| {
                    let known = kinds.iter().find(|kind| kind.id == feed.kind);
                    let label = known.map_or(feed.kind.as_str(), |kind| kind.label);
                    // Where it goes: the inbox, or views only (#418).
                    let about = match known {
                        Some(kind) => rust_i18n::t!(
                            "settings.feed.about.goes",
                            about = feed_about(feed, label),
                            goes = text(if kind.event {
                                "settings.feed.goes.events.short"
                            } else {
                                "settings.feed.goes.list.short"
                            })
                        )
                        .into_owned()
                        .into(),
                        None => feed_about(feed, label),
                    };
                    let experimental = known.and_then(|kind| kind.experimental);
                    let name = feed_name(feed);
                    let row = Item::new(eid("feed", &feed.id)).size(ItemSize::Sm).title(name.clone());
                    let row = match errors.get(&feed.id) {
                        Some(error) => row.description_element(problem_line(
                            eid("feed-problem", &feed.id),
                            error.clone().into(),
                            cx,
                        )),
                        None => row.description(match experimental {
                            Some(why) => format!("{about} · {why}").into(),
                            None => about,
                        }),
                    };
                    let row = match experimental {
                        Some(_) => row.action(
                            Tag::new(eid("feed-experimental", &feed.id), text("settings.feed.experimental"))
                                .variant(TagVariant::Warning)
                                .size(ControlSize::Sm),
                        ),
                        None => row,
                    };
                    let menu = {
                        let (settings, feed) = (self.settings.clone(), feed.id.clone());
                        move |_: &mut Window, _: &mut App| {
                            let (settings, feed) = (settings.clone(), feed.clone());
                            Menu::new().item(MenuItem::new(text("settings.remove")).destructive().on_click(
                                move |_, window, cx| {
                                    settings.update(cx, |settings, cx| settings.remove_feed(&feed, window, cx));
                                },
                            ))
                        }
                    };
                    group.item(
                        row.action(DropdownMenu::new(
                            Button::icon(
                                eid("feed-more", &feed.id),
                                IconName::Ellipsis,
                                rust_i18n::t!("settings.feed.more", feed = name).into_owned(),
                            )
                            .variant(ButtonVariant::Ghost)
                            .size(ControlSize::Sm),
                            menu.clone(),
                        ))
                        .context_menu(menu),
                    )
                });
            surface("feeds", text("settings.feeds"), rows, cx)
        }
    }
}

impl Render for SettingsPageView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = self.settings.clone();
        let settings = settings.read(cx);
        let content = match &self.page {
            SettingsPage::Section(Section::Connections) => self.connections(settings, cx),
            SettingsPage::Connection(id) => self.connection(settings, id, cx),
            SettingsPage::Section(Section::Agents) => self.agents(settings, cx),
            SettingsPage::Section(Section::Providers) => self.providers(settings, cx),
            SettingsPage::Agent(id) => self.agent(settings, id, cx),
            SettingsPage::Section(Section::Notifications) => super::notifications_page::notifications(cx),
            SettingsPage::Section(Section::Appearance) => self.appearance.as_ref().map_or_else(
                || div().into_any_element(),
                |selects| super::appearance_page::appearance(settings, selects, cx),
            ),
        };
        div().size_full().flex().child(content)
    }
}

#[cfg(test)]
mod tests {
    use gargouille_source::FeedConfig;

    use super::*;

    /// A feed with `options`, as `sources.toml` writes them.
    fn feed(options: &str) -> FeedConfig {
        toml::from_str(&format!("id = \"f\"\nconnection = \"c\"\nkind = \"k\"\n{options}")).unwrap()
    }

    #[test]
    fn a_feed_says_what_it_reads_from_its_options() {
        assert_eq!(
            feed_about(&feed("days = 14"), "Notifications"),
            "Notifications of the last 14 days"
        );
        assert_eq!(
            feed_about(
                &feed("owner = \"acme\"\nnumber = 3\nstatus_field = \"Status\""),
                "A project's board"
            ),
            "Project board acme/3, by Status"
        );
        assert_eq!(feed_about(&feed(""), "To-do items"), "To-do items");
        assert_eq!(
            feed_about(&feed("search = \"is:open assignee:@me\""), "An issue search"),
            "Issues matching is:open assignee:@me"
        );
        assert_eq!(
            feed_about(&feed(""), "Merge requests assigned to you"),
            "Merge requests assigned to you",
            "a feed without options says what it is"
        );
    }

    #[test]
    fn a_test_says_how_long_ago_it_was() {
        let now = Timestamp(3 * 3_600_000);
        assert_eq!(tested(now, now), "tested just now");
        assert_eq!(tested(Timestamp(now.0 - 5 * 60_000), now), "tested 5 min ago");
        assert_eq!(tested(Timestamp(0), now), "tested 3 h ago");
    }
}
