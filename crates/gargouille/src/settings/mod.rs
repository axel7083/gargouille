//! The Settings place: its side panel lists the sections ([`Section`]), each opening its own tab
//! ([`SettingsPage`]), and a connection opened from the Connections, or an agent from the
//! Agents, gets a tab of its own.
//!
//! What the pages show comes from [`Settings`]: `sources.toml`, which tokens the keychain holds,
//! what the running engine says of each connection and who its token belongs to; `agents.toml`,
//! and what each agent says of itself. A change (a connection added in its dialog, a feed removed,
//! a default agent) is written through `SourcesFile`, `AgentsFile` and the vault, then the engine
//! starts again on it (`agents.toml` is given to the running engine instead: running sessions
//! keep going); the settings and their tabs stay.

mod agent_start;
mod agents;
mod agents_page;
mod appearance_page;
mod connection;
mod feeds;
mod layout;
mod notifications_page;
mod page;
mod providers;
mod providers_page;
mod sessions_root;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::{
    AgentsConfig, ConfiguredProvider, ConnectionCheck, ConnectionStatus, Engine, ModelChoice, Models, SourcesConfig,
    SourcesFile, account,
};
use gargouille_model::Timestamp;
use gargouille_source::{Auth, ConnectionConfig, FeedConfig, TokenUse};
use gargouille_ui::{
    AlertDialog, AlertVariant, IconName, Notification, PanelHeader, SidePanel, SidebarItem, SourceMark, Tab,
    open_alert_dialog, push_notification,
};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, SharedString, Subscription, Task, WeakEntity, Window, div};

use self::agents::AgentCheck;
pub use self::agents::{add_agent, confirm_remove_agent};
pub use self::connection::{add_connection, replace_token, write_token};
pub use self::feeds::add_feed;
pub use self::page::SettingsPageView;
pub(crate) use self::page::feed_about;
use self::providers::ProviderCheck;
pub use self::providers::{add_provider, confirm_remove_provider};
use crate::setup::off_the_ui;
use crate::shared_settings::SharedSettings;
use crate::state::SyncStatus;
use crate::{Setup, Workspace, text};

/// A section of the settings, listed in the Settings place's side panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    /// The forges and trackers Gargouille reads, and their feeds.
    Connections,
    /// The endpoints serving models.
    Providers,
    /// The coding agents.
    Agents,
    /// How the window looks.
    Appearance,
    /// What Gargouille tells, and how.
    Notifications,
}

impl Section {
    /// Every section, in the side panel's order.
    pub const ALL: [Self; 5] = [
        Self::Connections,
        Self::Providers,
        Self::Agents,
        Self::Appearance,
        Self::Notifications,
    ];

    /// Its id, in element ids and translation keys.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Connections => "connections",
            Self::Providers => "providers",
            Self::Agents => "agents",
            Self::Appearance => "appearance",
            Self::Notifications => "notifications",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::Connections => IconName::Plug,
            Self::Providers => IconName::Brain,
            Self::Agents => IconName::Bot,
            Self::Appearance => IconName::Palette,
            Self::Notifications => IconName::Bell,
        }
    }

    /// What it is called.
    #[must_use]
    pub fn name(self) -> SharedString {
        text(&format!("settings.section.{}", self.id()))
    }
}

/// What a settings tab shows: a section, one connection or one agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsPage {
    /// A section's page.
    Section(Section),
    /// The connection with this id: its account and feeds.
    Connection(String),
    /// The agent with this id: how it reaches its model, what it supports.
    Agent(String),
}

impl SettingsPage {
    /// The section it belongs to, highlighted in the side panel.
    #[must_use]
    pub fn section(&self) -> Section {
        match self {
            Self::Section(section) => *section,
            Self::Connection(_) => Section::Connections,
            Self::Agent(_) => Section::Agents,
        }
    }

    /// Its name: the section's, the connection's host, or the agent's.
    #[must_use]
    pub fn name(&self, settings: &Settings) -> SharedString {
        match self {
            SettingsPage::Section(section) => section.name(),
            SettingsPage::Agent(id) => settings
                .agent(id)
                .map_or_else(|| id.clone(), |agent| agent.name.clone())
                .into(),
            SettingsPage::Connection(id) => settings
                .connection(id)
                .map_or_else(|| id.clone(), |connection| host(&connection.url))
                .into(),
        }
    }

    /// Its tab, as its row in the side panel shows it: the section's icon, the connection's mark,
    /// an agent's icon.
    #[must_use]
    pub fn tab(&self, settings: &Settings) -> Tab {
        let name = self.name(settings);
        match self {
            SettingsPage::Section(section) => Tab::new(name).icon(section.icon()),
            SettingsPage::Agent(_) => Tab::new(name).icon(IconName::Bot),
            SettingsPage::Connection(id) => {
                let id = id.clone();
                let source = settings
                    .connection(&id)
                    .and_then(|connection| settings.setup.kind(&connection.kind))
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
/// the tokens kept, and what the running engine says of each connection; `agents.toml`, and what
/// each agent says of itself.
pub struct Settings {
    setup: Arc<Setup>,
    workspace: WeakEntity<Workspace>,
    /// What `sources.toml` says, or why it cannot be read.
    sources: Result<SourcesConfig, SharedString>,
    tokens: HashMap<String, Token>,
    /// The connections with a write token in the vault.
    write_tokens: HashSet<String>,
    /// The running engine and its status, when it started.
    engine: Option<(Arc<Engine>, Entity<SyncStatus>)>,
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
    /// What `agents.toml` says, with Gargouille's own agents, or why it cannot be read.
    agents: Result<AgentsConfig, SharedString>,
    /// Where each agent's program was found, on the login shell's `PATH`.
    found: HashMap<String, std::path::PathBuf>,
    /// Waiting for the login shell's `PATH`, or asking it again.
    resolving: Option<Task<()>>,
    /// What each agent said about itself, asked to the running engine.
    agent_checks: HashMap<String, AgentCheck>,
    /// The agent checks in flight, by agent; a new one replaces (cancels) the last.
    agent_checking: HashMap<String, Task<()>>,
    /// Giving the running engine `agents.toml` as written.
    applying_agents: Option<Task<()>>,
    /// Reading an agent's secret the user asked to see, or removing one, by keychain account.
    agent_secrets: HashMap<String, Task<()>>,
    /// The agents' secrets the user asked to see, by keychain account: read then, dropped once
    /// hidden, or once written again.
    shown_secrets: HashMap<String, SharedString>,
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

impl std::fmt::Debug for Settings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Settings")
            .field("checks", &self.checks)
            .finish_non_exhaustive()
    }
}

impl Settings {
    /// The settings of `setup`; a change restarts `workspace`'s engine.
    pub fn new(setup: Arc<Setup>, workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        let app = SharedSettings::install(setup.settings.clone(), cx);
        let app_changes = cx.observe(&app, |_, _, cx| cx.notify());
        let mut settings = Self {
            setup,
            workspace,
            sources: Err(SharedString::default()),
            tokens: HashMap::new(),
            write_tokens: HashSet::new(),
            engine: None,
            checks: HashMap::new(),
            checking: HashMap::new(),
            lookup: None,
            removing: HashMap::new(),
            status_changes: None,
            agents: Err(SharedString::default()),
            found: HashMap::new(),
            resolving: None,
            agent_checks: HashMap::new(),
            agent_checking: HashMap::new(),
            applying_agents: None,
            agent_secrets: HashMap::new(),
            shown_secrets: HashMap::new(),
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
        settings.follow_programs(cx);
        settings
    }

    /// The engine started (with its status), or did not: what was asked of the last one goes.
    pub fn set_engine(&mut self, engine: Option<(Arc<Engine>, Entity<SyncStatus>)>, cx: &mut Context<Self>) {
        self.status_changes = engine
            .as_ref()
            .map(|(_, status)| cx.observe(status, |_, _, cx| cx.notify()));
        self.engine = engine;
        self.checks.clear();
        self.checking.clear();
        self.agent_checks.clear();
        self.agent_checking.clear();
        self.applying_agents = None;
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

    /// What opens a settings page from a page or the side panel: through the workspace, which
    /// outlives every frame the tabs are carried to.
    pub(crate) fn opener(&self) -> OpenPage {
        let workspace = self.workspace.clone();
        Rc::new(move |page, window, cx| {
            let _ = workspace.update(cx, |workspace, cx| workspace.open_page(page, window, cx));
        })
    }

    /// Where, among tabs showing `pages` in order, those of connections no longer in
    /// `sources.toml`, and of agents no longer configured, are: to close them.
    pub(crate) fn gone<'a>(&self, pages: impl Iterator<Item = Option<&'a SettingsPage>>) -> Vec<usize> {
        pages
            .enumerate()
            .filter_map(|(index, page)| match page {
                Some(SettingsPage::Connection(id)) if self.connection(id).is_none() => Some(index),
                Some(SettingsPage::Agent(id)) if self.agents.is_ok() && self.agent(id).is_none() => Some(index),
                _ => None,
            })
            .collect()
    }

    /// The running engine, when it started.
    pub(crate) fn engine(&self) -> Option<Arc<Engine>> {
        self.engine.as_ref().map(|(engine, _)| Arc::clone(engine))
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

    /// Reads `sources.toml` and `agents.toml` again, which tokens are stored and which agents
    /// are installed.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.sources = SourcesConfig::load(&self.setup.sources).map_err(|error| error.to_string().into());
        self.reload_agents();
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

    /// `sources.toml`, `agents.toml` or a token changed: read them again, and start the engine
    /// again on them.
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        self.reload(cx);
        let _ = self.workspace.update(cx, |workspace, cx| workspace.restart(cx));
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
    /// (who each connection signs in as; what the agents say of themselves; the AI providers and
    /// what each speaks).
    pub(crate) fn shown(&mut self, page: &SettingsPage, cx: &mut Context<Self>) {
        self.check_all_once(cx);
        self.check_agents_once(page, cx);
        self.providers_once(page, cx);
    }

    /// What the running engine says of connection `id`.
    fn status_of(&self, id: &str, cx: &App) -> Option<ConnectionStatus> {
        let (_, status) = self.engine.as_ref()?;
        status.read(cx).get().connections.get(id).cloned()
    }

    /// The errors of the feeds, by feed, as the running engine says them.
    fn feed_errors(&self, cx: &App) -> BTreeMap<String, String> {
        let Some((_, status)) = &self.engine else {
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
    view: Entity<SettingsPageView>,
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
        let view = cx.new(|cx| SettingsPageView::new(settings.clone(), page.clone(), open, window, cx));
        Self { page, view }
    }

    /// What it shows.
    #[must_use]
    pub fn page(&self) -> &SettingsPage {
        &self.page
    }

    /// Its page.
    #[must_use]
    pub fn view(&self) -> &Entity<SettingsPageView> {
        &self.view
    }

    /// Its name ([`SettingsPage::name`]).
    #[must_use]
    pub fn name(&self, settings: &Settings) -> SharedString {
        self.page.name(settings)
    }

    /// Its tab ([`SettingsPage::tab`]).
    #[must_use]
    pub fn tab(&self, settings: &Settings) -> Tab {
        self.page.tab(settings)
    }
}

/// The Settings place's side panel: its sections, `active`'s highlighted; choosing one opens its
/// tab through `open`.
pub fn sections_panel(active: Option<Section>, open: &OpenPage) -> SidePanel {
    let title = text("place.settings");
    let list = Section::ALL.into_iter().fold(
        div().flex().flex_col().p(gargouille_ui::tokens::Space::Xs),
        |list, section| {
            let open = Rc::clone(open);
            list.child(
                SidebarItem::new(format!("settings-section-{}", section.id()), section.name())
                    .icon(section.icon())
                    .active(Some(section) == active)
                    .on_click(move |_, window, cx| open(SettingsPage::Section(section), window, cx)),
            )
        },
    );
    SidePanel::new("settings-panel", title.clone())
        .header(PanelHeader::new("settings-header", title).on_collapse(
            crate::shell::collapse_label(crate::shell::Place::Settings),
            crate::shell::collapse_side_panel,
        ))
        .child(list)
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
