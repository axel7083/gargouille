//! What a window has around whatever its frame shows: its title, the button that opens the
//! settings, and what closing it asks first.

use gargouille_ui::tokens::ControlSize;
use gargouille_ui::{Button, ButtonVariant, IconName, TitleBar, WindowControlLabels};
use gpui_kit::{Context, SharedString, Window};

use crate::common::actions::OpenSettings;
use crate::text;

/// Whether the window may close now, as the user closes it; it may have asked them instead.
pub(crate) type MayClose = fn(&mut Window, &mut gpui_kit::App) -> bool;

/// The title of one window, and what its Close asks first: kept as its frames come and go.
#[derive(Debug)]
pub struct WindowChrome {
    title: SharedString,
    may_close: MayClose,
}

impl WindowChrome {
    /// The chrome of `window`, called as the app is; closing it, from the title bar as from the
    /// system, asks `may_close` first.
    pub(crate) fn new(may_close: MayClose, window: &Window, cx: &Context<Self>) -> Self {
        window.on_window_should_close(cx, may_close);
        Self {
            title: text("app.name"),
            may_close,
        }
    }

    /// Calls `window` `title`: in the title bar the app draws, and for the system.
    pub(crate) fn set_title(&mut self, title: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        window.set_window_title(&title);
        self.title = title;
        cx.notify();
    }

    /// The window's title bar, as its platform has it (the kit picks: the app's decorations on
    /// Linux, over the system's on macOS and Windows, a slim strip under the system's where the
    /// desktop decorates the window). Dragging it moves the window, a double click maximises it;
    /// its Close, where it draws one, closes as the system's would, so Gargouille may keep
    /// running or ask.
    ///
    /// The settings open from it, whatever the frame shows.
    pub(crate) fn title_bar(&self) -> TitleBar {
        let labels = WindowControlLabels {
            minimize: text("window.minimize"),
            maximize: text("window.maximize"),
            restore: text("window.restore"),
            close: text("window.close"),
        };
        let may_close = self.may_close;
        TitleBar::new("window-bar", self.title.clone(), labels)
            .end(settings_button())
            .on_close(move |_, window, cx| {
                if may_close(window, cx) {
                    window.remove_window();
                }
            })
    }
}

/// What opens the settings: a button, never a place, so it does not show whether they are open.
fn settings_button() -> Button {
    Button::icon("open-settings", IconName::Settings, text("settings.title"))
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
        .shortcut(&OpenSettings, None)
        .on_click(|_, window, cx| window.dispatch_action(Box::new(OpenSettings), cx))
}
