//! `providers.toml`: the LLM providers the user configured.

use std::collections::HashSet;
use std::path::Path;

use serde::Deserialize;

use crate::models::Models;
use crate::{ApiForm, Error, Result, normalize_url, valid_id};

/// The version of `providers.toml` this build reads and writes. Additive changes keep it; a
/// breaking change bumps it.
pub const PROVIDERS_VERSION: u32 = 1;

/// `providers.toml`: the LLM providers, in the file's order.
///
/// ```toml
/// version = 1
///
/// [[provider]]
/// id = "company"
/// name = "Company LiteLLM"
/// url = "https://litellm.example.com"   # without /v1
/// forms = ["openai", "anthropic"]        # what the last test found
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProvidersConfig {
    /// The providers.
    pub providers: Vec<ProviderConfig>,
    /// The model of each of Gargouille's own calls (`[models]`, [`Models`]).
    pub models: Models,
    /// What looks wrong but does not stop it from loading: keys and forms this build does not
    /// know.
    pub warnings: Vec<String>,
}

/// One provider. Its key is in the keychain ([`crate::account`]), never here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderConfig {
    /// Its id: names it in the file and its key in the keychain.
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// Its base URL, without `/v1` ([`normalize_url`]): requests add `/v1/models`.
    pub url: String,
    /// The API forms the last test found it speaks, in [`ApiForm::ALL`]'s order.
    pub forms: Vec<ApiForm>,
    /// The known provider ([`crate::KnownProvider`]) the user signed in to for its key
    /// (`sign_in = "openrouter"`); `None`: its key was typed, or it takes none.
    pub sign_in: Option<String>,
}

/// The file as written.
#[derive(Deserialize)]
struct File {
    version: Option<u32>,
    #[serde(default, rename = "provider")]
    providers: Vec<Entry>,
    models: Option<toml::Value>,
    /// Anything else: a newer version's additions, or a typo.
    #[serde(flatten)]
    other: toml::Table,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    url: String,
    #[serde(default)]
    forms: Vec<String>,
    sign_in: Option<String>,
    #[serde(flatten)]
    other: toml::Table,
}

impl ProvidersConfig {
    /// Parses `providers.toml` text and checks it.
    ///
    /// # Errors
    ///
    /// When the text is not valid TOML of this shape, has no `version` or a newer one than this
    /// build reads, repeats an id, has an id that cannot name a provider, an empty name, or a
    /// URL that is not a provider's.
    pub fn parse(text: &str) -> Result<Self> {
        let file: File = toml::from_str(text).map_err(|error| Error::Config(format!("providers.toml: {error}")))?;
        match file.version {
            None => {
                return Err(Error::Config(format!(
                    "providers.toml has no `version`: add `version = {PROVIDERS_VERSION}` at the top"
                )));
            }
            Some(version) if version > PROVIDERS_VERSION => {
                return Err(Error::Config(format!(
                    "providers.toml is version {version}, written by a newer Gargouille; this one reads \
                     version {PROVIDERS_VERSION}: update it"
                )));
            }
            Some(0) => {
                return Err(Error::Config(
                    "providers.toml has `version = 0`: there is none".to_owned(),
                ));
            }
            Some(_) => {}
        }
        let mut warnings: Vec<String> = file
            .other
            .keys()
            .map(|key| format!("providers.toml: `{key}` is unknown to this version, left out"))
            .collect();
        let mut ids = HashSet::new();
        let mut providers = Vec::new();
        for entry in file.providers {
            if !valid_id(&entry.id) {
                return Err(Error::Config(format!(
                    "providers.toml: provider {:?}: an id is letters, digits, `-`, `_` and `.`",
                    entry.id
                )));
            }
            if !ids.insert(entry.id.clone()) {
                return Err(Error::Config(format!(
                    "providers.toml: provider {:?} is declared twice",
                    entry.id
                )));
            }
            if entry.name.trim().is_empty() {
                return Err(Error::Config(format!(
                    "providers.toml: provider {:?} has an empty name",
                    entry.id
                )));
            }
            let url = normalize_url(&entry.url)
                .map_err(|error| Error::Config(format!("providers.toml: provider {:?}: {error}", entry.id)))?;
            let mut forms = Vec::new();
            for name in &entry.forms {
                match ApiForm::parse(name) {
                    Some(form) => forms.push(form),
                    None => warnings.push(format!(
                        "providers.toml: provider {:?}: the API form `{name}` is unknown to this version, left out",
                        entry.id
                    )),
                }
            }
            forms.sort_unstable();
            forms.dedup();
            warnings.extend(entry.other.keys().map(|key| {
                format!(
                    "providers.toml: provider {:?}: `{key}` is unknown to this version, left out",
                    entry.id
                )
            }));
            // A sign-in this build does not know (a newer version's), or of another provider than
            // the one at this URL: the key is then one the user manages by hand.
            let sign_in = entry.sign_in.filter(|sign_in| {
                let known = crate::KnownProvider::by_id(sign_in)
                    .is_some_and(|known| known.sign_in.is_some() && known.url == url);
                if !known {
                    warnings.push(format!(
                        "providers.toml: provider {:?}: `sign_in = {sign_in:?}` is not a sign-in of its URL, left out",
                        entry.id
                    ));
                }
                known
            });
            providers.push(ProviderConfig {
                id: entry.id,
                name: entry.name,
                url,
                forms,
                sign_in,
            });
        }
        let models = match &file.models {
            None => Models::default(),
            Some(toml::Value::Table(table)) => Models::parse(table, &providers, &mut warnings)?,
            Some(_) => {
                return Err(Error::Config(
                    "providers.toml: `models` is a table: [models]".to_owned(),
                ));
            }
        };
        Ok(Self {
            providers,
            models,
            warnings,
        })
    }

    /// Reads `providers.toml` at `path`; a missing file is no provider.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or is invalid.
    pub fn load(path: &Path) -> Result<Self> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(Error::Config(format!("{}: {error}", path.display()))),
        }
    }

    /// The provider `id`.
    #[must_use]
    pub fn provider(&self, id: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|provider| provider.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn providers_are_read_in_the_files_order() {
        let config = ProvidersConfig::parse(
            r#"
            version = 1

            [[provider]]
            id = "company"
            name = "Company LiteLLM"
            url = "https://litellm.example.com"
            forms = ["anthropic", "openai"]

            [[provider]]
            id = "ollama"
            name = "Ollama"
            url = "http://localhost:11434/v1/"
            "#,
        )
        .unwrap();
        assert_eq!(
            config.providers,
            [
                ProviderConfig {
                    id: "company".into(),
                    name: "Company LiteLLM".into(),
                    url: "https://litellm.example.com".into(),
                    forms: vec![ApiForm::OpenAi, ApiForm::Anthropic],
                    sign_in: None,
                },
                ProviderConfig {
                    id: "ollama".into(),
                    name: "Ollama".into(),
                    url: "http://localhost:11434".into(),
                    forms: Vec::new(),
                    sign_in: None,
                },
            ]
        );
        assert_eq!(config.warnings, Vec::<String>::new());
        assert_eq!(config.provider("ollama").unwrap().name, "Ollama");
    }

    #[test]
    fn the_version_is_required_and_a_newer_one_refused() {
        let missing =
            ProvidersConfig::parse("[[provider]]\nid = \"a\"\nname = \"A\"\nurl = \"https://a.example.com\"\n")
                .unwrap_err();
        assert!(missing.to_string().contains("add `version = 1`"), "{missing}");
        let newer = ProvidersConfig::parse("version = 2\n").unwrap_err();
        assert!(newer.to_string().contains("written by a newer Gargouille"), "{newer}");
        assert!(ProvidersConfig::parse("version = 0\n").is_err());
        assert!(
            ProvidersConfig::parse("").is_err(),
            "an empty file has no version either"
        );
        assert_eq!(
            ProvidersConfig::parse("version = 1\n").unwrap(),
            ProvidersConfig::default()
        );
    }

    #[test]
    fn unknown_keys_and_forms_are_warnings() {
        let config = ProvidersConfig::parse(
            r#"
            version = 1
            default = "company"

            [[provider]]
            id = "company"
            name = "Company"
            url = "https://litellm.example.com"
            forms = ["openai", "azure"]
            api_key = "never here"
            "#,
        )
        .unwrap();
        assert_eq!(
            config.warnings,
            [
                "providers.toml: `default` is unknown to this version, left out",
                "providers.toml: provider \"company\": the API form `azure` is unknown to this version, left out",
                "providers.toml: provider \"company\": `api_key` is unknown to this version, left out",
            ]
        );
        assert_eq!(config.providers[0].forms, [ApiForm::OpenAi]);
    }

    #[test]
    fn a_wrong_provider_is_refused() {
        let provider = |id: &str, name: &str, url: &str| {
            format!("version = 1\n[[provider]]\nid = \"{id}\"\nname = \"{name}\"\nurl = \"{url}\"\n")
        };
        assert!(ProvidersConfig::parse(&provider("a b", "A", "https://a.example.com")).is_err());
        assert!(ProvidersConfig::parse(&provider("a", " ", "https://a.example.com")).is_err());
        assert!(ProvidersConfig::parse(&provider("a", "A", "a.example.com")).is_err());
        let twice = provider("a", "A", "https://a.example.com");
        let twice = format!("{twice}{}", twice.trim_start_matches("version = 1\n"));
        let error = ProvidersConfig::parse(&twice).unwrap_err();
        assert!(error.to_string().contains("declared twice"), "{error}");
    }

    #[test]
    fn a_missing_file_is_no_provider() {
        let config = ProvidersConfig::load(Path::new("/nonexistent/gargouille/providers.toml")).unwrap();
        assert_eq!(config, ProvidersConfig::default());
    }

    #[test]
    fn a_sign_in_is_kept_only_for_the_known_provider_at_that_url() {
        let config = ProvidersConfig::parse(
            "version = 1\n\n[[provider]]\nid = \"openrouter\"\nname = \"OpenRouter\"\nurl = \"https://openrouter.ai/api\"\n\
             sign_in = \"openrouter\"\n\n[[provider]]\nid = \"moved\"\nname = \"Moved\"\nurl = \"https://gateway.example.com\"\n\
             sign_in = \"openrouter\"\n\n[[provider]]\nid = \"newer\"\nname = \"Newer\"\nurl = \"https://openrouter.ai/api\"\n\
             sign_in = \"someday\"\n",
        )
        .unwrap();
        assert_eq!(
            config
                .providers
                .iter()
                .map(|provider| provider.sign_in.as_deref())
                .collect::<Vec<_>>(),
            [Some("openrouter"), None, None]
        );
        assert_eq!(config.warnings.len(), 2, "{:?}", config.warnings);
        assert!(config.warnings[0].contains("\"moved\""), "{:?}", config.warnings);
    }
}
