//! The LLM providers an agent lets the client configure (ACP `providers/*`, ACP v2 only): where it
//! sends its model requests, in which API form, with which headers. The client sets a provider
//! again each time it starts the agent: the agent keeps it for its process only.
//!
//! A header's value may be a key: it is never shown (`Debug` hides it), logged, or repeated in an
//! error. The agent never tells it back.

/// A form of API a provider speaks, as ACP names it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ProviderForm {
    /// Anthropic's API.
    Anthropic,
    /// OpenAI's API.
    OpenAi,
    /// Azure OpenAI.
    Azure,
    /// Google Vertex AI.
    Vertex,
    /// AWS Bedrock.
    Bedrock,
    /// One this version does not know (of a later version of ACP), as sent: shown, never set.
    Other(String),
}

impl ProviderForm {
    /// The form ACP names `name`; `None` for an agent's own (`_…`), which is ignored.
    #[must_use]
    pub fn from_acp(name: &str) -> Option<Self> {
        Some(match name {
            "anthropic" => Self::Anthropic,
            "openai" => Self::OpenAi,
            "azure" => Self::Azure,
            "vertex" => Self::Vertex,
            "bedrock" => Self::Bedrock,
            own if own.starts_with('_') => return None,
            other => Self::Other(other.to_owned()),
        })
    }

    /// How ACP names it: `anthropic`, `openai`…
    #[must_use]
    pub fn as_acp(&self) -> &str {
        match self {
            Self::Anthropic => "anthropic",
            Self::OpenAi => "openai",
            Self::Azure => "azure",
            Self::Vertex => "vertex",
            Self::Bedrock => "bedrock",
            Self::Other(other) => other,
        }
    }
}

impl std::fmt::Display for ProviderForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_acp())
    }
}

/// A provider an agent lets the client configure, as it listed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProvider {
    /// Its id, as the agent named it (`main`, `openai`).
    pub id: String,
    /// The API forms it may be set to, in the agent's order (its own `_…` left out).
    pub forms: Vec<ProviderForm>,
    /// It cannot be disabled.
    pub required: bool,
    /// Where it sends requests now; `None` when it is disabled.
    pub current: Option<ProviderRoute>,
}

/// Where a provider sends requests: never its headers, which the agent does not tell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderRoute {
    /// The API form.
    pub form: ProviderForm,
    /// The base URL.
    pub base_url: String,
}

/// What a provider of an agent is set to (ACP `providers/set`): its whole configuration, replacing
/// the one before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderSetting {
    /// The provider's id, one the agent listed.
    pub provider: String,
    /// The API form, one the provider accepts.
    pub form: ProviderForm,
    /// The base URL requests go to.
    pub base_url: String,
    /// Every header the agent adds to its requests (the key among them), in order: the whole
    /// map, replacing the one before.
    pub headers: Vec<(String, HeaderValue)>,
}

/// A header's value, which may be a key: it never prints (`Debug` hides it).
#[derive(Clone, PartialEq, Eq)]
pub struct HeaderValue(String);

impl HeaderValue {
    /// The value `value`.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The value itself: for the request to the agent only.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for HeaderValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HeaderValue(…)")
    }
}

/// How an agent reaches its model: through a provider of Gargouille's, or by its own means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelAccess {
    /// Through a provider of Gargouille's, set on the agent each time it starts (ACP
    /// `providers/set`). While routed, the agent's own sign-in state (`unauthenticated`, often) is
    /// not what decides: this is shown instead.
    Provider(ProviderAccess),
    /// Its own sign-in, whose state and accounts it tells (ACP `auth/status`).
    SignIn(super::SignInStatus),
    /// Managed by the agent: it tells nothing of its sign-in (no `auth/status`, or ACP v1).
    Managed,
}

/// An agent routed through a provider of Gargouille's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderAccess {
    /// The provider's id in `providers.toml`.
    pub provider: String,
    /// What the user calls it.
    pub name: String,
    /// The API form it is set in; `None` when it cannot be set (see `failure`).
    pub form: Option<ProviderForm>,
    /// The models the provider lists in that form, in its order: those the agent may offer (it
    /// narrows them to the ones it knows). Empty when it could not be asked.
    pub models: Vec<String>,
    /// Why the agent could not be set to it, when it could not: its sessions do not start.
    pub failure: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_is_read_as_acp_names_it_and_an_agents_own_is_ignored() {
        for form in [
            ProviderForm::Anthropic,
            ProviderForm::OpenAi,
            ProviderForm::Azure,
            ProviderForm::Vertex,
            ProviderForm::Bedrock,
        ] {
            assert_eq!(ProviderForm::from_acp(form.as_acp()), Some(form));
        }
        assert_eq!(
            ProviderForm::from_acp("gemini"),
            Some(ProviderForm::Other("gemini".into()))
        );
        assert_eq!(ProviderForm::from_acp("_gateway"), None);
    }

    #[test]
    fn a_settings_debug_shows_header_names_never_their_values() {
        let setting = ProviderSetting {
            provider: "main".into(),
            form: ProviderForm::Anthropic,
            base_url: "https://gateway.example.com".into(),
            headers: vec![("x-api-key".into(), HeaderValue::new("sk-secret-value"))],
        };

        let debug = format!("{setting:?}");

        assert!(!debug.contains("sk-secret-value"), "{debug}");
        assert!(debug.contains("x-api-key"), "{debug}");
    }
}
