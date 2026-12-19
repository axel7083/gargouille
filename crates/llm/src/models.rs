//! `providers.toml`'s `[models]`: which model each of Gargouille's own calls goes to.
//!
//! ```toml
//! [models]
//! default = { provider = "company", model = "claude-haiku-5-5", form = "anthropic" }
//! brief = { provider = "ollama", model = "qwen3:8b", max_tokens = 2000 }
//! ```
//!
//! A role without a model of its own takes `default`; without either, the role's calls are off,
//! and so are they when its own model is left out (an unknown provider or form).

use std::collections::{BTreeMap, BTreeSet};

use crate::config::ProviderConfig;
use crate::{ApiForm, Error, Result};

/// What Gargouille calls a model for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Role {
    /// An item's brief: headline, summary, why it needs the user.
    Brief,
    /// Suggested actions on an item.
    Suggestion,
    /// The next prompts offered after an agent's turn.
    NextPrompt,
}

impl Role {
    /// Every role, in the order they are shown.
    pub const ALL: [Self; 3] = [Self::Brief, Self::Suggestion, Self::NextPrompt];

    /// How `providers.toml` and the store write it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Brief => "brief",
            Self::Suggestion => "suggestion",
            Self::NextPrompt => "next_prompt",
        }
    }

    /// The role `name` names.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|role| role.as_str() == name)
    }
}

impl std::fmt::Display for Role {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A model to call: on which provider, in which form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChoice {
    /// The provider's id in `providers.toml`.
    pub provider: String,
    /// The model's id, as the provider lists it.
    pub model: String,
    /// The form it is asked in; when not said, the provider's first recorded form.
    pub form: Option<ApiForm>,
    /// How many tokens an answer may take (Anthropic's form); when not said,
    /// [`crate::DEFAULT_MAX_TOKENS`].
    pub max_tokens: Option<u32>,
}

impl ModelChoice {
    /// The form to ask `provider` (this choice's) in: the one said, or the first it was recorded
    /// speaking; none when it was never tested.
    #[must_use]
    pub fn form_for(&self, provider: &ProviderConfig) -> Option<ApiForm> {
        self.form.or_else(|| provider.forms.first().copied())
    }
}

/// The models of each role, and the fallback.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Models {
    /// The model of the roles without one of their own.
    pub default: Option<ModelChoice>,
    /// Each role's own.
    pub roles: BTreeMap<Role, ModelChoice>,
    /// The roles whose own model was left out (an unknown provider or form): off, never sent to
    /// the default instead (a role kept on this machine must not reach a paid provider).
    pub off: BTreeSet<Role>,
}

impl Models {
    /// The model `role`'s calls go to: its own, or the default; none when its calls are off.
    #[must_use]
    pub fn for_role(&self, role: Role) -> Option<&ModelChoice> {
        if self.off.contains(&role) {
            return None;
        }
        self.roles.get(&role).or(self.default.as_ref())
    }

    /// Reads `[models]`, given the providers declared: an entry naming an unknown provider, an
    /// unknown form or an unknown role is left out with a warning.
    pub(crate) fn parse(table: &toml::Table, providers: &[ProviderConfig], warnings: &mut Vec<String>) -> Result<Self> {
        let mut models = Self::default();
        for (name, entry) in table {
            let role = if name == "default" {
                None
            } else if let Some(role) = Role::parse(name) {
                Some(role)
            } else {
                warnings.push(format!(
                    "providers.toml: models: `{name}` is no role this version knows, left out"
                ));
                continue;
            };
            let Some(choice) = choice(name, entry, providers, warnings)? else {
                if let Some(role) = role {
                    models.off.insert(role);
                }
                continue;
            };
            match role {
                None => models.default = Some(choice),
                Some(role) => {
                    models.roles.insert(role, choice);
                }
            }
        }
        Ok(models)
    }
}

fn choice(
    name: &str,
    entry: &toml::Value,
    providers: &[ProviderConfig],
    warnings: &mut Vec<String>,
) -> Result<Option<ModelChoice>> {
    let invalid = |why: &str| Error::Config(format!("providers.toml: models.{name}: {why}"));
    let table = entry
        .as_table()
        .ok_or_else(|| invalid("a table: { provider = \"…\", model = \"…\" }"))?;
    let text = |key: &str| -> Result<String> {
        match table.get(key) {
            Some(toml::Value::String(value)) if !value.trim().is_empty() => Ok(value.clone()),
            Some(_) => Err(invalid(&format!("`{key}` is not a name"))),
            None => Err(invalid(&format!("`{key}` is missing"))),
        }
    };
    let provider = text("provider")?;
    let model = text("model")?;
    let max_tokens = match table.get("max_tokens") {
        None => None,
        Some(toml::Value::Integer(tokens)) => Some(
            u32::try_from(*tokens)
                .ok()
                .filter(|tokens| *tokens > 0)
                .ok_or_else(|| invalid("`max_tokens` is a positive number"))?,
        ),
        Some(_) => return Err(invalid("`max_tokens` is a positive number")),
    };
    let form = match table.get("form") {
        None => None,
        Some(toml::Value::String(form)) => {
            if let Some(form) = ApiForm::parse(form) {
                Some(form)
            } else {
                warnings.push(format!(
                    "providers.toml: models.{name}: the API form `{form}` is unknown to this version, left out"
                ));
                return Ok(None);
            }
        }
        Some(_) => return Err(invalid("`form` is \"openai\" or \"anthropic\"")),
    };
    for key in table.keys() {
        if !matches!(key.as_str(), "provider" | "model" | "form" | "max_tokens") {
            warnings.push(format!(
                "providers.toml: models.{name}: `{key}` is unknown to this version, left out"
            ));
        }
    }
    if !providers.iter().any(|known| known.id == provider) {
        warnings.push(format!(
            "providers.toml: models.{name}: there is no provider {provider:?}: its calls are off"
        ));
        return Ok(None);
    }
    Ok(Some(ModelChoice {
        provider,
        model,
        form,
        max_tokens,
    }))
}

#[cfg(test)]
mod tests {
    use crate::{ApiForm, ProviderConfig, ProvidersConfig};

    use super::*;

    const PROVIDERS: &str = r#"
        version = 1

        [[provider]]
        id = "company"
        name = "Company"
        url = "https://litellm.example.com"
        forms = ["openai", "anthropic"]

        [[provider]]
        id = "ollama"
        name = "Ollama"
        url = "http://localhost:11434"
    "#;

    #[test]
    fn each_role_takes_its_model_or_the_default() {
        let config = ProvidersConfig::parse(&format!(
            "{PROVIDERS}\n[models]\ndefault = {{ provider = \"company\", model = \"claude-haiku-5-5\", form = \"anthropic\" }}\nbrief = {{ provider = \"ollama\", model = \"qwen3:8b\", max_tokens = 2000 }}\n"
        ))
        .unwrap();
        assert_eq!(config.warnings, Vec::<String>::new());
        let brief = config.models.for_role(Role::Brief).unwrap();
        assert_eq!(
            *brief,
            ModelChoice {
                provider: "ollama".into(),
                model: "qwen3:8b".into(),
                form: None,
                max_tokens: Some(2000),
            }
        );
        let suggestion = config.models.for_role(Role::Suggestion).unwrap();
        assert_eq!(suggestion.model, "claude-haiku-5-5");
        assert_eq!(suggestion.form, Some(ApiForm::Anthropic));
        assert_eq!(config.models.for_role(Role::NextPrompt), Some(suggestion));
    }

    #[test]
    fn without_models_every_role_is_off() {
        let config = ProvidersConfig::parse(PROVIDERS).unwrap();
        for role in Role::ALL {
            assert_eq!(config.models.for_role(role), None);
        }
        let only_brief = ProvidersConfig::parse(&format!(
            "{PROVIDERS}\n[models]\nbrief = {{ provider = \"company\", model = \"gpt-5-mini\" }}\n"
        ))
        .unwrap();
        assert!(only_brief.models.for_role(Role::Brief).is_some());
        assert_eq!(only_brief.models.for_role(Role::Suggestion), None);
    }

    #[test]
    fn what_this_version_does_not_know_is_a_warning() {
        let config = ProvidersConfig::parse(&format!(
            "{PROVIDERS}\n[models]\njudge = {{ provider = \"company\", model = \"m\" }}\nbrief = {{ provider = \"gone\", model = \"m\" }}\nsuggestion = {{ provider = \"company\", model = \"m\", form = \"gemini\" }}\nnext_prompt = {{ provider = \"company\", model = \"m\", temperature = 0 }}\n"
        ))
        .unwrap();
        assert_eq!(
            config.warnings,
            [
                "providers.toml: models.brief: there is no provider \"gone\": its calls are off",
                "providers.toml: models: `judge` is no role this version knows, left out",
                "providers.toml: models.next_prompt: `temperature` is unknown to this version, left out",
                "providers.toml: models.suggestion: the API form `gemini` is unknown to this version, left out",
            ]
        );
        assert_eq!(
            config.models.roles.keys().copied().collect::<Vec<_>>(),
            [Role::NextPrompt]
        );
    }

    #[test]
    fn a_role_whose_own_model_is_left_out_is_off_not_the_default() {
        let config = ProvidersConfig::parse(&format!(
            "{PROVIDERS}\n[models]\ndefault = {{ provider = \"company\", model = \"paid\" }}\nbrief = {{ provider = \"gone\", model = \"local\" }}\nsuggestion = {{ provider = \"ollama\", model = \"local\", form = \"gemini\" }}\n"
        ))
        .unwrap();
        assert_eq!(config.models.for_role(Role::Brief), None, "a missing provider");
        assert_eq!(config.models.for_role(Role::Suggestion), None, "an unknown form");
        assert_eq!(config.models.for_role(Role::NextPrompt).unwrap().model, "paid");
    }

    #[test]
    fn a_wrong_entry_is_refused() {
        for entry in [
            "brief = \"company\"",
            "brief = { model = \"m\" }",
            "brief = { provider = \"company\" }",
            "brief = { provider = \"company\", model = \"\" }",
            "brief = { provider = \"company\", model = \"m\", max_tokens = 0 }",
            "brief = { provider = \"company\", model = \"m\", form = 1 }",
        ] {
            assert!(
                ProvidersConfig::parse(&format!("{PROVIDERS}\n[models]\n{entry}\n")).is_err(),
                "{entry}"
            );
        }
        assert!(ProvidersConfig::parse("version = 1\nmodels = 1\n").is_err());
    }

    #[test]
    fn the_form_is_the_one_said_or_the_first_recorded() {
        let provider = |forms: Vec<ApiForm>| ProviderConfig {
            id: "p".into(),
            name: "P".into(),
            url: "https://p.example.com".into(),
            forms,
            sign_in: None,
        };
        let choice = ModelChoice {
            provider: "p".into(),
            model: "m".into(),
            form: None,
            max_tokens: None,
        };
        assert_eq!(
            choice.form_for(&provider(vec![ApiForm::Anthropic])),
            Some(ApiForm::Anthropic)
        );
        assert_eq!(
            choice.form_for(&provider(vec![ApiForm::OpenAi, ApiForm::Anthropic])),
            Some(ApiForm::OpenAi)
        );
        assert_eq!(choice.form_for(&provider(Vec::new())), None);
        let said = ModelChoice {
            form: Some(ApiForm::Anthropic),
            ..choice
        };
        assert_eq!(said.form_for(&provider(Vec::new())), Some(ApiForm::Anthropic));
    }
}
