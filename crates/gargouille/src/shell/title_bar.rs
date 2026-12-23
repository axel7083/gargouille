//! The title bar of every window, whatever its frame shows.

use gargouille_ui::{TitleBar, WindowControlLabels};
use gpui_kit::{App, Global, SharedString, Window};

use crate::text;

/// The main window's title, for the title bar the app draws.
struct Title(SharedString);

impl Global for Title {}

/// Says `title` in the title bar.
pub(crate) fn set_title(title: SharedString, cx: &mut App) {
    cx.set_global(Title(title));
}

/// Whether the window may close now, as the user closes it; it may have asked them instead.
type MayClose = fn(&mut Window, &mut App) -> bool;

/// What the bar's Close asks first.
struct CloseAsks(MayClose);

impl Global for CloseAsks {}

/// Makes the title bar's Close ask `may_close` first, as the system's does.
pub(crate) fn close_asks(may_close: MayClose, cx: &mut App) {
    cx.set_global(CloseAsks(may_close));
}

/// The title bar of every window, as its platform has it (the kit picks: the app's decorations
/// on Linux, over the system's on macOS and Windows, a slim strip under the system's where the
/// desktop decorates the window). Dragging it moves the window, a double click maximises it;
/// its Close, where it draws one, closes as the system's would, so Gargouille may keep running or
/// ask.
pub(crate) fn title_bar(cx: &App) -> TitleBar {
    let title = cx
        .try_global::<Title>()
        .map_or_else(|| text("app.name"), |title| title.0.clone());
    let labels = WindowControlLabels {
        minimize: text("window.minimize"),
        maximize: text("window.maximize"),
        restore: text("window.restore"),
        close: text("window.close"),
    };
    TitleBar::new("window-bar", title, labels).on_close(|_, window, cx| {
        let may_close = cx.try_global::<CloseAsks>().map(|asks| asks.0);
        if may_close.is_none_or(|may_close| may_close(window, cx)) {
            window.remove_window();
        }
    })
}
