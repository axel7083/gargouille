//! Telling the user what went wrong with what they asked, in a notification: what the pages share,
//! `state` knowing no window.

use gargouille_engine::Handle;
use gargouille_ui::{AlertVariant, Notification, push_notification};
use gpui_kit::{App, SharedString, Window};

use crate::state::explain;

/// Tells `why`.
fn failed(why: SharedString, window: &mut Window, cx: &mut App) {
    push_notification(window, cx, Notification::new(AlertVariant::Destructive, why));
}

/// Waits for `call`; tells what went wrong in a notification. What it changes shows through the
/// bridge.
pub(crate) fn run<T: Send + 'static>(call: Handle<T>, window: &mut Window, cx: &mut App) {
    // One-shot: it ends with the engine's answer, which the bridge shows; only a failure is told.
    #[allow(
        clippy::disallowed_methods,
        reason = "one-shot engine call; its result shows through the bridge"
    )]
    window
        .spawn(cx, async move |cx| {
            if let Err(error) = call.await {
                let _ = cx.update(|window, cx| failed(explain(&error), window, cx));
            }
        })
        .detach();
}
