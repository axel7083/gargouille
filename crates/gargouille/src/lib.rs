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
use gpui_kit::component::{IconName, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, KeyBinding, Menu, MenuItem, SharedString, TitlebarOptions, Window,
    WindowOptions,
};

pub mod inbox;
pub mod item;
pub mod state;
pub mod update;

use crate::inbox::InboxView;
use crate::state::Bridge;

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
        kinds: vec![Arc::new(gargouille_github::GitHub), Arc::new(gargouille_gitlab::GitLab)],
        tokens: Arc::new(Keychain::new(&app)),
        poll_interval: Duration::from_secs(60),
        background_sync: true,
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
    gpui_kit::open_window(options, cx, |_, cx| {
        let content = match engine {
            Ok(engine) => {
                let bridge = Bridge::new(engine, cx);
                Content::Inbox(cx.new(|cx| InboxView::new(bridge, cx)))
            }
            Err(error) => Content::Failed(error.into()),
        };
        cx.new(|_| Workspace { content })
    })
}

/// The content of the main window.
#[derive(Debug)]
pub struct Workspace {
    content: Content,
}

#[derive(Debug)]
enum Content {
    Inbox(Entity<InboxView>),
    Failed(SharedString),
}

impl Workspace {
    /// The inbox, when the engine started.
    #[must_use]
    pub fn inbox(&self) -> Option<&Entity<InboxView>> {
        match &self.content {
            Content::Inbox(inbox) => Some(inbox),
            Content::Failed(_) => None,
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.content {
            Content::Inbox(inbox) => inbox.clone().into_any_element(),
            Content::Failed(error) => v_flex()
                .size_full()
                .child(
                    EmptyState::new("engine-failed", IconName::CircleAlert, text("engine.failed"))
                        .description(error.clone()),
                )
                .into_any_element(),
        };
        v_flex()
            .id("workspace")
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(body)
    }
}
