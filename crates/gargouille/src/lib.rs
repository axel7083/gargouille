//! The Gargouille app: its setup, its commands and its main window.
//!
//! `main.rs` only parses the command line and starts the app; everything else is here, so that
//! tests drive the same code.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gargouille_engine::Engine;
use gargouille_platform::AppIdentity;
use gargouille_ui::{SidePanelWidth, theme, tokens::Width};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, ElementId, Entity, FocusHandle, KeyBinding, Menu, MenuItem, Rems, SharedString,
    Subscription, Task, TitlebarOptions, Window, WindowOptions, div,
};

pub mod inbox;
pub mod item;
pub mod live;
pub mod sessions;
pub mod settings;
mod setup;
pub mod shell;
pub mod state;
pub mod status;
pub mod ui_state;
pub mod update;
pub mod views;

pub use setup::{Setup, Vault};

use crate::settings::Settings;
use crate::shell::{Place, SettingsCarry, Shell, Stopped};
use crate::state::{Ask, Bridge, Interrupt};
use crate::ui_state::{UiState, UiStateFile};

rust_i18n::i18n!("locales", fallback = "en");

gpui_kit::actions!(
    gargouille,
    [
        /// Quits the app.
        Quit,
        /// Shows the Settings place.
        OpenSettings,
        /// Shows the Inbox place.
        ShowInbox,
        /// Shows the Agents place.
        ShowAgents,
        /// Shows the Views place.
        ShowViews,
        /// Activates the next tab.
        NextTab,
        /// Activates the previous tab.
        PreviousTab,
        /// Closes the active tab.
        CloseTab
    ]
);

/// The platform's quit shortcut (`KeyBinding::new` takes no `secondary-` modifier).
#[cfg(target_os = "macos")]
const QUIT_KEYS: &str = "cmd-q";
#[cfg(not(target_os = "macos"))]
const QUIT_KEYS: &str = "ctrl-q";
#[cfg(target_os = "macos")]
const SETTINGS_KEYS: &str = "cmd-,";
#[cfg(not(target_os = "macos"))]
const SETTINGS_KEYS: &str = "ctrl-,";
/// The places' shortcuts, in the rail's order.
#[cfg(target_os = "macos")]
const PLACE_KEYS: [&str; 3] = ["cmd-1", "cmd-2", "cmd-3"];
#[cfg(not(target_os = "macos"))]
const PLACE_KEYS: [&str; 3] = ["ctrl-1", "ctrl-2", "ctrl-3"];
#[cfg(target_os = "macos")]
const CLOSE_TAB_KEYS: &str = "cmd-w";
#[cfg(not(target_os = "macos"))]
const CLOSE_TAB_KEYS: &str = "ctrl-w";
/// The key context of the main window, where its shortcuts apply.
const WORKSPACE: &str = "Workspace";
/// How long the window waits after the side panels stop being resized before it saves their width.
const SAVE_UI_STATE_AFTER: Duration = Duration::from_millis(500);

/// A UI string from `locales/ui.yml`.
fn text(key: &str) -> SharedString {
    rust_i18n::t!(key).into_owned().into()
}

/// Sets the app up: identity, fonts, gpui-kit, theme, commands and their key bindings.
/// Call once, before the first window.
///
/// # Errors
///
/// When the bundled fonts cannot be loaded.
pub fn init(cx: &mut App) -> anyhow::Result<()> {
    let app = AppIdentity::GARGOUILLE;
    cx.set_app_identity(app.id, app.name);
    theme::register_fonts(cx)?;
    gpui_kit::init(cx);
    theme::set_mode(cx.window_appearance().into(), cx);

    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys([
        KeyBinding::new(QUIT_KEYS, Quit, None),
        KeyBinding::new(SETTINGS_KEYS, OpenSettings, None),
        KeyBinding::new(PLACE_KEYS[0], ShowInbox, Some(WORKSPACE)),
        KeyBinding::new(PLACE_KEYS[1], ShowAgents, Some(WORKSPACE)),
        KeyBinding::new(PLACE_KEYS[2], ShowViews, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new(CLOSE_TAB_KEYS, CloseTab, Some(WORKSPACE)),
        // On the inbox's row selected, as its menu's entries.
        KeyBinding::new("n", inbox::MoveToNeedsMe, Some(inbox::KEY_CONTEXT)),
        KeyBinding::new("l", inbox::MoveToLater, Some(inbox::KEY_CONTEXT)),
        KeyBinding::new("d", inbox::ToggleDone, Some(inbox::KEY_CONTEXT)),
    ]);
    cx.set_menus([Menu {
        name: text("app.name"),
        items: vec![
            MenuItem::action(text("menu.settings"), OpenSettings),
            MenuItem::separator(),
            MenuItem::action(text("menu.quit"), Quit),
        ],
        disabled: false,
    }]);
    // Closing the last window quits, on every platform.
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    Ok(())
}

/// Opens the main window on `setup`: its engine starts here; when it cannot, the window says
/// why and offers the Settings place.
///
/// The window opens asynchronously: the task resolves to it once it is open, or to an error when
/// the platform cannot open one. Dropping the task cancels the window.
pub fn open_main_window(setup: Arc<Setup>, cx: &mut App) -> Task<anyhow::Result<(AnyWindowHandle, Entity<Workspace>)>> {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(text("app.name")),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            let ui_state = UiStateFile::load(setup.ui_state.clone());
            // The default without a stored width, whatever another window left.
            let width = ui_state
                .state()
                .side_panel_width
                .map_or(SidePanelWidth::default().0, side_panel_width);
            SidePanelWidth::set(width, cx);
            let resized = cx.observe_global::<SidePanelWidth>(Workspace::side_panels_resized);
            // When what had the focus goes (the list of a place left, a tab closed, the frame of a
            // restart), the workspace takes it back: its shortcuts would stop reaching it.
            let focus_lost = cx.on_focus_lost(window, |workspace, window, cx| window.focus(&workspace.focus, cx));
            let weak = cx.weak_entity();
            let settings = cx.new(|cx| Settings::new(Arc::clone(&setup), weak, cx));
            let mut workspace = Workspace {
                setup,
                content: Content::Starting,
                engine: None,
                settings,
                window: window.window_handle(),
                focus: cx.focus_handle(),
                interrupts: None,
                count: Vec::new(),
                counted: None,
                ui_state,
                pending: None,
                saving: None,
                _resized: resized,
                _focus_lost: focus_lost,
            };
            // Something has the focus, so the window's shortcuts reach the workspace.
            window.focus(&workspace.focus, cx);
            workspace.start(window, cx);
            workspace
        })
    })
}

/// The side panels' width stored as `rems`, within what a side panel may be.
fn side_panel_width(rems: f32) -> Rems {
    Rems(rems.clamp(Width::Sidebar.rems().0, Width::Sheet.rems().0))
}

/// The content of the main window.
pub struct Workspace {
    setup: Arc<Setup>,
    content: Content,
    engine: Option<Arc<Engine>>,
    /// What the settings show, whatever the engine: kept across restarts.
    settings: Entity<Settings>,
    /// The main window, which `restart` starts again in.
    window: AnyWindowHandle,
    focus: FocusHandle,
    /// Following the engine's interrupts; dropped with the engine.
    interrupts: Option<Subscription>,
    /// Following what needs the user, for the window's title; dropped with the engine.
    count: Vec<Subscription>,
    /// How many things need the user, as the window's title says.
    counted: Option<usize>,
    /// `ui.toml`: how the user left the window.
    ui_state: UiStateFile,
    /// What `ui.toml` is to say once the resizing stops; saved when the workspace goes, if it has
    /// not been yet.
    pending: Option<UiState>,
    /// Saving `ui.toml` once the resizing stops; replaced (so cancelled) by each new change.
    saving: Option<Task<()>>,
    _resized: Subscription,
    _focus_lost: Subscription,
}

impl std::fmt::Debug for Workspace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workspace")
            .field("content", &self.content)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
enum Content {
    /// Before the first start.
    Starting,
    Running(Entity<Shell>),
    Failed(Entity<Stopped>),
}

/// Groups the notifications of one item, so a newer one replaces the older.
struct ItemNotification;

/// Identifies the notification of one request of an agent's.
struct RequestNotification;

impl Workspace {
    /// Starts the engine on the setup's files and shows the frame, or why it could not start; the
    /// settings' tabs of the last frame stay.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let carry = match std::mem::replace(&mut self.content, Content::Starting) {
            Content::Starting => SettingsCarry::default(),
            Content::Running(shell) => shell.update(cx, |shell, _| shell.take_settings()),
            Content::Failed(stopped) => stopped.update(cx, |stopped, _| stopped.take_settings()),
        };
        self.interrupts = None;
        self.count.clear();
        self.engine = None;
        self.settings.update(cx, |settings, cx| settings.set_engine(None, cx));
        // The last engine's items and references go with it.
        live::install(None, cx);
        match self.setup.start_engine() {
            Ok(engine) => {
                let bridge = Bridge::new(Arc::clone(&engine), cx);
                let status = bridge.read(cx).status().clone();
                self.settings.update(cx, |settings, cx| {
                    settings.set_engine(Some((Arc::clone(&engine), status)), cx);
                });
                let setup = Arc::clone(&self.setup);
                let settings = self.settings.clone();
                let shell = cx.new(|cx| Shell::new(setup, bridge.clone(), settings, carry, window, cx));
                // Set before the bridge's first round applies: the items it reads show at once.
                let items = Rc::clone(bridge.read(cx).live());
                live::install(Some((items, Arc::clone(&engine), shell.downgrade())), cx);
                self.interrupts = Some(cx.subscribe_in(&bridge, window, Workspace::tell));
                // The title counts what needs the user: the inbox's items, the agents' requests.
                let inbox = bridge.read(cx).inbox().clone();
                let counted = bridge.clone();
                self.count = vec![
                    cx.observe_in(&bridge, window, |workspace, bridge, window, cx| {
                        workspace.show_count(Some(&bridge), window, cx);
                    }),
                    cx.observe_in(&inbox, window, move |workspace, _, window, cx| {
                        workspace.show_count(Some(&counted), window, cx);
                    }),
                ];
                self.show_count(Some(&bridge), window, cx);
                self.content = Content::Running(shell);
                self.engine = Some(engine);
            }
            Err(error) => {
                tracing::error!("cannot start the engine: {error:#}");
                let settings = self.settings.clone();
                let error: SharedString = format!("{error:#}").into();
                self.content = Content::Failed(cx.new(|cx| Stopped::new(error, settings, carry, cx)));
                self.show_count(None, window, cx);
            }
        }
        cx.notify();
    }

    /// Starts again on what the files say now, after the settings changed them: once the
    /// current update is over, in the main window.
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        let (handle, workspace) = (self.window, cx.entity());
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                // The old engine stops when its last holder (this, the bridge, the views) lets go.
                workspace.update(cx, |workspace, cx| workspace.start(window, cx));
            });
        });
    }

    /// The running engine, if it started.
    #[must_use]
    pub fn engine(&self) -> Option<&Arc<Engine>> {
        self.engine.as_ref()
    }

    /// The app's files, tokens and source kinds.
    #[must_use]
    pub fn setup(&self) -> &Arc<Setup> {
        &self.setup
    }

    /// What the settings show.
    #[must_use]
    pub fn settings(&self) -> &Entity<Settings> {
        &self.settings
    }

    /// Shows the Settings place, the Connections open when no settings page is.
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        match &self.content {
            Content::Running(shell) => shell.update(cx, Shell::show_settings),
            Content::Failed(stopped) => stopped.update(cx, Stopped::show_settings),
            Content::Starting => {}
        }
    }

    /// Opens settings page `page` in a tab of the frame shown, or brings its tab forward.
    pub fn open_page(&mut self, page: settings::SettingsPage, cx: &mut Context<Self>) {
        match &self.content {
            Content::Running(shell) => shell.update(cx, |shell, cx| shell.open_page(page, cx)),
            Content::Failed(stopped) => stopped.update(cx, |stopped, cx| stopped.open_page(page, cx)),
            Content::Starting => {}
        }
    }

    /// The frame of an engine that could not start, when it could not.
    #[must_use]
    pub fn stopped(&self) -> Option<&Entity<Stopped>> {
        match &self.content {
            Content::Failed(stopped) => Some(stopped),
            Content::Running(_) | Content::Starting => None,
        }
    }

    /// The frame, when the engine started.
    #[must_use]
    pub fn shell(&self) -> Option<&Entity<Shell>> {
        match &self.content {
            Content::Running(shell) => Some(shell),
            Content::Failed(_) | Content::Starting => None,
        }
    }

    /// The inbox's list, when the engine started.
    #[must_use]
    pub fn inbox<'a>(&'a self, cx: &'a App) -> Option<&'a Entity<inbox::InboxView>> {
        self.shell().map(|shell| shell.read(cx).inbox())
    }

    /// Acts on the frame, when the engine started.
    fn with_shell(&self, cx: &mut Context<Self>, act: impl FnOnce(&mut Shell, &mut Context<Shell>)) {
        if let Some(shell) = self.shell() {
            shell.update(cx, act);
        }
    }

    /// The side panels were resized: their width is saved once the resizing stops. Back to what
    /// is on disk, nothing is.
    fn side_panels_resized(&mut self, cx: &mut Context<Self>) {
        let state = UiState {
            side_panel_width: Some(SidePanelWidth::get(cx).0),
        };
        if state == self.ui_state.state() {
            self.pending = None;
            self.saving = None;
            return;
        }
        self.pending = Some(state);
        self.saving = Some(cx.spawn(async move |workspace, cx| {
            cx.background_executor().timer(SAVE_UI_STATE_AFTER).await;
            let _ = workspace.update(cx, |workspace, _| workspace.save_ui_state());
        }));
    }

    /// Writes what `ui.toml` is to say, if anything: a few bytes, so at once, on this thread. When
    /// it fails, it is still to say.
    fn save_ui_state(&mut self) {
        let Some(state) = self.pending.take() else { return };
        if let Err(error) = self.ui_state.save(state) {
            tracing::warn!("cannot write {}: {error}", self.ui_state.path().display());
            self.pending = Some(state);
        }
    }

    /// Says in the window's title how many things need the user (`bridge`'s count; none without
    /// an engine): the platforms offer no badge on the dock or the taskbar through gpui.
    fn show_count(&mut self, bridge: Option<&Entity<Bridge>>, window: &mut Window, cx: &mut Context<Self>) {
        let count = bridge.map_or(0, |bridge| bridge.read(cx).needs_you(cx));
        if self.counted == Some(count) {
            return;
        }
        self.counted = Some(count);
        window.set_window_title(&window_title(count));
    }

    /// Tells the user about something that needs them, while they are away from the window, in
    /// the system's notification center: a new item that needs them, or what an agent asks. A
    /// click brings the window forward, on the item's tab or the session's. In the window, the
    /// inbox, the sessions and the title show it already.
    fn tell(&mut self, bridge: &Entity<Bridge>, interrupt: &Interrupt, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_window_active() {
            return;
        }
        let Some(shell) = self.shell().cloned() else { return };
        let note = match interrupt {
            Interrupt::Item { key, title } => {
                let key = key.clone();
                Notification::new()
                    .id1::<ItemNotification>(ElementId::Name(key.to_string().into()))
                    .title(text("notification.needs_you"))
                    // Plain text: some notification daemons read markup in the body.
                    .message(escape_markup(title))
                    .on_click(move |_, window, cx| {
                        window.activate_window();
                        shell.update(cx, |shell, cx| shell.open_item(key.clone(), window, cx));
                    })
            }
            Interrupt::Asks {
                session,
                request,
                ask,
                what,
            } => {
                let name = bridge
                    .read(cx)
                    .sessions()
                    .read(cx)
                    .rows()
                    .iter()
                    .find(|row| row.key == *session)
                    .map_or_else(
                        || rust_i18n::t!("session.title.untitled", number = session.0).into_owned(),
                        |row| row.title.to_string(),
                    );
                let title = match ask {
                    Ask::Permission => text("notification.permission"),
                    Ask::Question => text("notification.question"),
                };
                let message = if what.is_empty() {
                    name
                } else {
                    rust_i18n::t!("notification.asks", session = name, what = what).into_owned()
                };
                let session = *session;
                Notification::new()
                    .id1::<RequestNotification>(ElementId::Integer(request.0))
                    .title(title)
                    .message(escape_markup(&message))
                    .on_click(move |_, window, cx| {
                        window.activate_window();
                        shell.update(cx, |shell, cx| shell.open_asking(session, window, cx));
                    })
            }
        };
        window.push_notification(note.system(), cx);
    }
}

impl Drop for Workspace {
    /// The window closes, or the app quits: what was not saved yet is.
    fn drop(&mut self) {
        self.save_ui_state();
    }
}

/// The window's title, with how many things need the user when some do.
fn window_title(count: usize) -> String {
    if count == 0 {
        text("app.name").to_string()
    } else {
        rust_i18n::t!("app.title_count", name = text("app.name"), count = count).into_owned()
    }
}

/// `text` safe in a notification body, which some daemons read as markup.
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.content {
            Content::Running(shell) => shell.clone().into_any_element(),
            Content::Failed(stopped) => stopped.clone().into_any_element(),
            Content::Starting => div().into_any_element(),
        };
        div()
            .id("workspace")
            .key_context(WORKSPACE)
            .track_focus(&self.focus)
            .on_action(cx.listener(|workspace, _: &OpenSettings, _, cx| workspace.open_settings(cx)))
            .on_action(cx.listener(|workspace, _: &ShowInbox, _, cx| {
                workspace.with_shell(cx, |shell, cx| shell.show(Place::Inbox, cx));
            }))
            .on_action(cx.listener(|workspace, _: &ShowAgents, _, cx| {
                workspace.with_shell(cx, |shell, cx| shell.show(Place::Agents, cx));
            }))
            .on_action(cx.listener(|workspace, _: &ShowViews, _, cx| {
                workspace.with_shell(cx, |shell, cx| shell.show(Place::Views, cx));
            }))
            .on_action(cx.listener(|workspace, _: &NextTab, _, cx| {
                workspace.with_shell(cx, |shell, cx| shell.step(true, cx));
            }))
            .on_action(cx.listener(|workspace, _: &PreviousTab, _, cx| {
                workspace.with_shell(cx, |shell, cx| shell.step(false, cx));
            }))
            .on_action(cx.listener(|workspace, _: &CloseTab, _, cx| {
                workspace.with_shell(cx, Shell::close_active);
            }))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(body)
    }
}
