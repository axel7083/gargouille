//! `providers.toml` as written, changed in place: what the user wrote by hand (comments, order,
//! spacing, keys this build does not know) stays.

use std::path::{Path, PathBuf};

use toml_edit::{Array, ArrayOfTables, DocumentMut, InlineTable, Item, Table, Value, value};

use crate::config::{PROVIDERS_VERSION, ProvidersConfig};
use crate::{ApiForm, Error, ModelChoice, Result, Role, normalize_url};

/// A provider to add, or what one becomes when edited (its id names it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewProvider {
    /// Its id: names it in the file and its key in the keychain.
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// Its base URL, with or without `/v1`: stored without ([`normalize_url`]).
    pub url: String,
    /// The API forms a test found it speaks ([`crate::ProviderTest::forms`]).
    pub forms: Vec<ApiForm>,
}

/// `providers.toml`, open for changes.
#[derive(Debug, Clone)]
pub struct ProvidersFile {
    path: PathBuf,
    document: DocumentMut,
}

impl ProvidersFile {
    /// Opens `path`; a missing file is a new one, with its version.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, or is not a valid `providers.toml`: it is not changed
    /// blindly.
    pub fn open(path: &Path) -> Result<Self> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => {
                ProvidersConfig::parse(&text)?;
                text
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                format!("version = {PROVIDERS_VERSION}\n")
            }
            Err(error) => return Err(Error::Config(format!("{}: {error}", path.display()))),
        };
        let document = text
            .parse::<DocumentMut>()
            .map_err(|error| Error::Config(error.to_string()))?;
        Ok(Self {
            path: path.to_owned(),
            document,
        })
    }

    /// What the file says now, checked.
    ///
    /// # Errors
    ///
    /// When the changes made it invalid.
    pub fn config(&self) -> Result<ProvidersConfig> {
        ProvidersConfig::parse(&self.document.to_string())
    }

    /// Adds `provider` at the end.
    ///
    /// # Errors
    ///
    /// When its id is taken, or the file would not load with it.
    pub fn add_provider(&mut self, provider: &NewProvider) -> Result<()> {
        let url = normalize_url(&provider.url)?;
        let mut table = Table::new();
        table.insert("id", value(&provider.id));
        table.insert("name", value(&provider.name));
        table.insert("url", value(url));
        table.insert("forms", value(forms(&provider.forms)));
        let mut changed = self.document.clone();
        match changed.get_mut("provider") {
            Some(Item::ArrayOfTables(tables)) => {
                if tables
                    .iter()
                    .any(|table| table.get("id").and_then(Item::as_str) == Some(provider.id.as_str()))
                {
                    return Err(Error::Config(format!(
                        "a provider {:?} is already configured",
                        provider.id
                    )));
                }
                tables.push(table);
            }
            Some(_) => return Err(Error::Config("`provider` is not a list of tables".to_owned())),
            None => {
                let mut tables = ArrayOfTables::new();
                tables.push(table);
                changed.insert("provider", Item::ArrayOfTables(tables));
            }
        }
        self.replace(changed)
    }

    /// Changes provider `provider.id`'s name, URL and forms where it is: its comments and the
    /// keys this build does not know stay.
    ///
    /// # Errors
    ///
    /// When there is no such provider, or the file would not load with the change.
    pub fn edit_provider(&mut self, provider: &NewProvider) -> Result<()> {
        let url = normalize_url(&provider.url)?;
        self.change(&provider.id, |table| {
            set(table, "name", provider.name.as_str().into());
            set(table, "url", url.into());
            set(table, "forms", forms(&provider.forms).into());
        })
    }

    /// Records that provider `id`'s key comes from signing in to the known provider `sign_in`
    /// (none: it is typed).
    ///
    /// # Errors
    ///
    /// When there is no such provider, or the file would not load with the change.
    pub fn set_sign_in(&mut self, id: &str, sign_in: Option<&str>) -> Result<()> {
        self.change(id, |table| match sign_in {
            Some(sign_in) => set(table, "sign_in", sign_in.into()),
            None => {
                table.remove("sign_in");
            }
        })
    }

    /// Records the API forms provider `id` speaks, as a test found.
    ///
    /// # Errors
    ///
    /// When there is no such provider.
    pub fn set_forms(&mut self, id: &str, found: &[ApiForm]) -> Result<()> {
        self.change(id, |table| set(table, "forms", forms(found).into()))
    }

    /// Removes provider `id`, and the models of `[models]` naming it; whether there were any.
    ///
    /// # Errors
    ///
    /// When there is no such provider.
    pub fn remove_provider(&mut self, id: &str) -> Result<bool> {
        let mut changed = self.document.clone();
        let Some(Item::ArrayOfTables(tables)) = changed.get_mut("provider") else {
            return Err(Error::Config(format!("providers.toml has no provider {id:?}")));
        };
        let Some(index) = tables
            .iter()
            .position(|table| table.get("id").and_then(Item::as_str) == Some(id))
        else {
            return Err(Error::Config(format!("providers.toml has no provider {id:?}")));
        };
        tables.remove(index);
        // Its models go with it: a provider added later under its id does not take them on.
        let mut models_named = false;
        if let Some(models) = changed.get_mut("models").and_then(Item::as_table_like_mut) {
            let named: Vec<String> = models
                .iter()
                .filter(|(_, entry)| {
                    entry
                        .as_table_like()
                        .and_then(|entry| entry.get("provider"))
                        .and_then(Item::as_str)
                        == Some(id)
                })
                .map(|(name, _)| name.to_owned())
                .collect();
            models_named = !named.is_empty();
            for name in named {
                models.remove(&name);
            }
            if models.is_empty() {
                changed.remove("models");
            }
        }
        self.replace(changed)?;
        Ok(models_named)
    }

    /// Sets the model of `role` (none: the default) in `[models]` to `choice`, or removes it
    /// (none). Its other entries, and what the user wrote around them, stay; the table goes once
    /// it is empty.
    ///
    /// # Errors
    ///
    /// When `choice` names no model, or `[models]` is not a table. A provider the file does not
    /// have is the caller's to refuse (the file would load, that model's calls off).
    pub fn set_model(&mut self, role: Option<Role>, choice: Option<&ModelChoice>) -> Result<()> {
        let name = role.map_or("default", Role::as_str);
        let not_a_table = || Error::Config("providers.toml: `models` is a table: [models]".to_owned());
        let mut changed = self.document.clone();
        let Some(choice) = choice else {
            if let Some(models) = changed.get_mut("models") {
                let models = models.as_table_like_mut().ok_or_else(not_a_table)?;
                models.remove(name);
                if models.is_empty() {
                    changed.remove("models");
                }
            }
            return self.replace(changed);
        };
        if choice.model.trim().is_empty() {
            return Err(Error::Config(format!("providers.toml: models.{name}: no model")));
        }
        let mut entry = InlineTable::new();
        entry.insert("provider", choice.provider.as_str().into());
        entry.insert("model", choice.model.as_str().into());
        if let Some(form) = choice.form {
            entry.insert("form", form.as_str().into());
        }
        if let Some(tokens) = choice.max_tokens {
            entry.insert("max_tokens", i64::from(tokens).into());
        }
        let models = changed
            .entry("models")
            .or_insert_with(|| Item::Table(Table::new()))
            .as_table_like_mut()
            .ok_or_else(not_a_table)?;
        let mut new = Value::InlineTable(entry);
        if let Some(old) = models.get(name).and_then(Item::as_value) {
            *new.decor_mut() = old.decor().clone();
        }
        models.insert(name, Item::Value(new));
        self.replace(changed)
    }

    /// Writes the file: checked first, then replaced in one step (a crash leaves the old one).
    ///
    /// # Errors
    ///
    /// When the content is invalid, or the file cannot be written.
    pub fn save(&self) -> Result<()> {
        let text = self.document.to_string();
        ProvidersConfig::parse(&text)?;
        let write = |error: std::io::Error| Error::Config(format!("{}: {error}", self.path.display()));
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).map_err(write)?;
        }
        let temporary = self.path.with_extension("toml.new");
        std::fs::write(&temporary, text).map_err(write)?;
        std::fs::rename(&temporary, &self.path).map_err(write)
    }

    /// Applies `change` to provider `id`'s table, if the file still loads after it.
    fn change(&mut self, id: &str, change: impl FnOnce(&mut Table)) -> Result<()> {
        let mut changed = self.document.clone();
        let table = match changed.get_mut("provider") {
            Some(Item::ArrayOfTables(tables)) => tables
                .iter_mut()
                .find(|table| table.get("id").and_then(Item::as_str) == Some(id)),
            _ => None,
        };
        let Some(table) = table else {
            return Err(Error::Config(format!("providers.toml has no provider {id:?}")));
        };
        change(table);
        self.replace(changed)
    }

    /// Takes `changed` if it still loads.
    fn replace(&mut self, changed: DocumentMut) -> Result<()> {
        ProvidersConfig::parse(&changed.to_string())?;
        self.document = changed;
        Ok(())
    }
}

/// The forms as the file writes them: `["openai", "anthropic"]`, in [`ApiForm::ALL`]'s order.
fn forms(forms: &[ApiForm]) -> Array {
    ApiForm::ALL
        .into_iter()
        .filter(|form| forms.contains(form))
        .map(ApiForm::as_str)
        .collect()
}

/// Sets `key` to `new`, keeping the spacing and comment around the value it replaces.
fn set(table: &mut Table, key: &str, mut new: Value) {
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *new.decor_mut() = old.decor().clone();
    }
    table.insert(key, Item::Value(new));
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "gargouille-providers-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn company() -> NewProvider {
        NewProvider {
            id: "company".into(),
            name: "Company LiteLLM".into(),
            url: "https://litellm.example.com/v1/".into(),
            forms: vec![ApiForm::Anthropic, ApiForm::OpenAi],
        }
    }

    #[test]
    fn a_new_file_starts_with_its_version_and_takes_providers() {
        let dir = TempDir::new();
        let path = dir.0.join("config").join("providers.toml");
        let mut file = ProvidersFile::open(&path).unwrap();
        file.add_provider(&company()).unwrap();
        file.save().unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("version = 1\n"), "{text}");
        assert!(
            text.contains("url = \"https://litellm.example.com\"\nforms = [\"openai\", \"anthropic\"]"),
            "stored without /v1, forms in order: {text}"
        );
        let config = ProvidersConfig::load(&path).unwrap();
        assert_eq!(config.providers[0].forms, [ApiForm::OpenAi, ApiForm::Anthropic]);
    }

    #[test]
    fn what_the_user_wrote_stays() {
        let dir = TempDir::new();
        let path = dir.0.join("providers.toml");
        let written = "# My providers.\nversion = 1\n\n# At home.\n[[provider]]\nid = \"ollama\"   # short\nname = \"Ollama\"  # the old name\nurl = \"http://localhost:11434\"\nmine = true\n";
        std::fs::write(&path, written).unwrap();

        let mut file = ProvidersFile::open(&path).unwrap();
        file.add_provider(&company()).unwrap();
        file.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.starts_with(written), "{text}");

        file.edit_provider(&NewProvider {
            id: "ollama".into(),
            name: "Ollama here".into(),
            url: "http://localhost:11434/v1".into(),
            forms: vec![ApiForm::OpenAi],
        })
        .unwrap();
        file.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with(
                "# My providers.\nversion = 1\n\n# At home.\n[[provider]]\nid = \"ollama\"   # short\nname = \"Ollama here\"  # the old name\nurl = \"http://localhost:11434\"\nmine = true\nforms = [\"openai\"]\n"
            ),
            "{text}"
        );
        assert!(text.contains("id = \"company\""), "{text}");
    }

    #[test]
    fn a_change_that_would_not_load_is_refused_and_nothing_changes() {
        let dir = TempDir::new();
        let mut file = ProvidersFile::open(&dir.0.join("providers.toml")).unwrap();
        file.add_provider(&company()).unwrap();

        assert!(file.add_provider(&company()).is_err(), "the id is taken");
        let bad_url = NewProvider {
            id: "other".into(),
            url: "litellm.example.com".into(),
            ..company()
        };
        assert!(file.add_provider(&bad_url).is_err());
        let bad_id = NewProvider {
            id: "a/b".into(),
            ..company()
        };
        assert!(file.add_provider(&bad_id).is_err());
        let nameless = NewProvider {
            name: String::new(),
            ..company()
        };
        assert!(file.edit_provider(&nameless).is_err());
        assert!(
            file.edit_provider(&NewProvider {
                id: "nowhere".into(),
                ..company()
            })
            .is_err()
        );
        let config = file.config().unwrap();
        assert_eq!(config.providers.len(), 1);
        assert_eq!(config.providers[0].name, "Company LiteLLM");
    }

    #[test]
    fn forms_are_recorded_and_a_provider_removed() {
        let dir = TempDir::new();
        let mut file = ProvidersFile::open(&dir.0.join("providers.toml")).unwrap();
        file.add_provider(&company()).unwrap();
        file.set_forms("company", &[ApiForm::Anthropic]).unwrap();
        assert_eq!(file.config().unwrap().providers[0].forms, [ApiForm::Anthropic]);
        assert!(!file.remove_provider("company").unwrap(), "no model named it");
        assert_eq!(file.config().unwrap().providers, []);
        assert!(file.remove_provider("company").is_err());
        assert!(file.set_forms("company", &[]).is_err());
    }

    fn chosen(provider: &str, model: &str) -> ModelChoice {
        ModelChoice {
            provider: provider.into(),
            model: model.into(),
            form: Some(ApiForm::OpenAi),
            max_tokens: None,
        }
    }

    #[test]
    fn a_model_is_chosen_changed_and_removed_in_place() {
        let dir = TempDir::new();
        let path = dir.0.join("providers.toml");
        let written = "# My providers.\nversion = 1\n\n[[provider]]\nid = \"company\"\nname = \"Company\"\nurl = \"https://litellm.example.com\"\n\n[[provider]]\nid = \"ollama\"\nname = \"Ollama\"\nurl = \"http://localhost:11434\"\n";
        std::fs::write(&path, written).unwrap();

        let mut file = ProvidersFile::open(&path).unwrap();
        file.set_model(None, Some(&chosen("company", "gpt-5-mini"))).unwrap();
        file.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert_eq!(
            text,
            format!(
                "{written}\n[models]\ndefault = {{ provider = \"company\", model = \"gpt-5-mini\", form = \"openai\" }}\n"
            )
        );
        let config = ProvidersConfig::load(&path).unwrap();
        assert_eq!(
            config.models.for_role(Role::Brief),
            Some(&chosen("company", "gpt-5-mini"))
        );

        // Another role's own entry, written by hand, stays; the default is replaced where it is.
        std::fs::write(
            &path,
            format!("{text}# Mine.\nbrief = {{ provider = \"ollama\", model = \"qwen3\" }}  # local\n"),
        )
        .unwrap();
        let mut file = ProvidersFile::open(&path).unwrap();
        let tokens = ModelChoice {
            max_tokens: Some(900),
            form: None,
            ..chosen("ollama", "small")
        };
        file.set_model(None, Some(&tokens)).unwrap();
        file.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.ends_with(
                "[models]\ndefault = { provider = \"ollama\", model = \"small\", max_tokens = 900 }\n# Mine.\nbrief = { provider = \"ollama\", model = \"qwen3\" }  # local\n"
            ),
            "{text}"
        );

        // None removes it; the role's own entry stays.
        let mut file = ProvidersFile::open(&path).unwrap();
        file.set_model(None, None).unwrap();
        file.save().unwrap();
        let config = ProvidersConfig::load(&path).unwrap();
        assert_eq!(config.models.default, None);
        assert_eq!(config.models.for_role(Role::Brief).unwrap().model, "qwen3");

        // The last entry gone, so is the table.
        let mut file = ProvidersFile::open(&path).unwrap();
        file.set_model(Some(Role::Brief), None).unwrap();
        file.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("[models]"), "{text}");
        assert!(text.starts_with(written), "{text}");
    }

    #[test]
    fn a_model_without_a_name_is_refused() {
        let dir = TempDir::new();
        let mut file = ProvidersFile::open(&dir.0.join("providers.toml")).unwrap();
        file.add_provider(&company()).unwrap();
        assert!(
            file.set_model(
                None,
                Some(&ModelChoice {
                    model: " ".into(),
                    ..chosen("company", "m")
                })
            )
            .is_err()
        );
        assert_eq!(file.config().unwrap().models, crate::Models::default());
    }

    #[test]
    fn a_provider_removed_takes_its_models_with_it() {
        let dir = TempDir::new();
        let mut file = ProvidersFile::open(&dir.0.join("providers.toml")).unwrap();
        file.add_provider(&company()).unwrap();
        file.add_provider(&NewProvider {
            id: "ollama".into(),
            name: "Ollama".into(),
            url: "http://localhost:11434".into(),
            forms: vec![ApiForm::OpenAi],
        })
        .unwrap();
        file.set_model(None, Some(&chosen("company", "gpt-5-mini"))).unwrap();
        file.set_model(Some(Role::Brief), Some(&chosen("ollama", "small")))
            .unwrap();
        assert!(file.remove_provider("company").unwrap(), "it had a model");
        let models = file.config().unwrap().models;
        assert_eq!(
            models.default, None,
            "no paid model comes back with a provider of its id"
        );
        assert_eq!(models.for_role(Role::Brief), Some(&chosen("ollama", "small")));
    }

    #[test]
    fn an_invalid_file_is_not_opened_for_changes() {
        let dir = TempDir::new();
        let path = dir.0.join("providers.toml");
        std::fs::write(&path, "[[provider]]\nid = \"x\"\n").unwrap();
        assert!(ProvidersFile::open(&path).is_err());
    }
}
