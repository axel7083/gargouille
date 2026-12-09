//! The tray icon's menu (#100), as the round 7 mockup has it: what needs the user, each item with
//! its own submenu, the agents working, pausing notifications, syncing now, opening and quitting.
//! A native menu: `gargouille-platform` draws it with the system's own (`NSMenu`, `DBusMenu`, the
//! Windows notification area's).

use std::collections::HashMap;

use gargouille_engine::Engine;
use gargouille_model::agent::{SessionKey, SessionState, SessionStatus};
use gargouille_model::{Care, ItemKey};
use gargouille_platform::tray::{TrayEntry, TrayMenu};
use gpui_kit::{App, SharedString};

use crate::state::{Bridge, Row};
use crate::text;

/// How many items the "Needs you" submenu lists; the inbox has the rest.
const ITEMS_LISTED: usize = 10;
/// How long an item's line may be, its reference included.
const LINE: usize = 48;

/// What an entry of the tray's menu does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    /// Opens the window, or brings it forward.
    Open,
    /// Opens the window on the inbox.
    Inbox,
    /// Reads the sources now.
    Sync,
    /// Quits, asking first while agents work.
    Quit,
    /// Tells nothing that can wait for `minutes` (what the agents ask still shows).
    Pause(u64),
    /// Tells again.
    Resume,
    /// Opens the item's tab.
    OpenItem(ItemKey),
    /// Marks the item done.
    Done(ItemKey),
    /// Moves the item to Later.
    Later(ItemKey),
    /// Opens the item's page in the browser.
    Browser(SharedString),
    /// Opens the session's tab.
    Session(SessionKey),
}

/// The entries being built, and what each id does.
#[derive(Default)]
struct Actions(HashMap<String, TrayAction>);

impl Actions {
    /// An entry saying `label` that does `does`.
    fn entry(&mut self, id: String, label: impl Into<String>, does: TrayAction) -> TrayEntry {
        self.0.insert(id.clone(), does);
        TrayEntry::Action { id, text: label.into() }
    }
}

/// The tray's menu for what runs now, and what each of its ids does.
#[must_use]
pub fn menu(bridge: &Bridge, engine: &Engine, paused: bool, cx: &App) -> (TrayMenu, HashMap<String, TrayAction>) {
    let mut actions = Actions::default();
    let needs: Vec<&Row> = bridge
        .inbox()
        .read(cx)
        .rows()
        .iter()
        .filter(|row| row.care == Care::NeedsMe && !row.done)
        .collect();
    let working: Vec<_> = bridge
        .sessions()
        .read(cx)
        .rows()
        .iter()
        .filter(|row| {
            row.status == SessionStatus::Open
                && matches!(row.state, Some(SessionState::Running | SessionState::RequiresAction))
        })
        .collect();
    let needs_you = needs.len() + bridge.asking();

    let mut entries = vec![
        TrayEntry::Header(header(needs_you, working.len(), paused)),
        TrayEntry::Submenu {
            text: counted("tray.needs_you", needs.len()),
            entries: needs_entries(&needs, engine, &mut actions),
        },
    ];
    if !working.is_empty() {
        entries.push(TrayEntry::Submenu {
            text: counted("tray.agents", working.len()),
            entries: working
                .iter()
                .map(|row| {
                    actions.entry(
                        format!("session-{}", row.key.0),
                        row.title.clone(),
                        TrayAction::Session(row.key),
                    )
                })
                .collect(),
        });
    }
    entries.push(TrayEntry::Separator);
    entries.push(if paused {
        actions.entry("resume".to_owned(), text("tray.resume"), TrayAction::Resume)
    } else {
        TrayEntry::Submenu {
            text: text("tray.pause").to_string(),
            entries: vec![
                actions.entry("pause-60".to_owned(), text("tray.pause.hour"), TrayAction::Pause(60)),
                actions.entry("pause-480".to_owned(), text("tray.pause.hours"), TrayAction::Pause(480)),
            ],
        }
    });
    entries.push(actions.entry("sync".to_owned(), text("tray.sync"), TrayAction::Sync));
    entries.push(TrayEntry::Separator);
    entries.push(actions.entry("open".to_owned(), text("tray.open"), TrayAction::Open));
    entries.push(actions.entry("quit".to_owned(), text("tray.quit"), TrayAction::Quit));
    (
        TrayMenu {
            entries,
            tooltip: tooltip(bridge, needs_you, cx),
            needs_you: needs_you > 0,
        },
        actions.0,
    )
}

/// "Needs you": each item with its own submenu, then the inbox.
fn needs_entries(needs: &[&Row], engine: &Engine, actions: &mut Actions) -> Vec<TrayEntry> {
    let mut items: Vec<TrayEntry> = needs
        .iter()
        .take(ITEMS_LISTED)
        .enumerate()
        .map(|(index, row)| {
            let mut entries = vec![
                actions.entry(
                    format!("item-{index}-open"),
                    text("tray.item.open"),
                    TrayAction::OpenItem(row.key.clone()),
                ),
                actions.entry(
                    format!("item-{index}-done"),
                    text("tray.item.done"),
                    TrayAction::Done(row.key.clone()),
                ),
                actions.entry(
                    format!("item-{index}-later"),
                    text("tray.item.later"),
                    TrayAction::Later(row.key.clone()),
                ),
            ];
            if let Some(url) = &row.url {
                entries.push(TrayEntry::Separator);
                entries.push(actions.entry(
                    format!("item-{index}-browser"),
                    text("tray.item.browser"),
                    TrayAction::Browser(url.clone()),
                ));
            }
            TrayEntry::Submenu {
                text: line(&engine.reference(&row.key), &row.title),
                entries,
            }
        })
        .collect();
    if !items.is_empty() {
        items.push(TrayEntry::Separator);
    }
    items.push(actions.entry("inbox".to_owned(), text("tray.inbox"), TrayAction::Inbox));
    items
}

/// What hovering the icon says: the app, what needs the user, whether it is offline.
fn tooltip(bridge: &Bridge, needs_you: usize, cx: &App) -> String {
    let offline = bridge
        .status()
        .read(cx)
        .get()
        .connections
        .values()
        .any(|connection| connection.offline_since.is_some());
    let mut tooltip = text("app.name").to_string();
    if needs_you > 0 {
        tooltip = rust_i18n::t!("tray.tooltip", name = tooltip, what = needs_part(needs_you)).into_owned();
    }
    if offline {
        tooltip = rust_i18n::t!("tray.tooltip", name = tooltip, what = text("tray.offline")).into_owned();
    }
    tooltip
}

/// The menu's first line: what needs the user, what works, whether notifications are paused.
fn header(needs_you: usize, working: usize, paused: bool) -> String {
    let mut parts = vec![needs_part(needs_you)];
    if working > 0 {
        parts.push(if working == 1 {
            text("tray.working.one").to_string()
        } else {
            rust_i18n::t!("tray.working.other", count = working).into_owned()
        });
    }
    if paused {
        parts.push(text("tray.paused").to_string());
    }
    parts.join(" · ")
}

fn needs_part(count: usize) -> String {
    match count {
        0 => text("tray.needs.none").to_string(),
        1 => text("tray.needs.one").to_string(),
        _ => rust_i18n::t!("tray.needs.other", count = count).into_owned(),
    }
}

/// `label (count)`, without the count when there is nothing.
fn counted(label: &str, count: usize) -> String {
    if count == 0 {
        text(label).to_string()
    } else {
        rust_i18n::t!("tray.counted", label = text(label), count = count).into_owned()
    }
}

/// An item's line: its reference, then its title, cut to fit a menu.
fn line(reference: &str, title: &str) -> String {
    let whole = format!("{reference}  {title}");
    if whole.chars().count() <= LINE {
        return whole;
    }
    let cut: String = whole.chars().take(LINE - 1).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_is_cut_and_says_so() {
        assert_eq!(line("acme/widget#4", "Change 4"), "acme/widget#4  Change 4");
        let long = line(
            "tokio-rs/tokio#8870",
            "rt: handle panicking LocalSet waker in wake_by_val",
        );
        assert_eq!(long.chars().count(), LINE);
        assert!(long.ends_with('…'), "{long}");
    }
}
