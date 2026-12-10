//! The items linked to what a tab shows, on top of its page's margin: the item the tab is about
//! first, the items it links, then those a session's turns opened or pushed (offered in a section
//! of their own, each linked or dismissed by the user, never linked by itself) and those linked
//! to the session. Choosing one shows it under the list, which does not move.

use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::agent::{LinkFound, LinkState, SessionKey, SessionLink};
use gargouille_model::{ItemKey, ItemState, SourceIdentity};
use gargouille_ui::{Button, ButtonVariant, IconName, ItemMark, LinkedItem, LinkedItems, tokens::ControlSize};
use gpui_kit::{App, ElementId, Entity, SharedString, Window};

use super::{kind_of, run};
use crate::inbox::item_menu;
use crate::state::{LiveItems, SessionModel};
use crate::text;

/// What opens an item: in the margin, or in its tab.
pub type OpenHandler = Rc<dyn Fn(&ItemKey, &mut Window, &mut App)>;

/// An item the margin lists before a session's links: the tab's own item, one it links.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    /// The item.
    pub key: ItemKey,
    /// How it relates to the tab's item ("fixes"); none for the item itself.
    pub relation: Option<SharedString>,
}

/// What the rows of the margin's list need: how items are named and marked, which one is
/// shown, and what choosing or opening one does.
pub struct Margin<'a> {
    /// The engine: items' references, links and dismissals.
    pub engine: &'a Arc<Engine>,
    /// The items known: their kind, state and title, without reading them.
    pub live: &'a LiveItems,
    /// An item's source, for its mark; an item of no configured source is left out.
    pub source: &'a dyn Fn(&ItemKey) -> Option<SourceIdentity>,
    /// The item shown under the list.
    pub chosen: Option<&'a ItemKey>,
    /// Shows an item under the list.
    pub choose: &'a OpenHandler,
    /// Opens an item in its tab (from its menu).
    pub open: &'a OpenHandler,
}

impl std::fmt::Debug for Margin<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Margin")
            .field("chosen", &self.chosen)
            .finish_non_exhaustive()
    }
}

/// How an item came to the session, in words.
fn found_said(found: LinkFound) -> SharedString {
    text(match found {
        LinkFound::ToolCall => "session.link.tool_call",
        LinkFound::Pushed => "session.link.pushed",
        LinkFound::Opened => "session.link.opened",
        LinkFound::User => "session.link.user",
    })
}

/// Whether an item in `state` is over: it goes under "Merged or closed", folded.
fn over(state: ItemState) -> bool {
    matches!(state, ItemState::Merged | ItemState::Closed | ItemState::Done)
}

impl Margin<'_> {
    /// The row of `key`: its mark, reference and title as known (`otherwise` when its title is
    /// not), and whether it is over.
    fn row(&self, key: &ItemKey, source: SourceIdentity, otherwise: SharedString, cx: &App) -> (LinkedItem, bool) {
        let known = self.live.item(key).map(|item| item.read(cx).clone());
        let (item_type, state, title) = match known {
            Some(item) => (item.item_type, item.state, item.title),
            None => (kind_of(key), ItemState::Unknown, otherwise),
        };
        let id = ElementId::Name(format!("link-{key}").into());
        let row = LinkedItem::new(
            id,
            ItemMark::new(item_type, state, source),
            self.engine.reference(key),
            title,
        );
        (row, over(state))
    }

    /// `row` of `key`: chosen when it is shown, a click shows it; its menu opens it in a tab.
    fn choosable(&self, row: LinkedItem, key: &ItemKey) -> LinkedItem {
        let (choose, chosen) = (Rc::clone(self.choose), key.clone());
        let row = row
            .selected(self.chosen == Some(key))
            .on_click(move |_, window, cx| choose(&chosen, window, cx));
        let Some((group, done)) = self.live.place(key) else {
            return row;
        };
        let (engine, open, menu_key) = (Arc::clone(self.engine), Rc::clone(self.open), key.clone());
        let agent = self.live.agent_sorted();
        row.context_menu(move |_, _| {
            let (open, opened) = (Rc::clone(&open), menu_key.clone());
            item_menu(
                &engine,
                menu_key.clone(),
                Some(group),
                done,
                agent,
                move |window, cx| {
                    open(&opened, window, cx);
                },
            )
        })
    }

    /// The list: `first` (the tab's item, those it links), then `session`'s linked items, those
    /// over folded under them; the items `session`'s turns offered, in a section of their own
    /// above it (each with Link and Dismiss: not links themselves, their buttons are what a
    /// click or a key does).
    pub fn linked_items(
        &self,
        first: &[Listed],
        session: Option<&Entity<SessionModel>>,
        cx: &App,
    ) -> (Option<LinkedItems>, LinkedItems) {
        let mut listed: Vec<&ItemKey> = Vec::new();
        let (mut going, mut done): (Vec<LinkedItem>, Vec<LinkedItem>) = (Vec::new(), Vec::new());
        for item in first {
            let Some(source) = (self.source)(&item.key) else {
                continue;
            };
            if listed.contains(&&item.key) {
                continue;
            }
            listed.push(&item.key);
            let (row, is_over) = self.row(&item.key, source, SharedString::default(), cx);
            let row = match &item.relation {
                Some(relation) => row.relation(relation.clone()),
                None => row,
            };
            if is_over { &mut done } else { &mut going }.push(self.choosable(row, &item.key));
        }
        let mut offered = LinkedItems::new("linked-offered", text("session.link.offered"));
        let mut any_offered = false;
        let model = session.map(|session| session.read(cx));
        let links: &[SessionLink] = model.map_or(&[], |model| model.links());
        for link in links {
            let Some(source) = (self.source)(&link.item) else {
                continue;
            };
            match (link.state, model) {
                // Listed already (the tab's item links it): not offered again.
                (LinkState::Suggested, Some(model)) if !listed.contains(&&link.item) => {
                    any_offered = true;
                    offered = offered.item(self.offered(link, source, model.key()));
                }
                (LinkState::Linked, _) if !listed.contains(&&link.item) => {
                    listed.push(&link.item);
                    let (row, is_over) = self.row(&link.item, source, found_said(link.found), cx);
                    if is_over { &mut done } else { &mut going }.push(self.choosable(row, &link.item));
                }
                _ => {}
            }
        }
        let linked = going.into_iter().fold(
            LinkedItems::new("linked", text("details.linked")).empty(text("details.linked.none")),
            LinkedItems::item,
        );
        let linked = if done.is_empty() {
            linked
        } else {
            linked.done(text("details.linked.done"), done)
        };
        (any_offered.then_some(offered), linked)
    }

    /// An item `session`'s turns offered: Link and Dismiss.
    fn offered(&self, link: &SessionLink, source: SourceIdentity, session: SessionKey) -> LinkedItem {
        let name: SharedString = self.engine.reference(&link.item).into();
        let id = ElementId::Name(format!("link-{}", link.item).into());
        let (to_link, to_dismiss) = (link.item.clone(), link.item.clone());
        let (linking, dismissing) = (Arc::clone(self.engine), Arc::clone(self.engine));
        LinkedItem::new(
            id.clone(),
            ItemMark::new(kind_of(&link.item), ItemState::Unknown, source),
            name.clone(),
            found_said(link.found),
        )
        .relation(text("session.link.suggested"))
        .action(
            Button::icon(
                (id.clone(), "link"),
                IconName::Link,
                rust_i18n::t!("session.link.link", item = name).into_owned(),
            )
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| {
                run(linking.link_item(session, to_link.clone()), window, cx);
            }),
        )
        .action(
            Button::icon(
                (id, "dismiss"),
                IconName::Close,
                rust_i18n::t!("session.link.dismiss", item = name).into_owned(),
            )
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .on_click(move |_, window, cx| {
                run(dismissing.dismiss_link(session, to_dismiss.clone()), window, cx);
            }),
        )
    }
}
