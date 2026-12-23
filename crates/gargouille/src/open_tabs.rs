//! The open tabs as `ui.toml` keeps them: what each shows and which one was in front, in order.
//! A new session not started yet (a draft) is not kept: nothing of it is stored.

use gargouille_engine::ViewId;
use gargouille_model::ItemKey;
use gargouille_model::agent::SessionKey;
use gpui_kit::SharedString;
use serde::{Deserialize, Serialize};

use crate::text;

/// What a tab shows, to find it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Opened {
    /// An item, with its conversation.
    Item(ItemKey),
    /// A session.
    Session(SessionKey),
    /// A view of items.
    View(ViewId),
    /// The review of a pull or merge request.
    Review(ItemKey),
    /// A settings page.
    Settings(SettingsPage),
}

/// A section of the settings, listed in the Settings place's side panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    /// The forges and trackers Gargouille reads, and their feeds.
    Connections,
    /// The endpoints serving models.
    Providers,
    /// The coding agents.
    Agents,
    /// How the window looks.
    Appearance,
    /// What Gargouille tells, and how.
    Notifications,
}

impl Section {
    /// Every section, in the side panel's order.
    pub const ALL: [Self; 5] = [
        Self::Connections,
        Self::Providers,
        Self::Agents,
        Self::Appearance,
        Self::Notifications,
    ];

    /// Its id, in element ids.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Connections => "connections",
            Self::Providers => "providers",
            Self::Agents => "agents",
            Self::Appearance => "appearance",
            Self::Notifications => "notifications",
        }
    }

    /// What it is called.
    #[must_use]
    pub fn name(self) -> SharedString {
        text(match self {
            Self::Connections => "settings.section.connections",
            Self::Providers => "settings.section.providers",
            Self::Agents => "settings.section.agents",
            Self::Appearance => "settings.section.appearance",
            Self::Notifications => "settings.section.notifications",
        })
    }
}

/// What a settings tab shows: a section, one connection or one agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsPage {
    /// A section's page.
    Section(Section),
    /// The connection with this id: its account and feeds.
    Connection(String),
    /// The agent with this id: how it reaches its model, what it supports.
    Agent(String),
}

impl SettingsPage {
    /// The section it belongs to, highlighted in the side panel.
    #[must_use]
    pub fn section(&self) -> Section {
        match self {
            Self::Section(section) => *section,
            Self::Connection(_) => Section::Connections,
            Self::Agent(_) => Section::Agents,
        }
    }
}

/// The tabs open, in order, and the one in front.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenTabs {
    /// What each shows, in order.
    pub tabs: Vec<Opened>,
    /// Where the one in front is among them.
    pub active: Option<usize>,
}

/// A tab as written in `ui.toml`: a `[[tabs]]` table.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Written {
    #[serde(flatten)]
    shows: Shows,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    active: bool,
}

/// What a tab shows, as written: its `kind`, then what names it.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Shows {
    Item { item: ItemKey },
    Session { session: i64 },
    Review { item: ItemKey },
    ReviewRequests,
    Authored,
    Assigned,
    List { feed: String },
    Board { feed: String },
    View { view: i64 },
    Settings { section: String },
    Connection { connection: String },
    Agent { agent: String },
}

impl From<&Opened> for Shows {
    fn from(opened: &Opened) -> Self {
        match opened {
            Opened::Item(item) => Self::Item { item: item.clone() },
            Opened::Session(session) => Self::Session { session: session.0 },
            Opened::Review(item) => Self::Review { item: item.clone() },
            Opened::View(ViewId::ReviewRequests) => Self::ReviewRequests,
            Opened::View(ViewId::Authored) => Self::Authored,
            Opened::View(ViewId::Assigned) => Self::Assigned,
            Opened::View(ViewId::List(feed)) => Self::List { feed: feed.clone() },
            Opened::View(ViewId::Board(feed)) => Self::Board { feed: feed.clone() },
            Opened::View(ViewId::Saved(view)) => Self::View { view: *view },
            Opened::Settings(SettingsPage::Section(section)) => Self::Settings {
                section: section.id().to_owned(),
            },
            Opened::Settings(SettingsPage::Connection(id)) => Self::Connection { connection: id.clone() },
            Opened::Settings(SettingsPage::Agent(id)) => Self::Agent { agent: id.clone() },
        }
    }
}

impl TryFrom<Shows> for Opened {
    type Error = String;

    fn try_from(shows: Shows) -> Result<Self, String> {
        Ok(match shows {
            Shows::Item { item } => Self::Item(item),
            Shows::Session { session } => Self::Session(SessionKey(session)),
            Shows::Review { item } => Self::Review(item),
            Shows::ReviewRequests => Self::View(ViewId::ReviewRequests),
            Shows::Authored => Self::View(ViewId::Authored),
            Shows::Assigned => Self::View(ViewId::Assigned),
            Shows::List { feed } => Self::View(ViewId::List(feed)),
            Shows::Board { feed } => Self::View(ViewId::Board(feed)),
            Shows::View { view } => Self::View(ViewId::Saved(view)),
            Shows::Settings { section } => Section::ALL
                .into_iter()
                .find(|known| known.id() == section)
                .map(|section| Self::Settings(SettingsPage::Section(section)))
                .ok_or_else(|| format!("no settings section `{section}`"))?,
            Shows::Connection { connection } => Self::Settings(SettingsPage::Connection(connection)),
            Shows::Agent { agent } => Self::Settings(SettingsPage::Agent(agent)),
        })
    }
}

impl OpenTabs {
    /// Reads the `[[tabs]]` tables of `ui.toml`. One this build does not understand is left out,
    /// the others kept, and a warning says why; so is one listed twice.
    pub(crate) fn read(written: Vec<toml::Value>) -> (Self, Vec<String>) {
        let (mut open, mut warnings) = (Self::default(), Vec::new());
        for table in written {
            let read = table
                .try_into::<Written>()
                .map_err(|error| error.to_string())
                .and_then(|tab| Ok((Opened::try_from(tab.shows)?, tab.active)));
            match read {
                Ok((opened, active)) if open.tabs.contains(&opened) => {
                    if active {
                        open.active = open.tabs.iter().position(|kept| *kept == opened);
                    }
                    warnings.push("ui.toml: a tab is listed twice, once is kept".to_owned());
                }
                Ok((opened, active)) => {
                    if active {
                        open.active = Some(open.tabs.len());
                    }
                    open.tabs.push(opened);
                }
                Err(why) => warnings.push(format!("ui.toml: a tab is left out: {}", why.trim_end())),
            }
        }
        (open, warnings)
    }

    /// The `[[tabs]]` tables that say these tabs.
    pub(crate) fn written(&self) -> Vec<Written> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(index, opened)| Written {
                shows: opened.into(),
                active: self.active == Some(index),
            })
            .collect()
    }
}
