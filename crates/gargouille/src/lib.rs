//! The Gargouille app: its setup, its commands and its main window.
//!
//! `main.rs` only parses the command line and starts the app; everything else is here, so that
//! tests drive the same code.

use gargouille_platform::AppIdentity;
use gargouille_ui::MetaLabel;
use gargouille_ui::fonts;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::label::Label;
use gpui_kit::component::v_flex;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyWindowHandle, App, Context, Entity, KeyBinding, Menu, MenuItem, SharedString, TitlebarOptions, Window,
    WindowOptions,
};

pub mod update;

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

/// Opens the main window.
///
/// # Errors
///
/// When the platform cannot open a window.
pub fn open_main_window(cx: &mut App) -> anyhow::Result<(AnyWindowHandle, Entity<Workspace>)> {
    let options = WindowOptions {
        titlebar: Some(TitlebarOptions {
            title: Some(text("app.name")),
            ..TitlebarOptions::default()
        }),
        ..WindowOptions::default()
    };
    gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Workspace))
}

/// The content of the main window. Empty for now.
#[derive(Debug)]
pub struct Workspace;

impl Render for Workspace {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("workspace")
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(Label::new(text("app.name")).id("app-name").text_xl())
            .child(MetaLabel::new(text("workspace.empty")).id("workspace-empty"))
    }
}
