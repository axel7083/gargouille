//! A settings tab's page: the connections, one connection (its account and feeds), the agents
//! and one agent (in `agents_page`), or a section still to come.

use std::rc::Rc;

use gargouille_model::Timestamp;
use gargouille_source::{Auth, ConnectionConfig, FeedConfig};
use gargouille_ui::theme::ActiveColors as _;
use gargouille_ui::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use gargouille_ui::{
    Button, ButtonVariant, DropdownMenu, Empty, IconName, Item, ItemGroup, ItemSize, Label, Menu, MenuItem, SourceMark,
};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Context, ElementId, Entity, SharedString, Subscription, Window, div};

use super::layout::{column, form_section, page, surface};
use super::{Check, OpenPage, Section, Settings, SettingsPage, Token, add_connection, add_feed, confirm_remove, host};
use crate::text;

/// The page of a settings tab, drawn from the shared [`Settings`].
pub struct SettingsPageView {
    pub(super) settings: Entity<Settings>,
    page: SettingsPage,
    pub(super) open: OpenPage,
    _settings: Subscription,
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
    pub fn new(settings: Entity<Settings>, page: SettingsPage, open: OpenPage, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&settings, |_, _, cx| cx.notify());
        Self {
            settings,
            page,
            open,
            _settings: observe,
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

/// "Can write" or "Read only".
fn access(can_write: bool) -> SharedString {
    text(if can_write {
        "settings.access.write"
    } else {
        "settings.access.read"
    })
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
/// acme/3, by Status"; its kind's label (`label`) when its options say nothing more.
fn feed_about(feed: &FeedConfig, label: &str) -> SharedString {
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
            } else if let Some(Check::Signed { login, .. }) = check {
                Some(login.clone())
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
                _ if public => Some(false),
                Some(Check::Signed { can_write, .. }) => Some(*can_write),
                _ => None,
            };
            match can {
                Some(can) => item.action(note(eid("connection-access", id), access(can))),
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
        let feeds = self.feed_rows(settings, connection, cx);
        let (entity, key) = (self.settings.clone(), id.to_owned());
        page(
            "connection-page",
            host,
            [
                form_section(
                    "account-section",
                    text("settings.account"),
                    surface("account", text("settings.account"), account, cx),
                ),
                form_section(
                    "feeds-section",
                    text("settings.feeds"),
                    column().gap(Space::Md).child(feeds).child(
                        div().flex().child(
                            Button::new("add-feed", text("settings.feed.add"))
                                .leading_icon(IconName::Plus)
                                .on_click(move |_, window, cx| add_feed(&entity, &key, window, cx)),
                        ),
                    ),
                ),
            ],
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
            Some(Check::Signed { login, .. }) => login.clone(),
            _ if public => text("settings.account.public"),
            _ => host.clone().into(),
        };
        let mut about = vec![host.clone(), how.to_string()];
        if let Some(Check::Signed { at, .. }) = check {
            about.push(tested(*at, Timestamp::now()).to_string());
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
            _ => row.description(about.join(" · ")),
        };
        let row = match check {
            Some(Check::Signed { can_write, .. }) => row.action(note("account-access".into(), access(*can_write))),
            _ if public => row.action(note("account-access".into(), access(false))),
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
                    let label = kinds
                        .iter()
                        .find(|kind| kind.id == feed.kind)
                        .map_or(feed.kind.as_str(), |kind| kind.label);
                    let name = feed_name(feed);
                    let row = Item::new(eid("feed", &feed.id)).size(ItemSize::Sm).title(name.clone());
                    let row = match errors.get(&feed.id) {
                        Some(error) => row.description_element(problem_line(
                            eid("feed-problem", &feed.id),
                            error.clone().into(),
                            cx,
                        )),
                        None => row.description(feed_about(feed, label)),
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
            SettingsPage::Section(section) => {
                let id = section.id();
                div()
                    .size_full()
                    .flex()
                    .child(
                        Empty::new(format!("settings-{id}-later"), section.icon(), section.name())
                            .description(text("settings.later")),
                    )
                    .into_any_element()
            }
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
    }

    #[test]
    fn a_test_says_how_long_ago_it_was() {
        let now = Timestamp(3 * 3_600_000);
        assert_eq!(tested(now, now), "tested just now");
        assert_eq!(tested(Timestamp(now.0 - 5 * 60_000), now), "tested 5 min ago");
        assert_eq!(tested(Timestamp(0), now), "tested 3 h ago");
    }
}
