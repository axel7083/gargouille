//! What pages the settings have: the sections, and under them one page per connection and per
//! agent; and the rows that show them in a tree.

use gargouille_ui::TreeRow;
use gpui_kit::{App, SharedString};

use super::{Settings, host};
use crate::text;

/// A section of the settings.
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
    /// Every section, in the tree's order.
    pub const ALL: [Self; 5] = [
        Self::Connections,
        Self::Providers,
        Self::Agents,
        Self::Appearance,
        Self::Notifications,
    ];

    /// Its id, in element ids and in the tree.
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

    /// What it is called, in the tree and at the top of its page.
    fn name(self) -> SharedString {
        text(match self {
            Self::Connections => "settings.section.connections",
            Self::Providers => "settings.section.providers",
            Self::Agents => "settings.section.agents",
            Self::Appearance => "settings.section.appearance",
            Self::Notifications => "settings.section.notifications",
        })
    }
}

/// A page of the settings: a section, one connection or one agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsPage {
    /// A section's page.
    Section(Section),
    /// The connection with this id: its account and feeds.
    Connection(String),
    /// The agent with this id: how it reaches its model, what it supports.
    Agent(String),
}

/// Before a connection's id in its row's.
const CONNECTION: &str = "connection/";
/// Before an agent's id in its row's.
const AGENT: &str = "agent/";

impl SettingsPage {
    /// The section it belongs to.
    #[must_use]
    pub fn section(&self) -> Section {
        match self {
            Self::Section(section) => *section,
            Self::Connection(_) => Section::Connections,
            Self::Agent(_) => Section::Agents,
        }
    }

    /// The id of its row in the tree.
    #[must_use]
    pub fn row(&self) -> SharedString {
        match self {
            Self::Section(section) => section.id().into(),
            Self::Connection(id) => format!("{CONNECTION}{id}").into(),
            Self::Agent(id) => format!("{AGENT}{id}").into(),
        }
    }

    /// The page whose row is `row`; none for a row of something else.
    #[must_use]
    pub fn of_row(row: &str) -> Option<Self> {
        if let Some(id) = row.strip_prefix(CONNECTION) {
            return Some(Self::Connection(id.to_owned()));
        }
        if let Some(id) = row.strip_prefix(AGENT) {
            return Some(Self::Agent(id.to_owned()));
        }
        Section::ALL
            .into_iter()
            .find(|section| section.id() == row)
            .map(Self::Section)
    }
}

impl Settings {
    /// The name of `page`: the section's, the connection's host, or the agent's.
    #[must_use]
    pub fn page_name(&self, page: &SettingsPage, cx: &App) -> SharedString {
        match page {
            SettingsPage::Section(section) => section.name(),
            SettingsPage::Agent(id) => self
                .agents
                .read(cx)
                .get(id)
                .map_or_else(|| id.clone(), |agent| agent.name.clone())
                .into(),
            SettingsPage::Connection(id) => self
                .connection(id)
                .map_or_else(|| id.clone(), |connection| host(&connection.url))
                .into(),
        }
    }

    /// Whether `page` is of a connection no longer in `sources.toml`, or of an agent no longer
    /// configured; a file that cannot be read does not say.
    pub(super) fn gone(&self, page: &SettingsPage, cx: &App) -> bool {
        let agents = self.agents.read(cx);
        match page {
            SettingsPage::Section(_) => false,
            SettingsPage::Connection(id) => self.sources.is_ok() && self.connection(id).is_none(),
            SettingsPage::Agent(id) => agents.unreadable().is_none() && agents.get(id).is_none(),
        }
    }

    /// The rows of the tree: each section, with its connections or its agents under it. A
    /// connection that fails is marked, an agent not installed is quiet.
    pub(super) fn rows(&self, cx: &App) -> Vec<TreeRow> {
        let row = |page: &SettingsPage| TreeRow::new(page.row(), self.page_name(page, cx));
        Section::ALL
            .into_iter()
            .map(|section| {
                let children: Vec<TreeRow> = match section {
                    Section::Connections => self
                        .connections()
                        .iter()
                        .map(|connection| {
                            let row = row(&SettingsPage::Connection(connection.id.clone()));
                            match self.problem(&connection.id, cx) {
                                Some(problem) => row.mark(problem),
                                None => row,
                            }
                        })
                        .collect(),
                    Section::Agents => {
                        let agents = self.agents.read(cx);
                        agents
                            .all()
                            .iter()
                            .map(|agent| {
                                let row = row(&SettingsPage::Agent(agent.id.clone()));
                                if agents.installed(&agent.id) {
                                    row
                                } else {
                                    row.quiet(text("settings.agent.not_installed"))
                                }
                            })
                            .collect()
                    }
                    Section::Providers | Section::Appearance | Section::Notifications => Vec::new(),
                };
                row(&SettingsPage::Section(section)).children(children)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_found_again_by_its_row() {
        let pages = Section::ALL.into_iter().map(SettingsPage::Section).chain([
            // An id is the user's: it may be a section's, or hold a separator.
            SettingsPage::Connection("agents".into()),
            SettingsPage::Connection("work/agent/1".into()),
            SettingsPage::Agent("connections".into()),
        ]);
        for page in pages {
            assert_eq!(SettingsPage::of_row(&page.row()), Some(page));
        }
        assert_eq!(SettingsPage::of_row("nowhere"), None);
    }
}
