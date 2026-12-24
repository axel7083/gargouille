//! The Settings place: its side panel lists the sections ([`Section`]), each opening its own tab
//! ([`SettingsPage`]), and a connection opened from the Connections, or an agent from the
//! Agents, gets a tab of its own.
//!
//! What the pages show comes from [`Settings`]: `sources.toml`, which tokens the keychain holds,
//! what the running engine says of each connection and who its token belongs to; and, for the
//! agents, from `state::AgentsStore`. A change (a connection added in its dialog, a feed removed,
//! a default agent) is written through `SourcesFile`, `AgentsFile` and the vault, then the engine
//! starts again on it (`agents.toml` is given to the running engine instead: running sessions
//! keep going); the settings and their tabs stay.

mod appearance_page;
mod components;
mod connection;
mod feeds;
mod notifications_page;
mod page;
mod pages;
mod providers;
mod providers_page;
mod space;
mod tree;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::{
    ConfiguredProvider, ConnectionCheck, ConnectionStatus, Engine, ModelChoice, Models, SourcesConfig, SourcesFile,
    account,
};
use gargouille_model::Timestamp;
use gargouille_source::{Auth, ConnectionConfig, FeedConfig, TokenUse};
use gargouille_ui::tokens::{ControlSize, Space};
use gargouille_ui::{
    AlertDialog, AlertVariant, Button, ButtonVariant, DocumentHead, IconName, Label, Notification, SidebarItem,
    SourceMark, Tab, open_alert_dialog, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, AnyView, App, Context, Entity, EventEmitter, SharedString, Subscription, Task, Window, div,
};

pub use self::connection::{add_connection, replace_token, write_token};
pub use self::feeds::add_feed;
use self::page::SettingsPageView;
pub(crate) use self::page::feed_about;
use self::pages::{AgentPage, AgentsPage};
use self::providers::ProviderCheck;
pub use self::providers::{add_provider, confirm_remove_provider};
pub(crate) use self::space::SettingsSpace;
pub(crate) use self::tree::{LastPage, SettingsWindow};
use crate::common::actions::{SettingsBack, WORKSPACE};
use crate::open_tabs::{Section, SettingsPage};
use crate::setup::off_the_ui;
use crate::shared_settings::SharedSettings;
use crate::state::{AgentsStore, Bridge, SyncStatus};
use crate::{Setup, text};

/// MOCKUP: the settings in one tab, drawn as variant A or B (`MOCKUP_SETTINGS=a|b`); unset, as
/// today.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OneTab {
    /// The tab is always "Settings"; an opened page's name is beside its way back.
    A,
    /// The tab is named after its page; the way back names the section.
    B,
    /// Round 2: no tab, a large modal over the window; the gear is a command at the rail's foot.
    C,
    /// C with the gear at the end of the title bar.
    CTitleBar,
    /// Round 3: the modal as a settings window, a search and a tree; the gear in the title bar.
    E,
    /// Round 2: a mode, the sections and the page in place of the list and the tabs.
    D,
}

impl OneTab {
    /// Whether the settings are a modal.
    pub(crate) fn modal(self) -> bool {
        matches!(self, Self::C | Self::CTitleBar | Self::E)
    }
}

/// MOCKUP: the variant drawn.
pub(crate) fn one_tab() -> Option<OneTab> {
    static CHOSEN: std::sync::LazyLock<Option<OneTab>> =
        std::sync::LazyLock::new(|| match std::env::var("MOCKUP_SETTINGS").as_deref() {
            Ok("a") => Some(OneTab::A),
            Ok("b") => Some(OneTab::B),
            Ok("c") => Some(OneTab::C),
            Ok("c2") => Some(OneTab::CTitleBar),
            Ok("e") => Some(OneTab::E),
            Ok("d") => Some(OneTab::D),
            _ => None,
        });
    *CHOSEN
}

/// The icon of `section`, in the side panel and on its tab.
fn section_icon(section: Section) -> IconName {
    match section {
        Section::Connections => IconName::Plug,
        Section::Providers => IconName::Brain,
        Section::Agents => IconName::Bot,
        Section::Appearance => IconName::Palette,
        Section::Notifications => IconName::Bell,
    }
}

/// What `section` is called, in the side panel and on its tab.
fn section_name(section: Section) -> SharedString {
    text(match section {
        Section::Connections => "settings.section.connections",
        Section::Providers => "settings.section.providers",
        Section::Agents => "settings.section.agents",
        Section::Appearance => "settings.section.appearance",
        Section::Notifications => "settings.section.notifications",
    })
}

/// Whether a connection has a token in the vault.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Stored,
    Missing,
    NotNeeded,
}

/// Who a connection's token belongs to, as the source said when asked.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Check {
    /// Being asked.
    Checking,
    /// What its tokens are and may do (the write token's when one is stored), and when that
    /// was said.
    Signed { check: Box<ConnectionCheck>, at: Timestamp },
    /// The source could not tell: why.
    Failed(SharedString),
}

/// What the settings show, shared by every settings tab, whatever the engine: `sources.toml`,
/// the tokens kept, and what the running engine says of each connection; the AI providers; and the
/// stores of what has one of its own (the agents).
pub struct Settings {
    setup: Arc<Setup>,
    /// Opens a settings page in a tab, from a page or the side panel.
    open: OpenPage,
    /// What `sources.toml` says, or why it cannot be read.
    sources: Result<SourcesConfig, SharedString>,
    tokens: HashMap<String, Token>,
    /// The connections with a write token in the vault.
    write_tokens: HashSet<String>,
    /// The running engine and its bridge, when it started.
    engine: Option<(Arc<Engine>, Entity<Bridge>)>,
    /// Who each connection's token belongs to, asked to the running engine.
    checks: HashMap<String, Check>,
    /// The checks in flight, by connection; a new one replaces (cancels) the last.
    checking: HashMap<String, Task<()>>,
    /// Looking up which tokens are stored.
    lookup: Option<Task<()>>,
    /// Removing tokens, by what goes (a connection's tokens, a write token): each runs to its
    /// end, another removal does not cancel it.
    removing: HashMap<String, Task<()>>,
    /// Following the running engine's status.
    status_changes: Option<Subscription>,
    /// The coding agents.
    agents: Entity<AgentsStore>,
    _agents_changes: Subscription,
    /// The AI providers, as the running engine read them, or why it could not; `None` until it
    /// answered.
    providers: Option<Result<Vec<ConfiguredProvider>, SharedString>>,
    /// Asking the running engine for the providers.
    listing_providers: Option<Task<()>>,
    /// What each provider's last test found, with the running engine.
    provider_checks: HashMap<String, ProviderCheck>,
    /// The provider tests in flight, by provider; a new one replaces (cancels) the last.
    provider_testing: HashMap<String, Task<()>>,
    /// Removing a provider.
    removing_provider: Option<Task<()>>,
    /// A sign-in to a known provider in the browser, or why the last one gave no key.
    signing_in: Option<providers::SigningIn>,
    /// Asking the engine for the page of a signed-in key, to open it.
    opening_key_page: Option<Task<()>>,
    /// The models of Gargouille's own calls (`providers.toml`'s `[models]`), as the running
    /// engine read them with the providers.
    models: Models,
    /// The model of the briefs being written, and its writing.
    choosing_model: Option<(Option<ModelChoice>, Task<()>)>,
    /// The model chosen while another was written: written next.
    queued_model: Option<providers::Queued>,
    /// `settings.toml`: where new sessions' folders are made, how the windows look.
    app: Entity<SharedSettings>,
    /// Following `settings.toml`'s changes.
    _app_changes: Subscription,
}

/// What the engine starts on changed (`sources.toml`, `agents.toml`, a token): it has to start
/// again to read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineFilesChanged;

impl EventEmitter<EngineFilesChanged> for Settings {}

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("checks", &self.checks)
            .finish_non_exhaustive()
    }
}

impl Settings {
    /// The settings of `setup` and of `agents`; their pages open others through `open`. [`EngineFilesChanged`]
    /// says when the engine has to start again.
    pub(crate) fn new(setup: Arc<Setup>, agents: Entity<AgentsStore>, open: OpenPage, cx: &mut Context<Self>) -> Self {
        let app = SharedSettings::install(setup.settings.clone(), cx);
        let app_changes = cx.observe(&app, |_, _, cx| cx.notify());
        let agents_changes = cx.observe(&agents, |_, _, cx| cx.notify());
        let mut settings = Self {
            setup,
            open,
            sources: Err(SharedString::default()),
            tokens: HashMap::new(),
            write_tokens: HashSet::new(),
            engine: None,
            checks: HashMap::new(),
            checking: HashMap::new(),
            lookup: None,
            removing: HashMap::new(),
            status_changes: None,
            agents,
            _agents_changes: agents_changes,
            providers: None,
            listing_providers: None,
            provider_checks: HashMap::new(),
            provider_testing: HashMap::new(),
            removing_provider: None,
            signing_in: None,
            opening_key_page: None,
            models: Models::default(),
            choosing_model: None,
            queued_model: None,
            app,
            _app_changes: app_changes,
        };
        settings.reload(cx);
        settings
    }

    /// The engine started (`bridge` is on it), or did not: what was asked of the last one goes.
    pub fn set_engine(&mut self, bridge: Option<Entity<Bridge>>, cx: &mut Context<Self>) {
        self.engine = bridge.map(|bridge| (Arc::clone(bridge.read(cx).engine()), bridge));
        self.status_changes = self
            .status(cx)
            .cloned()
            .map(|status| cx.observe(&status, |_, _, cx| cx.notify()));
        self.checks.clear();
        self.checking.clear();
        self.providers = None;
        self.listing_providers = None;
        self.provider_checks.clear();
        self.provider_testing.clear();
        // A removal the old engine did not finish says nothing: it stopped with it.
        self.removing_provider = None;
        // A sign-in the old engine listened for ended with it.
        self.signing_in = None;
        self.opening_key_page = None;
        self.models = Models::default();
        self.choosing_model = None;
        self.queued_model = None;
        cx.notify();
    }

    /// What opens a settings page, from a page or the side panel.
    pub(crate) fn opener(&self) -> OpenPage {
        Rc::clone(&self.open)
    }

    /// Where, among tabs showing `pages` in order, those of connections no longer in
    /// `sources.toml`, and of agents no longer configured, are: to close them.
    pub(crate) fn gone<'a>(&self, pages: impl Iterator<Item = Option<&'a SettingsPage>>, cx: &App) -> Vec<usize> {
        let agents = self.agents.read(cx);
        pages
            .enumerate()
            .filter_map(|(index, page)| match page {
                Some(SettingsPage::Connection(id)) if self.connection(id).is_none() => Some(index),
                Some(SettingsPage::Agent(id)) if agents.unreadable().is_none() && agents.get(id).is_none() => {
                    Some(index)
                }
                _ => None,
            })
            .collect()
    }

    /// The name of `page`: the section's, the connection's host, or the agent's.
    #[must_use]
    pub fn page_name(&self, page: &SettingsPage, cx: &App) -> SharedString {
        match page {
            SettingsPage::Section(section) => section_name(*section),
            SettingsPage::Agent(id) => self
                .agents
                .read(cx)
                .get(id)
                .map_or_else(|| id.clone(), |agent| agent.name.clone())
                .into(),
            SettingsPage::Connection(id) => self
                .connection(id)
                .map_or_else(|| id.clone(), |connection| host(&connection.url))
                .into(),
        }
    }

    /// The tab of `page`, as its row in the side panel shows it: the section's icon, the
    /// connection's mark, an agent's icon.
    #[must_use]
    pub fn page_tab(&self, page: &SettingsPage, cx: &App) -> Tab {
        let name = self.page_name(page, cx);
        match one_tab() {
            Some(OneTab::A | OneTab::C | OneTab::CTitleBar | OneTab::D | OneTab::E) => {
                return Tab::new(text("place.settings")).icon(IconName::Settings);
            }
            Some(OneTab::B) => return Tab::new(name).icon(IconName::Settings),
            None => {}
        }
        match page {
            SettingsPage::Section(section) => Tab::new(name).icon(section_icon(*section)),
            SettingsPage::Agent(_) => Tab::new(name).icon(IconName::Bot),
            SettingsPage::Connection(id) => {
                let id = id.clone();
                let source = self
                    .connection(&id)
                    .and_then(|connection| self.setup.kind(&connection.kind))
                    .map(|kind| kind.identity());
                match source {
                    Some(source) => Tab::new(name).leading(move |_, _| {
                        SourceMark::new(format!("settings-tab-mark-{id}"), source).into_any_element()
                    }),
                    None => Tab::new(name).icon(IconName::Plug),
                }
            }
        }
    }

    /// The running engine, when it started.
    pub(crate) fn engine(&self) -> Option<Arc<Engine>> {
        self.engine.as_ref().map(|(engine, _)| Arc::clone(engine))
    }

    /// The running engine's status.
    fn status<'a>(&self, cx: &'a App) -> Option<&'a Entity<SyncStatus>> {
        self.engine.as_ref().map(|(_, bridge)| bridge.read(cx).status())
    }

    /// The app's files, tokens and source kinds.
    pub(crate) fn setup(&self) -> &Arc<Setup> {
        &self.setup
    }

    /// The connections in `sources.toml`; none when it cannot be read.
    pub(crate) fn connections(&self) -> &[ConnectionConfig] {
        self.sources
            .as_ref()
            .map_or(&[][..], |sources| sources.connections.as_slice())
    }

    /// The connection `id`, if `sources.toml` has it.
    pub(crate) fn connection(&self, id: &str) -> Option<&ConnectionConfig> {
        self.connections().iter().find(|connection| connection.id == id)
    }

    /// The feed `id`, if `sources.toml` has it.
    pub(crate) fn feed(&self, id: &str) -> Option<&FeedConfig> {
        self.sources
            .as_ref()
            .ok()
            .and_then(|sources| sources.feeds.iter().find(|feed| feed.id == id))
    }

    /// The feeds read through connection `id`.
    fn feeds_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a FeedConfig> + 'a {
        self.sources
            .as_ref()
            .map_or(&[][..], |sources| sources.feeds.as_slice())
            .iter()
            .filter(move |feed| feed.connection == id)
    }

    /// Reads `sources.toml` again, and which tokens are stored.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.sources = SourcesConfig::load(&self.setup.sources).map_err(|error| error.to_string().into());
        let asks: Vec<(String, bool)> = self
            .connections()
            .iter()
            .map(|connection| (connection.id.clone(), connection.auth == Auth::Token))
            .collect();
        let vault = Arc::clone(&self.setup.vault);
        self.lookup = Some(cx.spawn(async move |settings, cx| {
            let (mut tokens, mut write_tokens) = (HashMap::new(), HashSet::new());
            for (id, needs) in asks {
                let token = if needs {
                    let name = account(&id, TokenUse::Write);
                    if off_the_ui(&vault, move |vault| vault.has(name)).await == Ok(true) {
                        write_tokens.insert(id.clone());
                    }
                    let name = account(&id, TokenUse::Read);
                    match off_the_ui(&vault, move |vault| vault.has(name)).await {
                        Ok(true) => Token::Stored,
                        _ => Token::Missing,
                    }
                } else {
                    Token::NotNeeded
                };
                tokens.insert(id, token);
            }
            let _ = settings.update(cx, |settings, cx| {
                settings.tokens = tokens;
                settings.write_tokens = write_tokens;
                settings.lookup = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// `sources.toml` or a token changed: read them again, and ask for the engine
    /// to start again on them ([`EngineFilesChanged`]).
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
        cx.emit(EngineFilesChanged);
    }

    /// Asks the running engine who `id`'s token belongs to: the "Test connection".
    pub fn check(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some((engine, _)) = &self.engine else {
            self.checks
                .insert(id.to_owned(), Check::Failed(text("settings.check.no_engine")));
            cx.notify();
            return;
        };
        let call = engine.account(id.to_owned());
        let key = id.to_owned();
        let task = cx.spawn(async move |settings, cx| {
            let outcome = call.await;
            let _ = settings.update(cx, |settings, cx| {
                let check = match outcome {
                    Ok(check) => {
                        // The check read the keychain: whether a write token is there is known
                        // anew.
                        if check.write.is_some() {
                            settings.write_tokens.insert(key.clone());
                        } else {
                            settings.write_tokens.remove(&key);
                        }
                        Check::Signed {
                            check: Box::new(check),
                            at: Timestamp::now(),
                        }
                    }
                    Err(error) => Check::Failed(error.to_string().into()),
                };
                settings.checking.remove(&key);
                settings.checks.insert(key, check);
                cx.notify();
            });
        });
        self.checks.insert(id.to_owned(), Check::Checking);
        self.checking.insert(id.to_owned(), task);
        cx.notify();
    }

    /// Asks who each connection with a token signs in as, once per engine: the connections'
    /// pages show the login and whether it can act.
    fn check_all_once(&mut self, cx: &mut Context<Self>) {
        if self.engine.is_none() {
            return;
        }
        let unasked: Vec<String> = self
            .connections()
            .iter()
            .filter(|connection| connection.auth == Auth::Token && !self.checks.contains_key(&connection.id))
            .map(|connection| connection.id.clone())
            .collect();
        for id in unasked {
            self.check(&id, cx);
        }
    }

    /// `page` is shown, in a tab: what it shows is asked to the running engine, once per engine
    /// (who each connection signs in as; the AI providers and what each speaks). The pages that
    /// are views of their own ask for it themselves.
    pub(crate) fn shown(&mut self, page: &SettingsPage, cx: &mut Context<Self>) {
        match page {
            SettingsPage::Section(Section::Connections) | SettingsPage::Connection(_) => self.check_all_once(cx),
            SettingsPage::Section(Section::Providers) => self.providers_once(cx),
            SettingsPage::Section(Section::Agents | Section::Appearance | Section::Notifications)
            | SettingsPage::Agent(_) => {}
        }
    }

    /// What the running engine says of connection `id`.
    fn status_of(&self, id: &str, cx: &App) -> Option<ConnectionStatus> {
        self.status(cx)?.read(cx).get().connections.get(id).cloned()
    }

    /// The errors of the feeds, by feed, as the running engine says them.
    fn feed_errors(&self, cx: &App) -> BTreeMap<String, String> {
        let Some(status) = self.status(cx) else {
            return BTreeMap::new();
        };
        status
            .read(cx)
            .get()
            .feeds
            .iter()
            .filter_map(|(id, feed)| Some((id.clone(), feed.error.clone()?)))
            .collect()
    }

    /// What is wrong with connection `id`, if anything: no token kept, what the engine last
    /// failed on, or that it cannot be reached.
    fn problem(&self, id: &str, cx: &App) -> Option<SharedString> {
        if self.tokens.get(id) == Some(&Token::Missing) {
            return Some(text("settings.token.missing"));
        }
        let status = self.status_of(id, cx)?;
        if let Some(error) = status.error {
            return Some(error.into());
        }
        status.offline_since.map(|_| text("settings.offline"))
    }

    /// Removes connection `id`, its feeds and both its tokens.
    fn remove_connection(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let removed = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            file.remove_connection(id)?;
            file.save()
        });
        if let Err(error) = removed {
            push_notification(
                window,
                cx,
                Notification::new(AlertVariant::Destructive, error.to_string()),
            );
            return;
        }
        let vault = Arc::clone(&self.setup.vault);
        let id = id.to_owned();
        self.checks.remove(&id);
        self.checking.remove(&id);
        self.changed(cx);
        let key = format!("connection/{id}");
        if self.removing.contains_key(&key) {
            // Already going.
            return;
        }
        let task_key = key.clone();
        let task = cx.spawn(async move |settings, cx| {
            // Both tokens go: nothing is left in the keychain for a connection that is gone.
            for usage in [TokenUse::Read, TokenUse::Write] {
                let name = account(&id, usage);
                if let Err(error) = off_the_ui(&vault, move |vault| vault.delete(name)).await {
                    tracing::warn!("cannot remove a token of {id}: {error}");
                }
            }
            let _ = settings.update(cx, |settings, cx| {
                settings.removing.remove(&task_key);
                cx.notify();
            });
        });
        self.removing.insert(key, task);
    }

    /// Removes connection `id`'s write token: it acts with its read token again.
    fn remove_write_token(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let vault = Arc::clone(&self.setup.vault);
        let id = id.to_owned();
        let key = format!("write/{id}");
        if self.removing.contains_key(&key) {
            // Already going.
            return;
        }
        let task_key = key.clone();
        let task = cx.spawn_in(window, async move |settings, cx| {
            let name = account(&id, TokenUse::Write);
            let removed = off_the_ui(&vault, move |vault| vault.delete(name)).await;
            let _ = settings.update_in(cx, |settings, window, cx| {
                settings.removing.remove(&task_key);
                match removed {
                    Ok(()) => settings.changed(cx),
                    Err(error) => push_notification(
                        window,
                        cx,
                        Notification::new(
                            AlertVariant::Destructive,
                            format!("{}: {error}", text("settings.error.keychain")),
                        ),
                    ),
                }
            });
        });
        self.removing.insert(key, task);
    }

    /// Hides connection `connection`'s default view `view` (#420), or shows it again: written to
    /// `sources.toml`, the engine starts again without it, or with it. Whether it was written;
    /// what went wrong is told.
    pub fn set_view_hidden(
        &mut self,
        connection: &str,
        view: &str,
        hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let written = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            file.set_view_hidden(connection, view, hidden)?;
            file.save()
        });
        match written {
            Ok(()) => {
                self.changed(cx);
                true
            }
            Err(error) => {
                push_notification(
                    window,
                    cx,
                    Notification::new(AlertVariant::Destructive, error.to_string()),
                );
                false
            }
        }
    }

    /// Removes feed `id`; its connection stays.
    fn remove_feed(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let removed = SourcesFile::open(&self.setup.sources).and_then(|mut file| {
            file.remove_feed(id)?;
            file.save()
        });
        match removed {
            Ok(()) => self.changed(cx),
            Err(error) => push_notification(
                window,
                cx,
                Notification::new(AlertVariant::Destructive, error.to_string()),
            ),
        }
    }
}

/// Asks before removing connection `id` from `settings`, then removes it.
pub fn confirm_remove(settings: &Entity<Settings>, id: &str, window: &mut Window, cx: &mut App) {
    let host = settings
        .read(cx)
        .connection(id)
        .map_or_else(|| id.to_owned(), |connection| host(&connection.url));
    let (settings, id) = (settings.downgrade(), id.to_owned());
    open_alert_dialog(window, cx, move |_, _| {
        let (settings, id) = (settings.clone(), id.clone());
        AlertDialog::new(
            rust_i18n::t!("settings.remove.title", connection = host).into_owned(),
            text("settings.remove.description"),
            text("settings.remove.ok"),
            text("dialog.cancel"),
        )
        .destructive()
        .on_confirm(move |window, cx| {
            let _ = settings.update(cx, |settings, cx| settings.remove_connection(&id, window, cx));
        })
    });
}

/// Asks before removing connection `id`'s write token from `settings`, then removes it.
pub fn confirm_remove_write_token(settings: &Entity<Settings>, id: &str, window: &mut Window, cx: &mut App) {
    let host = settings
        .read(cx)
        .connection(id)
        .map_or_else(|| id.to_owned(), |connection| host(&connection.url));
    let (settings, id) = (settings.downgrade(), id.to_owned());
    open_alert_dialog(window, cx, move |_, _| {
        let (settings, id) = (settings.clone(), id.clone());
        AlertDialog::new(
            rust_i18n::t!("settings.write_token.remove.title", connection = host).into_owned(),
            text("settings.write_token.remove.description"),
            text("settings.remove.ok"),
            text("dialog.cancel"),
        )
        .destructive()
        .on_confirm(move |window, cx| {
            let _ = settings.update(cx, |settings, cx| settings.remove_write_token(&id, window, cx));
        })
    });
}

/// The host of a connection's address: `https://github.com/` → `github.com`.
pub(crate) fn host(url: &str) -> String {
    let rest = url.trim().strip_prefix("https://").unwrap_or(url.trim());
    rest.trim_end_matches('/').to_owned()
}

/// A settings tab: what it shows, and its page.
pub struct SettingsTab {
    page: SettingsPage,
    view: AnyView,
    /// MOCKUP: the section the page was opened from, kept as it was, to go back to.
    behind: Option<(SettingsPage, AnyView)>,
}

impl std::fmt::Debug for SettingsTab {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SettingsTab")
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

/// What opens a settings page from a page: a connection's tab from its row, the Connections from
/// an empty inbox.
pub type OpenPage = Rc<dyn Fn(SettingsPage, &mut Window, &mut App)>;

impl SettingsTab {
    /// A tab showing `page` of `settings`; its page opens others through `open`.
    pub fn new(
        settings: &Entity<Settings>,
        page: SettingsPage,
        open: OpenPage,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        settings.update(cx, |settings, cx| settings.shown(&page, cx));
        let (agents, app, data) = {
            let settings = settings.read(cx);
            (settings.agents.clone(), settings.app.clone(), settings.setup.data())
        };
        let view = match &page {
            SettingsPage::Section(Section::Agents) => cx.new(|cx| AgentsPage::new(agents, app, data, open, cx)).into(),
            SettingsPage::Agent(id) => cx.new(|cx| AgentPage::new(agents, settings, id.clone(), cx)).into(),
            _ => cx
                .new(|cx| SettingsPageView::new(settings.clone(), page.clone(), open, window, cx))
                .into(),
        };
        Self {
            page,
            view,
            behind: None,
        }
    }

    /// MOCKUP: shows `page` in this tab instead of what it shows; a section left for one of its
    /// connections or agents is kept, to go back to.
    pub(crate) fn go(
        &mut self,
        settings: &Entity<Settings>,
        page: SettingsPage,
        open: OpenPage,
        window: &mut Window,
        cx: &mut App,
    ) {
        if page == self.page {
            return;
        }
        if self.behind.as_ref().is_some_and(|(behind, _)| *behind == page) {
            self.back();
            return;
        }
        let from_its_section = self.page == SettingsPage::Section(page.section());
        let new = Self::new(settings, page, open, window, cx);
        let old = std::mem::replace(self, new);
        self.behind = from_its_section.then_some((old.page, old.view));
    }

    /// MOCKUP: back to the section the page was opened from; whether there was one.
    pub(crate) fn back(&mut self) -> bool {
        let Some((page, view)) = self.behind.take() else {
            return false;
        };
        (self.page, self.view) = (page, view);
        true
    }

    /// MOCKUP: `head` with the way back, when a connection or an agent is shown.
    pub(crate) fn head(&self, head: DocumentHead, settings: &Settings, cx: &App) -> DocumentHead {
        self.way_back(settings, cx)
            .into_iter()
            .fold(head, DocumentHead::leading)
    }

    /// MOCKUP: the way back and the name of the connection or the agent shown; none on a section.
    pub(crate) fn way_back(&self, settings: &Settings, cx: &App) -> Vec<AnyElement> {
        let Some(variant) = one_tab() else { return Vec::new() };
        let mark = match &self.page {
            SettingsPage::Section(_) => return Vec::new(),
            SettingsPage::Agent(_) => IconName::Bot.into_any_element(),
            SettingsPage::Connection(id) => settings
                .connection(id)
                .and_then(|connection| settings.setup.kind(&connection.kind))
                .map_or_else(
                    || IconName::Plug.into_any_element(),
                    |kind| SourceMark::new("settings-head-mark", kind.identity()).into_any_element(),
                ),
        };
        let section = section_name(self.page.section());
        let label = rust_i18n::t!("settings.back", section = section).into_owned();
        let back = match variant {
            OneTab::A | OneTab::C | OneTab::CTitleBar | OneTab::D | OneTab::E => {
                Button::icon("settings-back", IconName::ArrowLeft, label)
            }
            OneTab::B => Button::new("settings-back", section)
                .leading_icon(IconName::ArrowLeft)
                .accessible_name(label.clone())
                .tooltip(label),
        }
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .shortcut(&SettingsBack, Some(WORKSPACE))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(SettingsBack), cx));
        match variant {
            OneTab::B => vec![back.into_any_element()],
            _ => vec![
                back.into_any_element(),
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Xs)
                    .child(mark)
                    .child(
                        Label::new(self.name(settings, cx))
                            .id("settings-head-name")
                            .font_weight(gpui_kit::FontWeight::SEMIBOLD),
                    )
                    .into_any_element(),
            ],
        }
    }

    /// What it shows.
    #[must_use]
    pub fn page(&self) -> &SettingsPage {
        &self.page
    }

    /// Its page.
    #[must_use]
    pub fn view(&self) -> &AnyView {
        &self.view
    }

    /// Its name ([`Settings::page_name`]).
    #[must_use]
    pub fn name(&self, settings: &Settings, cx: &App) -> SharedString {
        settings.page_name(&self.page, cx)
    }

    /// Its tab ([`Settings::page_tab`]).
    #[must_use]
    pub fn tab(&self, settings: &Settings, cx: &App) -> Tab {
        settings.page_tab(&self.page, cx)
    }
}

/// The settings' sections, `active`'s highlighted; choosing one opens its tab through `open`.
pub fn sections_list(active: Option<Section>, open: &OpenPage) -> impl IntoElement {
    Section::ALL
        .into_iter()
        .fold(div().flex().flex_col().p(Space::Xs), |list, section| {
            let open = Rc::clone(open);
            list.child(
                SidebarItem::new(format!("settings-section-{}", section.id()), section_name(section))
                    .icon(section_icon(section))
                    .active(Some(section) == active)
                    .on_click(move |_, window, cx| open(SettingsPage::Section(section), window, cx)),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::host;

    #[test]
    fn a_host_is_the_address_without_its_scheme() {
        assert_eq!(host("https://github.com"), "github.com");
        assert_eq!(host("https://gitlab.example.com/"), "gitlab.example.com");
    }
}
