//! The Gargouille app: its setup, its commands and its main window.
//!
//! `main.rs` only parses the command line and starts the app; everything else is here, so that
//! tests drive the same code.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use gargouille_engine::{Engine, EngineOptions, SourcesConfig};
use gargouille_platform::{AppIdentity, Keychain, Paths};
use gargouille_ui::EmptyState;
use gargouille_ui::fonts;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{IconName, WindowExt as _, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, ElementId, Entity, KeyBinding, Menu, MenuItem, SharedString, Subscription,
    TitlebarOptions, Window, WindowOptions, div,
};

pub mod inbox;
pub mod item;
pub mod state;
pub mod status;
pub mod update;

use crate::inbox::InboxView;
use crate::state::{Bridge, Interrupt};
use crate::status::StatusBarView;

rust_i18n::i18n!("locales", fallback = "en");

gpui_kit::actions!(
    gargouille,
    [
        /// Quits the app.
        Quit
    ]
);

/// The platform's quit shortcut (`KeyBinding::new` takes no `secondary-` modifier).
#[cfg(target_os = "macos")]
const QUIT_KEYS: &str = "cmd-q";
#[cfg(not(target_os = "macos"))]
const QUIT_KEYS: &str = "ctrl-q";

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
    fonts::register(cx)?;
    gpui_kit::init(cx);
    fonts::set_theme_mode(cx.window_appearance().into(), cx);

    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.bind_keys([KeyBinding::new(QUIT_KEYS, Quit, None)]);
    cx.set_menus([Menu {
        name: text("app.name"),
        items: vec![MenuItem::action(text("menu.quit"), Quit)],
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

/// Starts the engine on the user's files: `sources.toml` in the config directory, the database
/// in the data directory, tokens in the system keychain.
///
/// # Errors
///
/// When the directories cannot be found or created, `sources.toml` is invalid, or the database
/// cannot be opened.
pub fn start_engine() -> anyhow::Result<Arc<Engine>> {
    let app = AppIdentity::GARGOUILLE;
    let paths = Paths::detect(&app).context("cannot find the home directory")?;
    std::fs::create_dir_all(paths.data()).with_context(|| format!("cannot create {}", paths.data().display()))?;
    let engine = Engine::start(EngineOptions {
        database: paths.data().join("gargouille.db"),
        sources: SourcesConfig::load(&paths.config().join("sources.toml"))?,
        kinds: vec![
            Arc::new(gargouille_github::GitHub),
            Arc::new(gargouille_gitlab::GitLab),
            Arc::new(gargouille_jira::Jira),
        ],
        tokens: Arc::new(Keychain::new(&app)),
        poll_interval: Duration::from_secs(60),
        // Started by the window once it listens (`Bridge::new`): nothing is told before.
        background_sync: false,
    })?;
    Ok(Arc::new(engine))
}

/// Opens the main window on `engine`, or on why it could not start.
///
/// # Errors
///
/// When the platform cannot open a window.
pub fn open_main_window(
    engine: Result<Arc<Engine>, String>,
    cx: &mut App,
) -> anyhow::Result<(AnyWindowHandle, Entity<Workspace>)> {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(text("app.name")),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    gpui_kit::open_window(options, cx, |window, cx| {
        let engine = match engine {
            Ok(engine) => engine,
            Err(error) => {
                return cx.new(|_| Workspace {
                    content: Content::Failed(error.into()),
                    _interrupts: None,
                });
            }
        };
        let bridge = Bridge::new(engine, cx);
        cx.new(|cx| {
            let inbox = cx.new(|cx| InboxView::new(bridge.clone(), cx));
            let status = cx.new(|cx| StatusBarView::new(bridge.clone(), cx));
            let interrupts = cx.subscribe_in(&bridge, window, Workspace::tell);
            Workspace {
                content: Content::Inbox { inbox, status },
                _interrupts: Some(interrupts),
            }
        })
    })
}

/// The content of the main window.
pub struct Workspace {
    content: Content,
    _interrupts: Option<Subscription>,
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
                        EmptyState::new("engine-failed", IconName::CircleAlert, text("engine.failed"))
                            .description(error.clone()),
                    )
                    .into_any_element(),
                None,
            ),
        };
        v_flex()
            .id("workspace")
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(div().flex_1().min_h_0().child(body))
            .children(status)
    }
}
