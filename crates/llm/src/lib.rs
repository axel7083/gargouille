//! Gargouille's LLM providers: where a model is reached, with which key, in which API forms.
//!
//! A provider is configured in `providers.toml` ([`ProvidersConfig`], edited in place by
//! [`ProvidersFile`]): its id, its name, its base URL and the API forms the last test found it
//! speaks. Its key is in the system keychain under [`account`], never in the file; a provider
//! without a key (a local Ollama) is fine. A test ([`probe()`]) asks the provider for its models in
//! each API form ([`ApiForm`]): the same URL may answer both, with other models in each (a
//! company LiteLLM), so the two are kept apart.
//!
//! Gargouille's own model calls ([`complete()`]) go to a model API in either form, for one JSON
//! value matching a schema ([`Schema`]), checked here ([`validate()`]) whatever the provider
//! promises; every attempt is told ([`Attempt`]) for the store to record. Which model each role
//! ([`Role`]) calls is in `providers.toml`'s `[models]` ([`Models`]). Generic wire formats only:
//! OpenAI's chat completions and Anthropic's Messages, nothing of one vendor's beyond them. The
//! providers known by name ([`KNOWN`]: where each is, its mark, how a user signs in to it) are
//! data, read by the engine and the app.
//!
//! The crate never depends on gpui, and owns no runtime: the engine runs it, and gives its timer
//! ([`Clock`]).

mod call;
mod config;
mod file;
mod known;
mod models;
mod probe;
mod schema;

pub use call::{
    Attempt, Call, CallError, Called, Clock, Completion, DEFAULT_MAX_TOKENS, DEFAULT_TIMEOUT, MAX_TRIES, Mode, Outcome,
    Prompt, Schema, authorization, complete,
};

pub use config::{PROVIDERS_VERSION, ProviderConfig, ProvidersConfig};
pub use file::{NewProvider, ProvidersFile};
pub use known::{KNOWN, KnownProvider, SignIn};
pub use models::{ModelChoice, Models, Role};
pub use probe::{ANTHROPIC_VERSION, Connect, FormTest, HttpConnect, ProviderTest, probe};
pub use schema::validate;

/// What can go wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// `providers.toml`, or a change to it, is invalid.
    #[error("{0}")]
    Config(String),
}

/// A result of this crate.
pub type Result<T> = std::result::Result<T, Error>;

/// A form of API a provider may speak: how a request authenticates and what a listing of models
/// looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ApiForm {
    /// OpenAI's: `Authorization: Bearer <key>`, `data[].id` (OpenAI, OpenRouter, Ollama, vLLM,
    /// LiteLLM…).
    OpenAi,
    /// Anthropic's: `x-api-key` and `anthropic-version`, a paged listing (`has_more`, `last_id`).
    Anthropic,
}

impl ApiForm {
    /// Every form, in the order they are shown and written.
    pub const ALL: [Self; 2] = [Self::OpenAi, Self::Anthropic];

    /// How `providers.toml` writes it: `openai`, `anthropic`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Anthropic => "anthropic",
        }
    }

    /// The form `providers.toml` names `name`.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|form| form.as_str() == name)
    }
}

impl std::fmt::Display for ApiForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A provider's key. It never prints (`Debug` hides it), and it is only ever written to the
/// keychain.
#[derive(Clone, PartialEq, Eq)]
pub struct ApiKey(String);

impl ApiKey {
    /// The key `secret`.
    #[must_use]
    pub fn new(secret: impl Into<String>) -> Self {
        Self(secret.into())
    }

    /// The key itself: for the keychain and a request's header only.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl From<String> for ApiKey {
    fn from(secret: String) -> Self {
        Self(secret)
    }
}

impl std::fmt::Debug for ApiKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ApiKey(…)")
    }
}

/// The keychain account of provider `id`'s key: `provider/<id>`. Connections' tokens are `<id>`
/// and `<id>:write`, and a provider id has no `/` nor `:`, so the two never meet unless a
/// connection is given an id starting with `provider/`.
#[must_use]
pub fn account(id: &str) -> String {
    format!("provider/{id}")
}

/// Whether `id` may name a provider: letters, digits, `-`, `_` and `.`, not empty.
#[must_use]
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `url` as stored: trimmed, the host in lower case, without a trailing `/` nor `/v1` (requests
/// add `/v1/models`). `https://openrouter.ai/api/v1/` is `https://openrouter.ai/api`.
///
/// # Errors
///
/// When it is not an `http://` or `https://` URL with a valid host and port, or has a query, a
/// fragment, a user name or a password. The error never repeats those: they may hold a secret.
pub fn normalize_url(url: &str) -> Result<String> {
    let invalid = |why: String| Error::Config(format!("not a provider's URL: {why}"));
    let parsed = reqwest::Url::parse(url.trim()).map_err(|error| invalid(format!("{error}")))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(invalid(format!(
            "{}:// is neither https:// nor http://",
            parsed.scheme()
        )));
    }
    // `https:///v1` parses with `v1` as its host: the slashes are forgiven, not here.
    let written_host = url
        .trim()
        .split_once("://")
        .is_some_and(|(_, rest)| !rest.starts_with('/'));
    if !written_host || parsed.host_str().is_none_or(str::is_empty) {
        return Err(invalid("it has no host".to_owned()));
    }
    let origin = parsed.origin().ascii_serialization();
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(invalid(format!(
            "{origin} carries a user name or password: the key goes in the keychain"
        )));
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err(invalid(format!("{origin}… has a query or a fragment")));
    }
    let path = parsed.path().trim_end_matches('/');
    let path = path.strip_suffix("/v1").unwrap_or(path).trim_end_matches('/');
    Ok(format!("{origin}{path}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_url_is_stored_without_v1_nor_a_trailing_slash() {
        for (given, stored) in [
            ("https://api.openai.com/v1", "https://api.openai.com"),
            ("https://api.openai.com/v1/", "https://api.openai.com"),
            ("https://api.anthropic.com", "https://api.anthropic.com"),
            ("https://api.anthropic.com/", "https://api.anthropic.com"),
            ("  https://openrouter.ai/api/v1  ", "https://openrouter.ai/api"),
            ("http://localhost:11434/v1", "http://localhost:11434"),
            ("https://llm.example.com/v1beta", "https://llm.example.com/v1beta"),
            ("http://v1", "http://v1"),
            ("http://v1/v1", "http://v1"),
            ("https://LLM.example.com:8443/api/", "https://llm.example.com:8443/api"),
            ("http://[::1]:11434/v1", "http://[::1]:11434"),
        ] {
            assert_eq!(normalize_url(given).unwrap(), stored, "{given}");
        }
    }

    #[test]
    fn a_url_that_is_not_a_providers_is_refused() {
        for url in [
            "",
            "llm.example.com",
            "ftp://llm.example.com",
            "https://",
            "https:///v1",
            "https://me:pw@llm.example.com",
            "https://llm.example.com/v1?key=x",
            "https://llm.example.com/#x",
            "https://:1234",
            "https://example.com:bad",
            "http://",
        ] {
            assert!(normalize_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn a_refused_url_is_not_repeated_with_its_secrets() {
        for (url, secret) in [
            ("https://me:pw-s3cret@llm.example.com", "pw-s3cret"),
            ("https://llm.example.com/v1?api_key=sk-s3cret", "sk-s3cret"),
            ("https://llm.example.com/v1#sk-s3cret", "sk-s3cret"),
        ] {
            let error = normalize_url(url).unwrap_err().to_string();
            assert!(!error.contains(secret), "{error}");
        }
    }

    #[test]
    fn a_providers_key_has_an_account_of_its_own() {
        assert_eq!(account("openrouter"), "provider/openrouter");
        assert!(valid_id("company-litellm.v2_1"));
        for id in ["", "a b", "a/b", "a:write", "é"] {
            assert!(!valid_id(id), "{id:?}");
        }
    }

    #[test]
    fn a_key_never_prints() {
        let key = ApiKey::new("sk-s3cret");
        assert_eq!(format!("{key:?}"), "ApiKey(…)");
        assert_eq!(key.expose(), "sk-s3cret");
    }

    #[test]
    fn forms_are_named_as_the_file_writes_them() {
        assert_eq!(ApiForm::parse("openai"), Some(ApiForm::OpenAi));
        assert_eq!(ApiForm::parse("anthropic"), Some(ApiForm::Anthropic));
        assert_eq!(ApiForm::parse("azure"), None);
        assert_eq!(ApiForm::Anthropic.to_string(), "anthropic");
    }
}
