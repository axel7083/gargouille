//! What went wrong with an engine call, in words.

use gargouille_engine::{AgentFailure, Error};
use gpui_kit::SharedString;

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
