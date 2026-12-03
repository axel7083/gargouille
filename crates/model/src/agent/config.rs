//! A session's config options (model, effort, mode, speed…), as the agent offers them, and the
//! values the user may set. Session modes are not used: a mode is an option of category
//! [`ConfigCategory::Mode`].
//!
//! The agent's order is kept: it is its priority, and ties between options of one category go to
//! the first. An option of a type this version does not know is never one of these: the adapter
//! drops it, and the agent keeps its current value.

/// A config option of a session.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConfigOption {
    /// Its id, which a value set names.
    pub id: String,
    /// What the user calls it.
    pub name: String,
    /// What the agent says about it.
    pub description: Option<String>,
    /// What it is about, for its placement: `None` when the agent did not say.
    pub category: Option<ConfigCategory>,
    /// Its type and current value.
    pub kind: ConfigKind,
}

/// What a config option is about, for the user interface only: never needed to set one.
/// `ModelConfig` and `Speed` go next to the model.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigCategory {
    /// The session's mode.
    Mode,
    /// The model.
    Model,
    /// A setting of the model, such as its context size.
    ModelConfig,
    /// How fast the model answers; a boolean one is faster when `true`.
    Speed,
    /// How much the model thinks.
    ThoughtLevel,
    /// One this version does not know, or the agent's own (`_…`), as sent.
    Other(String),
}

/// A config option's type and current value.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigKind {
    /// One value among those offered.
    Select {
        /// The value id in use.
        current: String,
        /// The values offered, in the agent's order.
        options: ConfigChoices,
    },
    /// On or off.
    Boolean {
        /// Its value.
        current: bool,
    },
}

/// The values a select offers: a list, or groups of them, never both.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigChoices {
    /// A list.
    Flat(Vec<ConfigChoice>),
    /// Groups, each under a header.
    Grouped(Vec<ConfigGroup>),
}

/// A value a select offers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConfigChoice {
    /// Its id, which setting it names.
    pub value: String,
    /// What the user calls it.
    pub name: String,
    /// What the agent says about it.
    pub description: Option<String>,
}

/// A group of values a select offers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ConfigGroup {
    /// Its id.
    pub id: String,
    /// Its header.
    pub name: String,
    /// Its values.
    pub options: Vec<ConfigChoice>,
}

/// A value of a config option, as set or remembered.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigValue {
    /// A select's value id.
    Id(String),
    /// A boolean.
    Boolean(bool),
}

impl std::fmt::Display for ConfigValue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Id(id) => write!(f, "{id:?}"),
            Self::Boolean(value) => write!(f, "{value}"),
        }
    }
}

/// Why a value cannot be set: nothing is sent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// The session offers no option with this id.
    #[error("the session has no config option {0:?}")]
    UnknownOption(String),
    /// The value is not one the select offers.
    #[error("{value} is not a value of config option {option:?}")]
    NotOffered {
        /// The option.
        option: String,
        /// The value.
        value: ConfigValue,
    },
    /// A boolean for a select, or a value id for a boolean.
    #[error("config option {option:?} takes {expected}")]
    WrongType {
        /// The option.
        option: String,
        /// What it takes: "a value id", "a boolean".
        expected: &'static str,
    },
}

impl ConfigChoices {
    /// Every value, groups flattened, in order.
    pub fn iter(&self) -> impl Iterator<Item = &ConfigChoice> {
        let (flat, grouped): (&[ConfigChoice], &[ConfigGroup]) = match self {
            Self::Flat(choices) => (choices, &[]),
            Self::Grouped(groups) => (&[], groups),
        };
        flat.iter().chain(grouped.iter().flat_map(|group| &group.options))
    }
}

impl ConfigOption {
    /// Its current value.
    #[must_use]
    pub fn current(&self) -> ConfigValue {
        match &self.kind {
            ConfigKind::Select { current, .. } => ConfigValue::Id(current.clone()),
            ConfigKind::Boolean { current } => ConfigValue::Boolean(*current),
        }
    }

    /// Whether `value` may be set: a value id the select offers, a boolean for a boolean.
    ///
    /// # Errors
    ///
    /// [`ConfigError::WrongType`] or [`ConfigError::NotOffered`].
    pub fn check(&self, value: &ConfigValue) -> Result<(), ConfigError> {
        match (&self.kind, value) {
            (ConfigKind::Select { options, .. }, ConfigValue::Id(id)) => {
                if options.iter().any(|choice| &choice.value == id) {
                    Ok(())
                } else {
                    Err(ConfigError::NotOffered {
                        option: self.id.clone(),
                        value: value.clone(),
                    })
                }
            }
            (ConfigKind::Boolean { .. }, ConfigValue::Boolean(_)) => Ok(()),
            (ConfigKind::Select { .. }, ConfigValue::Boolean(_)) => Err(ConfigError::WrongType {
                option: self.id.clone(),
                expected: "a value id",
            }),
            (ConfigKind::Boolean { .. }, ConfigValue::Id(_)) => Err(ConfigError::WrongType {
                option: self.id.clone(),
                expected: "a boolean",
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(value: &str) -> ConfigChoice {
        ConfigChoice {
            value: value.into(),
            name: value.to_uppercase(),
            description: None,
        }
    }

    fn model() -> ConfigOption {
        ConfigOption {
            id: "model".into(),
            name: "Model".into(),
            description: None,
            category: Some(ConfigCategory::Model),
            kind: ConfigKind::Select {
                current: "fast".into(),
                options: ConfigChoices::Grouped(vec![
                    ConfigGroup {
                        id: "recommended".into(),
                        name: "Recommended".into(),
                        options: vec![choice("fast")],
                    },
                    ConfigGroup {
                        id: "more".into(),
                        name: "More".into(),
                        options: vec![choice("smart"), choice("slow")],
                    },
                ]),
            },
        }
    }

    #[test]
    fn a_select_takes_an_offered_value_of_any_group_only() {
        let model = model();
        assert_eq!(model.check(&ConfigValue::Id("slow".into())), Ok(()));
        assert_eq!(model.check(&ConfigValue::Id("fast".into())), Ok(()));
        assert_eq!(
            model.check(&ConfigValue::Id("gone".into())),
            Err(ConfigError::NotOffered {
                option: "model".into(),
                value: ConfigValue::Id("gone".into())
            })
        );
        assert!(matches!(
            model.check(&ConfigValue::Boolean(true)),
            Err(ConfigError::WrongType { .. })
        ));
        assert_eq!(model.current(), ConfigValue::Id("fast".into()));
    }

    #[test]
    fn a_boolean_takes_a_boolean_only() {
        let fast = ConfigOption {
            id: "fast".into(),
            name: "Fast".into(),
            description: None,
            category: Some(ConfigCategory::Speed),
            kind: ConfigKind::Boolean { current: false },
        };
        assert_eq!(fast.check(&ConfigValue::Boolean(true)), Ok(()));
        assert!(matches!(
            fast.check(&ConfigValue::Id("true".into())),
            Err(ConfigError::WrongType { .. })
        ));
        assert_eq!(fast.current(), ConfigValue::Boolean(false));
    }
}
