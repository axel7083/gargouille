//! The menu of an item, the same wherever it is named: an inbox row, a view's, a linked item in
//! a margin, a chip or a reference in a text. One place decides its entries, so their labels and
//! order never drift between surfaces.

use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::ItemKey;
use gargouille_model::agent::{LinkState, SessionKey};
use gargouille_ui::{IconName, Menu, MenuItem};
use gpui_kit::{App, ClipboardItem, Entity, Global, SharedString, WeakEntity, Window};

use crate::inbox::{Group, move_to, moves, run};
use crate::shell::Shell;
use crate::state::SessionModel;
use crate::text;

/// The session the user is in (the active tab's), where an item can be linked.
pub struct ActiveSession(WeakEntity<Shell>);

impl std::fmt::Debug for ActiveSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActiveSession").finish_non_exhaustive()
    }
}

impl Global for ActiveSession {}

impl ActiveSession {
    /// Makes the active tab's session known to every item menu: `shell`'s.
    pub fn install(shell: WeakEntity<Shell>, cx: &mut App) {
        cx.set_global(Self(shell));
    }

    /// The session of the active tab and its model, when the tab shows one.
    fn of(cx: &App) -> Option<(SessionKey, Entity<SessionModel>)> {
        let shell = cx.try_global::<Self>()?.0.upgrade()?;
        shell.read(cx).active_conversation()
    }
}

/// What a menu offers about linking an item to the session the user is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Linking {
    /// Not in a session: nothing to link to.
    None,
    /// In a session that does not link the item.
    Link(SessionKey),
    /// In a session that links it.
    Unlink(SessionKey),
}

/// One line of an item's menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// Shows the item in the app.
    Open,
    /// Copies its page's address.
    CopyLink,
    /// Links it to the session the user is in.
    Link(SessionKey),
    /// Unlinks it from that session.
    Unlink(SessionKey),
    /// Moves it to an inbox group.
    MoveTo(Group),
    /// Marks it done, or not done when it is.
    Done,
}

/// The entries of an item's menu, in order: Open, Copy link (when it has a page on the web), Link
/// or Unlink (in a session), then, when the inbox holds it, the moves to the other groups
/// (`place`: its group, and whether it is marked done), and Mark done.
#[must_use]
pub fn entries(has_url: bool, linking: Linking, place: Option<(Group, bool)>) -> Vec<Entry> {
    let mut entries = vec![Entry::Open];
    if has_url {
        entries.push(Entry::CopyLink);
    }
    match linking {
        Linking::None => {}
        Linking::Link(session) => entries.push(Entry::Link(session)),
        Linking::Unlink(session) => entries.push(Entry::Unlink(session)),
    }
    if let Some((group, done)) = place {
        for to in [Group::NeedsMe, Group::Later] {
            if moves(group, to, done) {
                entries.push(Entry::MoveTo(to));
            }
        }
    }
    entries.push(Entry::Done);
    entries
}

/// What can be done with `key`, wherever it is shown. Open does `open`; Copy link copies `url`;
/// Link and Unlink go through the engine for the session the user is in; the moves and Mark done
/// as the inbox's (only for an item it holds: `place`). The result of each shows through the
/// bridge; a failure is told.
pub struct ItemMenu {
    engine: Arc<Engine>,
    key: ItemKey,
    place: Option<(Group, bool)>,
    agent_sorted: bool,
    url: Option<SharedString>,
    open: Opener,
}

impl std::fmt::Debug for ItemMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemMenu")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}

/// What shows the item in the app.
type Opener = Rc<dyn Fn(&mut Window, &mut App)>;

impl ItemMenu {
    /// The menu of `key`; `open` shows it in the app.
    pub fn new(engine: &Arc<Engine>, key: ItemKey, open: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self {
            engine: Arc::clone(engine),
            key,
            place: None,
            agent_sorted: false,
            url: None,
            open: Rc::new(open),
        }
    }

    /// The inbox's group of the item and whether it is marked done: the item is one the inbox
    /// holds (a list's item alone is in none, [#418](https://github.com/axel7083/gargouille/issues/418)).
    #[must_use]
    pub fn place(mut self, place: Option<(Group, bool)>, agent_sorted: bool) -> Self {
        self.place = place;
        self.agent_sorted = agent_sorted;
        self
    }

    /// Its page on the web, when it has one.
    #[must_use]
    pub fn url(mut self, url: Option<SharedString>) -> Self {
        self.url = url;
        self
    }

    /// The menu, as it is now: linking depends on the session the user is in.
    #[must_use]
    pub fn build(self, cx: &App) -> Menu {
        let linking = match ActiveSession::of(cx) {
            None => Linking::None,
            Some((session, model)) => {
                let linked = model
                    .read(cx)
                    .links()
                    .iter()
                    .any(|link| link.item == self.key && link.state == LinkState::Linked);
                if linked {
                    Linking::Unlink(session)
                } else {
                    Linking::Link(session)
                }
            }
        };
        let wanted = entries(self.url.is_some(), linking, self.place);
        let mut menu = Menu::new();
        let mut inbox = false;
        for entry in wanted {
            // A line between the item's own actions and the inbox's.
            if matches!(entry, Entry::MoveTo(_) | Entry::Done) && !inbox {
                menu = menu.separator();
                inbox = true;
            }
            menu = menu.item(self.line(entry));
        }
        menu
    }

    fn line(&self, entry: Entry) -> MenuItem {
        let (engine, key) = (Arc::clone(&self.engine), self.key.clone());
        match entry {
            Entry::Open => {
                let open = Rc::clone(&self.open);
                MenuItem::new(text("inbox.open"))
                    .icon(IconName::PanelRight)
                    .on_click(move |_, window, cx| open(window, cx))
            }
            Entry::CopyLink => {
                let url = self.url.clone().unwrap_or_default();
                MenuItem::new(text("item.copy_link"))
                    .icon(IconName::Copy)
                    .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(url.to_string())))
            }
            Entry::Link(session) => MenuItem::new(text("item.link_to_session"))
                .icon(IconName::Link)
                .on_click(move |_, window, cx| run(engine.link_item(session, key.clone()), window, cx)),
            Entry::Unlink(session) => MenuItem::new(text("item.unlink_from_session"))
                .icon(IconName::Link)
                .on_click(move |_, window, cx| run(engine.dismiss_link(session, key.clone()), window, cx)),
            Entry::MoveTo(to) => {
                let done = self.place.is_some_and(|(_, done)| done);
                MenuItem::new(to.move_label(self.agent_sorted))
                    .icon(if to == Group::NeedsMe {
                        IconName::Bell
                    } else {
                        IconName::Clock
                    })
                    .on_click(move |_, window, cx| run(move_to(&engine, key.clone(), to, done), window, cx))
            }
            Entry::Done => {
                let done = self.place.is_some_and(|(_, done)| done);
                MenuItem::new(text(if done { "inbox.not_done" } else { "inbox.done" }))
                    .icon(IconName::Check)
                    .on_click(move |_, window, cx| {
                        run(move_to(&engine, key.clone(), Group::Done, done), window, cx);
                    })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: SessionKey = SessionKey(7);

    #[test]
    fn an_item_held_by_no_inbox_nor_session_can_only_be_opened_and_marked_done() {
        assert_eq!(entries(false, Linking::None, None), [Entry::Open, Entry::Done]);
    }

    #[test]
    fn copy_link_needs_a_page_on_the_web() {
        assert_eq!(entries(true, Linking::None, None)[1], Entry::CopyLink);
        assert!(!entries(false, Linking::None, None).contains(&Entry::CopyLink));
    }

    #[test]
    fn in_a_session_an_item_is_linked_or_unlinked() {
        assert!(entries(false, Linking::Link(HERE), None).contains(&Entry::Link(HERE)));
        let unlinked = entries(false, Linking::Unlink(HERE), None);
        assert!(unlinked.contains(&Entry::Unlink(HERE)));
        assert!(!unlinked.contains(&Entry::Link(HERE)));
    }

    #[test]
    fn the_inbox_moves_come_after_linking_and_only_to_other_groups() {
        assert_eq!(
            entries(true, Linking::Link(HERE), Some((Group::NeedsMe, false))),
            [
                Entry::Open,
                Entry::CopyLink,
                Entry::Link(HERE),
                Entry::MoveTo(Group::Later),
                Entry::Done
            ]
        );
    }
}
