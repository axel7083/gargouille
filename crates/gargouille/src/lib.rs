//! The Gargouille app: its setup, its commands and its main window.
//!
//! `main.rs` only parses the command line and starts the app; everything else is here, so that
//! tests drive the same code.

use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gargouille_engine::Engine;
use gargouille_platform::instance::{self, Instance};
use gargouille_platform::{AppIdentity, Paths};
use gargouille_ui::{
    AlertVariant, AppFrame, FocusCommandPalette, Notification, SidePanelWidth, TitleBar, WindowControlLabels,
    push_notification, theme, tokens::Width,
};
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, FocusHandle, Global, KeyBinding, Menu, MenuItem, Rems, SharedString,
    Subscription, Task, Window, WindowOptions, div,
};

pub mod app_settings;
pub mod background;
mod common;
pub mod diagnostics;
pub mod images;
pub mod inbox;
pub mod item;
pub mod item_menu;
pub mod live;
pub mod notifications;
pub mod open_tabs;
pub mod palette;
pub mod review;
pub mod sessions;
pub mod settings;
mod setup;
pub mod shared_notifications;
pub mod shared_settings;
pub mod shell;
pub mod state;
pub mod status;
mod tell;
pub mod toml_file;
pub mod tray;
pub mod ui_state;
pub mod update;
pub mod views;

pub(crate) use common::words::text;
pub use setup::{Setup, Vault};

use crate::background::Background;
use crate::open_tabs::{OpenTabs, SettingsPage};
use crate::settings::{EngineFilesChanged, OpenPage, Settings};
use crate::shared_settings::SharedSettings;
use crate::shell::{Place, SettingsCarry, Shell, SidePanelCollapsed, Stopped, TabsChanged};
use crate::state::Bridge;
use crate::ui_state::{BriefsOffDismissed, UiState, UiStateFile};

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
        CloseTab,
        /// Collapses the side panel, or shows it collapsed.
        ToggleSidePanel,
        /// Starts a new session, in the form that asks where and with which agent.
        NewSession,
        /// Puts the focus in the inbox's search, opened if it was not, its text selected: while
        /// the inbox is shown.
        SearchInbox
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
#[cfg(target_os = "macos")]
const SIDE_PANEL_KEYS: &str = "cmd-b";
#[cfg(not(target_os = "macos"))]
const SIDE_PANEL_KEYS: &str = "ctrl-b";
/// The inbox search's shortcut (#809).
#[cfg(target_os = "macos")]
const SEARCH_INBOX_KEYS: &str = "cmd-f";
#[cfg(not(target_os = "macos"))]
const SEARCH_INBOX_KEYS: &str = "ctrl-f";
/// The command palette's shortcuts: the first is the one its field shows.
#[cfg(target_os = "macos")]
const PALETTE_KEYS: [&str; 2] = ["cmd-k", "cmd-shift-p"];
#[cfg(not(target_os = "macos"))]
const PALETTE_KEYS: [&str; 2] = ["ctrl-k", "ctrl-shift-p"];
/// The key context of the main window, where its shortcuts apply.
const WORKSPACE: &str = "Workspace";
/// How long the window waits after the side panels stop being resized before it saves their width.
const SAVE_UI_STATE_AFTER: Duration = Duration::from_millis(500);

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
    // The theme is `settings.toml`'s, set before the first window opens (`SharedSettings`).

    // Quitting is explicit (#99): closing the window may keep Gargouille running in the background.
    cx.set_quit_mode(gpui_kit::QuitMode::Explicit);
    cx.on_action(|_: &Quit, cx| Background::quit(cx));
    // System notifications are posted by `Background`, window or not, and their clicks come back
    // to it. gpui keeps one handler: this one replaces gpui-kit's, whose notifications reach the
    // system only from a window (the app posts none of those).
    cx.on_system_notification_response(|response, cx| Background::respond(&response, cx));
    cx.bind_keys([
        KeyBinding::new(QUIT_KEYS, Quit, None),
        KeyBinding::new(SETTINGS_KEYS, OpenSettings, None),
        KeyBinding::new(PLACE_KEYS[0], ShowInbox, Some(WORKSPACE)),
        KeyBinding::new(PLACE_KEYS[1], ShowAgents, Some(WORKSPACE)),
        KeyBinding::new(PLACE_KEYS[2], ShowViews, Some(WORKSPACE)),
        KeyBinding::new("ctrl-tab", NextTab, Some(WORKSPACE)),
        KeyBinding::new("ctrl-shift-tab", PreviousTab, Some(WORKSPACE)),
        KeyBinding::new(CLOSE_TAB_KEYS, CloseTab, Some(WORKSPACE)),
        KeyBinding::new(SIDE_PANEL_KEYS, ToggleSidePanel, Some(WORKSPACE)),
        KeyBinding::new(SEARCH_INBOX_KEYS, SearchInbox, Some(WORKSPACE)),
        // The second first: of an action's bindings, the last bound is the one shown.
        KeyBinding::new(PALETTE_KEYS[1], FocusCommandPalette, Some(WORKSPACE)),
        KeyBinding::new(PALETTE_KEYS[0], FocusCommandPalette, Some(WORKSPACE)),
        // On the inbox's row selected, as its menu's entries.
        KeyBinding::new("n", inbox::MoveToNeedsMe, Some(inbox::KEY_CONTEXT)),
        KeyBinding::new("l", inbox::MoveToLater, Some(inbox::KEY_CONTEXT)),
        KeyBinding::new("d", inbox::ToggleDone, Some(inbox::KEY_CONTEXT)),
    ]);
    cx.set_menus([Menu {
        name: text("app.name"),
        items: vec![
            MenuItem::action(text("menu.settings"), OpenSettings),
            MenuItem::action(text("menu.side_panel"), ToggleSidePanel),
            MenuItem::separator(),
            MenuItem::action(text("menu.quit"), Quit),
        ],
        disabled: false,
    }]);
    Ok(())
}

/// Claims the state directory for this process: `None` when another Gargouille runs, which is
/// then asked to open its window (a request that cannot be written is logged: this one must not
/// run either way).
///
/// # Errors
///
/// When the home directory cannot be found, or it cannot be told whether another Gargouille runs.
pub fn claim_instance() -> anyhow::Result<Option<Instance>> {
    let paths =
        Paths::detect(&AppIdentity::GARGOUILLE).map_err(|_| anyhow::anyhow!("cannot find the home directory"))?;
    match instance::open_or_ask(paths.state())? {
        instance::Opened::First(instance) => Ok(Some(instance)),
        instance::Opened::Asked(asked) => {
            if let Err(error) = asked {
                tracing::error!("cannot ask the Gargouille running to open its window: {error}");
            }
            Ok(None)
        }
    }
}

/// Starts Gargouille on `setup`: the engine, the main window, and, with `instance`, the requests
/// of a Gargouille started again to open the window. Started at login (`at_login`), it opens no
/// window when `notifications.toml` says to start in the background. Resolves to whether a
/// window opened, or to why the platform could not open one.
pub fn start(
    setup: Arc<Setup>,
    instance: Option<Instance>,
    at_login: bool,
    cx: &mut App,
) -> Task<anyhow::Result<bool>> {
    let background = Background::install(setup, cx);
    if let Some(instance) = instance {
        background.update(cx, |background, cx| background.listen(instance, cx));
    }
    if at_login && background.read(cx).notices().read(cx).settings().start_in_background {
        // No Dock icon while no window is open.
        #[cfg(target_os = "macos")]
        cx.set_activation_policy(gpui_kit::ActivationPolicy::Accessory);
        return Task::ready(Ok(false));
    }
    let opening = Background::show_window(&background, cx);
    cx.spawn(async move |_| opening.await.map(|_| true).map_err(|error| anyhow::anyhow!("{error}")))
}

/// Opens the main window again, or brings it forward: Gargouille opened again (macOS).
pub fn reopen(cx: &mut App) {
    Background::open_window(cx);
}

/// Starts Gargouille on `setup` (its engine starts here, when nothing runs yet) and opens the main
/// window, or brings it forward; when the engine cannot start, the window says why and offers the
/// Settings place.
///
/// The window opens asynchronously: the task resolves to it once it is open, or to an error when
/// the platform cannot open one.
pub fn open_main_window(setup: Arc<Setup>, cx: &mut App) -> Task<anyhow::Result<(AnyWindowHandle, Entity<Workspace>)>> {
    let background = Background::install(setup, cx);
    let opening = Background::show_window(&background, cx);
    cx.spawn(async move |_| opening.await.map_err(|error| anyhow::anyhow!("{error}")))
}

/// The least size of a main window at the text size of `appearance`: no narrower than a page
/// beside its margin, its reading column at its least (the list gives its room first); no lower
/// than a dialog is wide. gpui takes it as the window opens only: a text size changed while a
/// window is open holds for the windows opened after
/// ([#757](https://github.com/gargouille-dev/gargouille/issues/757)).
fn main_window_least_size(appearance: &app_settings::Appearance) -> gpui_kit::Size<gpui_kit::Pixels> {
    let rem = gpui_kit::Pixels::from(f32::from(appearance.text_size));
    gpui_kit::size(shell::page_least_width(rem), Width::Dialog.rems().to_pixels(rem))
}

/// The options a main window opens with, at the text size of `appearance`.
///
/// The title bar is the app's on every platform (it holds the palette): over the system's on
/// macOS and Windows, the window's decorations asked for on Linux, under the system's where the
/// desktop keeps them. On Linux the app id names the window to the desktop, which finds its
/// `.desktop` file by it (its dock icon, its pin): gpui's app identity does not set it there.
fn main_window_options(appearance: &app_settings::Appearance) -> WindowOptions {
    WindowOptions {
        window_min_size: Some(main_window_least_size(appearance)),
        app_id: Some(AppIdentity::GARGOUILLE.id.to_owned()),
        ..TitleBar::window_options(text("app.name"))
    }
}

/// Opens a main window on what runs: [`Background::show_window`] opens it once.
fn open_workspace_window(
    setup: Arc<Setup>,
    cx: &mut App,
) -> Task<anyhow::Result<(AnyWindowHandle, Entity<Workspace>)>> {
    // Every window looks as `settings.toml` says from its first frame, and is no smaller than its
    // text size needs.
    let shared = SharedSettings::install(setup.settings.clone(), cx);
    let options = main_window_options(&shared.read(cx).settings().appearance);
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            let ui_state = UiStateFile::load(setup.ui_state.clone());
            // The default without a stored width, whatever another window left.
            let width = ui_state
                .state()
                .side_panel_width
                .map_or(SidePanelWidth::default().0, side_panel_width);
            SidePanelWidth::set(width, cx);
            SidePanelCollapsed::set(ui_state.state().side_panel_collapsed, cx);
            BriefsOffDismissed::set(ui_state.state().briefs_off_dismissed, cx);
            let resized = cx.observe_global::<SidePanelWidth>(Workspace::ui_state_changed);
            let collapsed = cx.observe_global::<SidePanelCollapsed>(Workspace::ui_state_changed);
            let dismissed = cx.observe_global::<BriefsOffDismissed>(Workspace::ui_state_changed);
            // When what had the focus goes (the list of a place left, a tab closed, the frame of a
            // restart), the workspace takes it back: its shortcuts would stop reaching it.
            let focus_lost = cx.on_focus_lost(window, |workspace, window, cx| window.focus(&workspace.focus, cx));
            // The desktop turned light or dark: the System theme follows it. gpui tells this
            // observer once as the window opens too (`open_window` defers `appearance_changed`),
            // so a desktop that turned while no window was open (closed to the tray) is caught.
            let appearance = cx.observe_window_appearance(window, |_, window, cx| window_appearance_said(window, cx));
            // Coming forward, the window reads the system's reduced motion again where the
            // platform does not say when it changes (macOS, Windows), and the items it shows
            // their details when stale or old (#926).
            let activation = cx.observe_window_activation(window, |workspace, window, cx| {
                if window.is_window_active() {
                    SharedSettings::window_came_forward(cx);
                    if let Content::Running(shell) = &workspace.content {
                        shell.read(cx).refresh_shown(cx);
                    }
                }
            });
            // Pages open others through the workspace, which outlives every frame the tabs are
            // carried to.
            let weak = cx.weak_entity();
            let open_page: OpenPage = Rc::new(move |page, window, cx| {
                let _ = weak.update(cx, |workspace, cx| workspace.open_page(page, window, cx));
            });
            let settings = cx.new(|cx| Settings::new(Arc::clone(&setup), open_page, cx));
            let engine_files = cx.subscribe(&settings, |workspace: &mut Workspace, _, EngineFilesChanged, cx| {
                workspace.restart(cx);
            });
            let open = ui_state.state().open.clone();
            let mut workspace = Workspace {
                setup,
                content: Content::Starting,
                engine: None,
                settings,
                window: window.window_handle(),
                focus: cx.focus_handle(),
                count: Vec::new(),
                counted: None,
                ui_state,
                open,
                carry: None,
                overlaps: Background::global(cx)
                    .map_or(0, |background| background.read(cx).started_over_a_running_engine()),
                _engine: Background::global(cx).map(|background| {
                    cx.observe_in(&background, window, |workspace, background, window, cx| {
                        workspace.engine_changed(&background, window, cx);
                    })
                }),
                pending: None,
                saving: None,
                _engine_files: engine_files,
                _resized: resized,
                _collapsed: collapsed,
                _dismissed: dismissed,
                _focus_lost: focus_lost,
                _appearance: appearance,
                _activation: activation,
            };
            // Something has the focus, so the window's shortcuts reach the workspace.
            window.focus(&workspace.focus, cx);
            // Closing it may keep Gargouille running, or ask first.
            window.on_window_should_close(cx, Background::should_close);
            workspace.start(window, cx);
            workspace
        })
    })
}

/// `window` says it is light or dark: the shared settings follow the desktop with it.
fn window_appearance_said(window: &Window, cx: &mut App) {
    if let Some(shared) = SharedSettings::global(cx) {
        let appearance = window.appearance();
        shared.update(cx, |shared, cx| shared.desktop_changed(appearance, cx));
    }
}

/// Whether `window` shows a dialog now. `gargouille-ui` does not say: asked of gpui-kit here,
/// where the app still reaches it directly (#110).
pub(crate) fn dialog_open(window: &mut Window, cx: &mut App) -> bool {
    use gpui_kit::component::WindowExt as _;
    window.has_active_dialog(cx)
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
    /// Following the frame: what needs the user, for the window's title, and its tabs; dropped
    /// with the engine.
    count: Vec<Subscription>,
    /// How many things need the user, as the window's title says.
    counted: Option<usize>,
    /// `ui.toml`: how the user left the window.
    ui_state: UiStateFile,
    /// The tabs open in the frame shown, or in the last one, for the next one and for `ui.toml`.
    open: OpenTabs,
    /// The settings' tabs of the frame stopped, for the next one.
    carry: Option<SettingsCarry>,
    /// How many engines had started over a running one when its frame last started: one more
    /// since is told.
    overlaps: usize,
    /// The engine restarted: the frame starts again once it runs.
    _engine: Option<Subscription>,
    /// What `ui.toml` is to say once the resizing stops, or the side panel was collapsed or
    /// shown; saved when the workspace goes, if it has not been yet.
    pending: Option<UiState>,
    /// Saving `ui.toml` once the resizing stops; replaced (so cancelled) by each new change.
    saving: Option<Task<()>>,
    /// The settings changed what the engine starts on: it starts again.
    _engine_files: Subscription,
    _resized: Subscription,
    _collapsed: Subscription,
    _dismissed: Subscription,
    _focus_lost: Subscription,
    /// Following the desktop's light or dark, for the System theme.
    _appearance: Subscription,
    /// Its coming forward: the system's reduced motion read again.
    _activation: Subscription,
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

impl Workspace {
    /// Starts the engine on the setup's files and shows the frame, or why it could not start; the
    /// settings' tabs of the last frame stay.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop(cx);
        let carry = self.carry.take().unwrap_or_default();
        let running = Background::global(cx).map_or_else(
            || Err(text("engine.failed")),
            |background| background.read(cx).running(),
        );
        let overlaps =
            Background::global(cx).map_or(0, |background| background.read(cx).started_over_a_running_engine());
        if overlaps > self.overlaps {
            push_notification(
                window,
                cx,
                Notification::new(AlertVariant::Warning, text("engine.restarted_over_busy")),
            );
        }
        self.overlaps = overlaps;
        match running {
            Ok((engine, bridge)) => {
                self.settings
                    .update(cx, |settings, cx| settings.set_engine(Some(bridge.clone()), cx));
                let setup = Arc::clone(&self.setup);
                let settings = self.settings.clone();
                let shell = {
                    let open = self.open.clone();
                    cx.new(|cx| Shell::new(setup, bridge.clone(), settings, open, carry, window, cx))
                };
                // Set before the bridge's first round applies: the items it reads show at once.
                let items = Rc::clone(bridge.read(cx).live());
                let frame = live::Frame {
                    live: items,
                    engine: Arc::clone(&engine),
                    shell: shell.downgrade(),
                    window: self.window,
                };
                live::install(Some(frame), cx);
                images::install(Some(Arc::clone(&engine)), cx);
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
                    cx.subscribe(&shell, |workspace, shell, TabsChanged, cx| {
                        workspace.open = shell.read(cx).open_tabs();
                        workspace.ui_state_changed(cx);
                    }),
                ];
                self.open = shell.read(cx).open_tabs();
                self.show_count(Some(&bridge), window, cx);
                self.content = Content::Running(shell);
                self.ui_state_changed(cx);
                self.engine = Some(engine);
            }
            Err(error) => {
                let settings = self.settings.clone();
                self.content = Content::Failed(cx.new(|cx| Stopped::new(error, settings, carry, window, cx)));
                self.show_count(None, window, cx);
            }
        }
        cx.notify();
    }

    /// Lets go of the engine: the frame (its settings' tabs kept for the next), the settings'
    /// hold, the live items.
    fn stop(&mut self, cx: &mut Context<Self>) {
        let carry = match std::mem::replace(&mut self.content, Content::Starting) {
            Content::Starting => None,
            Content::Running(shell) => Some(shell.update(cx, |shell, _| shell.take_settings())),
            Content::Failed(stopped) => Some(stopped.update(cx, |stopped, _| stopped.take_settings())),
        };
        if carry.is_some() {
            self.carry = carry;
        }
        self.count.clear();
        self.engine = None;
        self.settings.update(cx, |settings, cx| settings.set_engine(None, cx));
        // The last engine's items, references and images go with it.
        live::install(None, cx);
        images::install(None, cx);
        cx.notify();
    }

    /// Starts the engine again on what the files say now, after the settings changed them: once
    /// the current update is over. The frame lets go of the engine at once and starts again once
    /// the next engine runs ([`Background::restart_engine`], which waits for the old one to be
    /// dropped first).
    pub fn restart(&mut self, cx: &mut Context<Self>) {
        let (handle, workspace) = (self.window, cx.entity().downgrade());
        // Out of this update: letting go of the frame updates the workspace again.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, _, cx| workspace.update(cx, Workspace::stop));
            if let Some(background) = Background::global(cx) {
                background.update(cx, Background::restart_engine);
            }
        });
    }

    /// The engine restarted, or is restarting: a stopped frame starts again once it runs.
    fn engine_changed(&mut self, background: &Entity<Background>, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.content, Content::Starting) && !background.read(cx).restarting() {
            self.start(window, cx);
        }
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
    pub fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match &self.content {
            Content::Running(shell) => shell.update(cx, |shell, cx| shell.show_settings(window, cx)),
            Content::Failed(stopped) => stopped.update(cx, |stopped, cx| stopped.show_settings(window, cx)),
            Content::Starting => {}
        }
    }

    /// Opens settings page `page` in a tab of the frame shown, or brings its tab forward.
    pub fn open_page(&mut self, page: SettingsPage, window: &mut Window, cx: &mut Context<Self>) {
        match &self.content {
            Content::Running(shell) => shell.update(cx, |shell, cx| shell.open_page(page, window, cx)),
            Content::Failed(stopped) => stopped.update(cx, |stopped, cx| stopped.open_page(page, window, cx)),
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

    /// The side panels were resized, the side panel collapsed or shown, the notice that briefs are
    /// off dismissed, or the tabs changed: saved half a second after the last change. Back to what is on disk,
    /// nothing is; a width never changed is not written.
    fn ui_state_changed(&mut self, cx: &mut Context<Self>) {
        let saved = self.ui_state.state();
        let width = SidePanelWidth::get(cx);
        let state = UiState {
            side_panel_width: if width
                == saved
                    .side_panel_width
                    .map_or(SidePanelWidth::default().0, side_panel_width)
            {
                saved.side_panel_width
            } else {
                Some(width.0)
            },
            side_panel_collapsed: SidePanelCollapsed::get(cx),
            briefs_off_dismissed: BriefsOffDismissed::get(cx),
            open: self.open.clone(),
        };
        if state == *saved {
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
        if let Err(error) = self.ui_state.save(&state) {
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
        let title = window_title(count);
        window.set_window_title(&title);
        // The title bar the app draws says it too.
        cx.set_global(WindowTitle(title.into()));
        cx.notify();
    }
}

impl Drop for Workspace {
    /// The window closes, or the app quits: what was not saved yet is.
    fn drop(&mut self) {
        self.save_ui_state();
    }
}

/// The main window's title, for the title bar the app draws: [`window_title`].
struct WindowTitle(SharedString);

impl Global for WindowTitle {}

/// The title bar of every window, as its platform has it (the kit picks: the app's decorations
/// on Linux, over the system's on macOS and Windows, a slim strip under the system's where the
/// desktop decorates the window). Dragging it moves the window, a double click maximises it;
/// its Close, where it draws one, closes as the system's would, so Gargouille may keep running or
/// ask.
pub(crate) fn title_bar(cx: &App) -> TitleBar {
    let title = cx
        .try_global::<WindowTitle>()
        .map_or_else(|| text("app.name"), |title| title.0.clone());
    let labels = WindowControlLabels {
        minimize: text("window.minimize"),
        maximize: text("window.maximize"),
        restore: text("window.restore"),
        close: text("window.close"),
    };
    TitleBar::new("window-bar", title, labels).on_close(|_, window, cx| {
        if Background::should_close(window, cx) {
            window.remove_window();
        }
    })
}

/// The window's title, with how many things need the user when some do.
fn window_title(count: usize) -> String {
    if count == 0 {
        text("app.name").to_string()
    } else {
        rust_i18n::t!("app.title_count", name = text("app.name"), count = count).into_owned()
    }
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.content {
            Content::Running(shell) => shell.clone().into_any_element(),
            Content::Failed(stopped) => stopped.clone().into_any_element(),
            Content::Starting => AppFrame::new("window")
                .label(text("app.name"))
                .title_bar(title_bar(cx))
                .into_any_element(),
        };
        div()
            .id("workspace")
            .key_context(WORKSPACE)
            .track_focus(&self.focus)
            .on_action(cx.listener(|workspace, _: &OpenSettings, window, cx| {
                // Going to a place shows its list: the running shell's, or the stopped frame's.
                match &workspace.content {
                    Content::Running(shell) => shell.update(cx, |shell, cx| shell.show_list(window, cx)),
                    Content::Failed(_) | Content::Starting => SidePanelCollapsed::set(false, cx),
                }
                workspace.open_settings(window, cx);
            }))
            .on_action(cx.listener(|workspace, _: &ShowInbox, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.go_to(Place::Inbox, window, cx));
            }))
            .on_action(cx.listener(|workspace, _: &ShowAgents, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.go_to(Place::Agents, window, cx));
            }))
            .on_action(cx.listener(|workspace, _: &ShowViews, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.go_to(Place::Views, window, cx));
            }))
            .on_action(cx.listener(|workspace, _: &ToggleSidePanel, window, cx| {
                // Only where a side panel is to show: the stopped frame's only with its settings.
                match &workspace.content {
                    Content::Running(shell) => shell.update(cx, |shell, cx| shell.toggle_list(window, cx)),
                    Content::Failed(stopped) if stopped.read(cx).showing() => {
                        SidePanelCollapsed::set(!SidePanelCollapsed::get(cx), cx);
                    }
                    Content::Failed(_) | Content::Starting => {}
                }
            }))
            .on_action(cx.listener(|workspace, _: &NextTab, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.step(true, window, cx));
            }))
            .on_action(cx.listener(|workspace, _: &PreviousTab, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.step(false, window, cx));
            }))
            .on_action(cx.listener(|workspace, _: &CloseTab, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.close_active(window, cx));
            }))
            .on_action(cx.listener(|workspace, _: &SearchInbox, window, cx| {
                // Only while the inbox is shown: elsewhere the keys are left to what has the focus.
                match &workspace.content {
                    Content::Running(shell) if shell.read(cx).place() == Place::Inbox => {
                        shell.update(cx, |shell, cx| shell.search_inbox(window, cx));
                    }
                    Content::Running(_) | Content::Failed(_) | Content::Starting => cx.propagate(),
                }
            }))
            .on_action(cx.listener(|workspace, _: &NewSession, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.new_session(window, cx));
            }))
            .on_action(cx.listener(|workspace, _: &FocusCommandPalette, window, cx| {
                workspace.with_shell(cx, |shell, cx| shell.focus_palette(window, cx));
            }))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gargouille_ui::tokens;

    use crate::app_settings::Appearance;

    #[test]
    fn the_main_windows_least_size_is_the_stored_text_sizes() {
        let at = |text_size| {
            main_window_least_size(&Appearance {
                text_size,
                ..Appearance::default()
            })
        };
        let (default, large) = (at(14), at(18));
        let rem = tokens::base_font_size();
        assert_eq!(
            default.width,
            shell::page_least_width(rem),
            "the page beside its margin"
        );
        assert_eq!(default.height, Width::Dialog.rems().to_pixels(rem), "a dialog's width");
        let scale = 18. / 14.;
        assert!(
            (f32::from(large.width) - f32::from(default.width) * scale).abs() < 0.5,
            "{large:?} at 18, {default:?} at 14"
        );
        assert!((f32::from(large.height) - f32::from(default.height) * scale).abs() < 0.5);
    }

    #[test]
    fn the_main_window_names_its_desktop_file() {
        let appearance = Appearance::default();
        let options = main_window_options(&appearance);
        assert_eq!(options.app_id.as_deref(), Some("dev.gargouille.Gargouille"));
        assert_eq!(options.window_min_size, Some(main_window_least_size(&appearance)));
    }
}
