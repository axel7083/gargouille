//! Asking the engine for something on the user's behalf, and saying what went wrong.

use gargouille_engine::{AgentFailure, Error, Handle};
use gargouille_ui::{AlertVariant, Notification, push_notification};
use gpui_kit::{App, SharedString, Window};

use crate::text;

/// What went wrong with an engine call, as the user is told.
#[must_use]
pub fn explain(error: &Error) -> SharedString {
    match error {
        Error::Agent(AgentFailure::NotInstalled { command }) => {
            rust_i18n::t!("session.error.not_installed", command = command)
                .into_owned()
                .into()
        }
        Error::Agent(AgentFailure::SignInRequired { .. }) => text("session.error.sign_in"),
        Error::NotRunning(_) => text("session.error.not_running"),
        Error::Prompt(error) => rust_i18n::t!("session.error.prompt", why = error.to_string())
            .into_owned()
            .into(),
        Error::Attachment(error) => rust_i18n::t!("session.error.attachment", why = error.to_string())
            .into_owned()
            .into(),
        // A first message that did not start its session: why.
        Error::Unsent(unsent) => explain(&unsent.error),
        error => error.to_string().into(),
    }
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
                let said = explain(&error);
                let _ = cx.update(|window, cx| {
                    push_notification(window, cx, Notification::new(AlertVariant::Destructive, said));
                });
            }
        })
        .detach();
}
