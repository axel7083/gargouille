//! The Gargouille app: its setup, its commands and its main window.
//!
//! `main.rs` only parses the command line and starts the app; everything else is here, so that
//! tests drive the same code.

use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_platform::AppIdentity;
use gargouille_ui::Empty;
use gargouille_ui::theme;
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, ElementId, Entity, FocusHandle, KeyBinding, Menu, MenuItem, SharedString,
    Subscription, TitlebarOptions, Window, WindowOptions, div,
};

pub mod inbox;
pub mod item;
pub mod settings;
mod setup;
pub mod state;
pub mod status;
pub mod update;

pub use setup::{Setup, Vault};

use crate::inbox::InboxView;
use crate::state::{Bridge, Interrupt};
use crate::status::StatusBarView;

rust_i18n::i18n!("locales", fallback = "en");

gpui_kit::actions!(
    gargouille,
    [
        /// Quits the app.
        Quit,
        /// Opens the settings.
        OpenSettings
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
/// why and offers the settings.
///
/// # Errors
///
/// When the platform cannot open a window.
pub fn open_main_window(setup: Arc<Setup>, cx: &mut App) -> anyhow::Result<(AnyWindowHandle, Entity<Workspace>)> {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(text("app.name")),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| {
            let mut workspace = Workspace {
                setup,
                content: Content::Failed(SharedString::default()),
                engine: None,
                settings: None,
                window: window.window_handle(),
                focus: cx.focus_handle(),
                interrupts: None,
            };
            // Something has the focus, so the window's shortcuts reach the workspace.
            window.focus(&workspace.focus, cx);
            workspace.start(window, cx);
            workspace
        })
    })
}

/// The content of the main window.
pub struct Workspace {
    setup: Arc<Setup>,
    content: Content,
    engine: Option<Arc<Engine>>,
    /// The settings window, while it is open.
    settings: Option<AnyWindowHandle>,
    /// The main window, which `restart` starts again in.
    window: AnyWindowHandle,
    focus: FocusHandle,
    /// Following the engine's interrupts; dropped with the engine.
    interrupts: Option<Subscription>,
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
    Inbox {
        inbox: Entity<InboxView>,
        status: Entity<StatusBarView>,
    },
    Failed(SharedString),
}

/// Groups the notifications of one item, so a newer one replaces the older.
struct ItemNotification;

impl Workspace {
    /// Starts the engine on the setup's files and shows the inbox, or why it could not start.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.interrupts = None;
        self.engine = None;
        match self.setup.start_engine() {
            Ok(engine) => {
                let bridge = Bridge::new(Arc::clone(&engine), cx);
                let inbox = cx.new(|cx| InboxView::new(bridge.clone(), cx));
                let status = cx.new(|cx| StatusBarView::new(bridge.clone(), cx));
                self.interrupts = Some(cx.subscribe_in(&bridge, window, Workspace::tell));
                self.content = Content::Inbox { inbox, status };
                self.engine = Some(engine);
            }
            Err(error) => {
                tracing::error!("cannot start the engine: {error:#}");
                self.content = Content::Failed(format!("{error:#}").into());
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
                workspace.update(cx, |workspace, cx| {
                    // The old engine stops when its last holder (this, the bridge, the views) lets go.
                    workspace.content = Content::Failed(SharedString::default());
                    workspace.start(window, cx);
                });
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

    /// Opens the settings window, or brings it forward when it is open.
    pub fn open_settings(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings
            && handle.update(cx, |_, window, _| window.activate_window()).is_ok()
        {
            return;
        }
        match settings::open(Arc::clone(&self.setup), cx.entity().downgrade(), cx) {
            Ok(handle) => self.settings = Some(handle),
            Err(error) => tracing::error!("cannot open the settings: {error:#}"),
        }
    }

    /// The settings window, while it is open.
    #[must_use]
    pub fn settings_window(&self) -> Option<AnyWindowHandle> {
        self.settings
    }

    /// The inbox, when the engine started.
    #[must_use]
    pub fn inbox(&self) -> Option<&Entity<InboxView>> {
        match &self.content {
            Content::Inbox { inbox, .. } => Some(inbox),
            Content::Failed(_) => None,
        }
    }

    /// Tells the user about an item that needs them, in the window and the system's
    /// notification center; a click opens it.
    fn tell(&mut self, _: &Entity<Bridge>, interrupt: &Interrupt, window: &mut Window, cx: &mut Context<Self>) {
        let Some(inbox) = self.inbox().cloned() else { return };
        let key = interrupt.key.clone();
        let id = ElementId::Name(key.to_string().into());
        let note = Notification::new()
            .id1::<ItemNotification>(id)
            .title(text("notification.needs_you"))
            // Plain text: some notification daemons read markup in the body.
            .message(escape_markup(&interrupt.title))
            .in_app_and_system()
            .on_click(move |_, window, cx| {
                window.activate_window();
                inbox.update(cx, |inbox, cx| inbox.select(key.clone(), cx));
            });
        window.push_notification(note, cx);
    }
}

/// `text` safe in a notification body, which some daemons read as markup.
fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (body, status) = match &self.content {
            Content::Inbox { inbox, status } => (inbox.clone().into_any_element(), Some(status.clone())),
            Content::Failed(error) => (
                v_flex()
                    .size_full()
                    .child(
                        Empty::new("engine-failed", IconName::CircleAlert, text("engine.failed"))
                            .description(error.clone()),
                    )
                    .child(
                        div().flex().justify_center().pb_8().child(
                            Button::new("engine-failed-settings")
                                .label(text("menu.settings"))
                                .primary()
                                .on_click(cx.listener(|workspace, _, _, cx| workspace.open_settings(cx))),
                        ),
                    )
                    .into_any_element(),
                None,
            ),
        };
        v_flex()
            .id("workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(|workspace, _: &OpenSettings, _, cx| workspace.open_settings(cx)))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(div().flex_1().min_h_0().child(body))
            .children(status)
    }
}
