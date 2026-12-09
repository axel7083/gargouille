//! Whether an agent is signed in, and the accounts it uses (ACP `auth/status`, ACP v2 only), as
//! the agent tells them: before any session is opened, and again when they change.
//!
//! An account's details are for display only: never an identifier, never logged (its `Debug`
//! hides the user's name, e-mail address and organisation), never sent anywhere.

/// Whether an agent can start sessions without the user signing in first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignInState {
    /// Credentials are configured: not necessarily valid.
    Authenticated,
    /// The user must sign in: credentials missing, expired or known to be invalid.
    Unauthenticated,
    /// No sign-in is needed (a local model, say).
    NotRequired,
    /// The agent cannot tell now, or said something this version does not know (a state of a
    /// later version, or its own `_…`).
    Unknown,
}

impl SignInState {
    /// The state ACP names `name`: an unknown name is [`SignInState::Unknown`], as ACP asks.
    #[must_use]
    pub fn from_acp(name: &str) -> Self {
        match name {
            "authenticated" => Self::Authenticated,
            "unauthenticated" => Self::Unauthenticated,
            "not_required" => Self::NotRequired,
            _ => Self::Unknown,
        }
    }
}

/// An agent's sign-in state and accounts, a snapshot replacing the one before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInStatus {
    /// Whether the user must sign in: what decides it, never the accounts.
    pub state: SignInState,
    /// The accounts and credentials the agent has configured, in its order; empty when it reports
    /// none.
    pub accounts: Vec<Account>,
}

/// An account or credential an agent has configured (a subscription, an API key, a cloud
/// project), for display only.
#[derive(Clone, PartialEq, Eq)]
pub struct Account {
    /// What it is, shown on its own (`Claude Max`, `OpenAI API key`).
    pub label: String,
    /// Shown with the label: where the credential comes from, say.
    pub description: Option<String>,
    /// The user's name. Never logged.
    pub name: Option<String>,
    /// The user's e-mail address. Never logged.
    pub email: Option<String>,
    /// The organisation, team or workspace it uses. Never logged.
    pub organisation: Option<String>,
    /// Whether the agent uses it by default (several may be); `None` when it does not say.
    pub active: Option<bool>,
}

/// The user's name, e-mail address and organisation are hidden: only whether there is one.
impl std::fmt::Debug for Account {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let hidden = |field: &Option<String>| field.as_ref().map(|_| "…");
        f.debug_struct("Account")
            .field("label", &self.label)
            .field("description", &self.description)
            .field("name", &hidden(&self.name))
            .field("email", &hidden(&self.email))
            .field("organisation", &hidden(&self.organisation))
            .field("active", &self.active)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_state_this_version_does_not_know_is_unknown() {
        assert_eq!(SignInState::from_acp("authenticated"), SignInState::Authenticated);
        assert_eq!(SignInState::from_acp("unauthenticated"), SignInState::Unauthenticated);
        assert_eq!(SignInState::from_acp("not_required"), SignInState::NotRequired);
        assert_eq!(SignInState::from_acp("unknown"), SignInState::Unknown);
        assert_eq!(SignInState::from_acp("expired"), SignInState::Unknown);
        assert_eq!(SignInState::from_acp("_vendor"), SignInState::Unknown);
    }

    #[test]
    fn an_accounts_debug_hides_who_the_user_is() {
        let account = Account {
            label: "Claude Max".into(),
            description: Some("Subscription".into()),
            name: Some("Ada Lovelace".into()),
            email: Some("ada@example.com".into()),
            organisation: Some("Analytical Engines".into()),
            active: Some(true),
        };
        let status = SignInStatus {
            state: SignInState::Authenticated,
            accounts: vec![account.clone()],
        };

        let debug = format!("{account:?} {status:?}");

        for hidden in ["Ada", "ada@example.com", "Analytical"] {
            assert!(!debug.contains(hidden), "{debug}");
        }
        assert!(
            debug.contains("Claude Max") && debug.contains("Subscription"),
            "{debug}"
        );
    }
}
