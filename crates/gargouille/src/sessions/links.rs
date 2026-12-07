//! The items linked to a session, in the details panel: those its turns opened or pushed,
//! offered first, each linked or dismissed by the user (never linked by itself); then those
//! linked, each opening in its tab.

use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::agent::{LinkFound, LinkState, SessionLink};
use gargouille_model::{ItemKey, ItemState, SourceIdentity};
use gargouille_ui::{Button, ButtonVariant, IconName, ItemMark, LinkedItem, LinkedItems, tokens::ControlSize};
use gpui_kit::{App, ElementId, Entity, SharedString, Window};

use super::{kind_of, run};
use crate::state::{SessionModel, reference};
use crate::text;

/// What opens an item in its tab.
pub type OpenHandler = Rc<dyn Fn(&ItemKey, &mut Window, &mut App)>;

/// How an item came to the session, in words.
fn found_said(found: LinkFound) -> SharedString {
    text(match found {
        LinkFound::ToolCall => "session.link.tool_call",
        LinkFound::Pushed => "session.link.pushed",
        LinkFound::Opened => "session.link.opened",
        LinkFound::User => "session.link.user",
    })
}

/// The items of `model`'s session: those offered (each with Link and Dismiss), in a section of
/// their own above those linked (each opening in its tab: `open`); an item's mark from its
/// source (`source`). The offered ones are not links themselves: their buttons are what a click
/// or a key does.
pub fn linked_items(
    engine: &Arc<Engine>,
    model: &Entity<SessionModel>,
    source: impl Fn(&ItemKey) -> Option<SourceIdentity>,
    open: &OpenHandler,
    cx: &App,
) -> (Option<LinkedItems>, LinkedItems) {
    let model = model.read(cx);
    let session = model.key();
    let links = model.links();
    let row = |link: &SessionLink, source: SourceIdentity| {
        let name = reference(&link.item);
        let id = ElementId::Name(format!("link-{}", link.item).into());
        let row = LinkedItem::new(
            id.clone(),
            ItemMark::new(kind_of(&link.item), ItemState::Unknown, source),
            name.clone(),
            found_said(link.found),
        );
        (row, id, name)
    };
    let mut offered = LinkedItems::new("linked-offered", text("session.link.offered"));
    let mut any_offered = false;
    let mut linked = LinkedItems::new("linked", text("details.linked")).empty(text("details.linked.none"));
    for link in links {
        let Some(source) = source(&link.item) else {
            continue;
        };
        match link.state {
            LinkState::Suggested => {
                let (row, id, name) = row(link, source);
                let (to_link, to_dismiss) = (link.item.clone(), link.item.clone());
                let (linking, dismissing) = (Arc::clone(engine), Arc::clone(engine));
                any_offered = true;
                offered = offered.item(
                    row.relation(text("session.link.suggested"))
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
                        ),
                );
            }
            LinkState::Linked => {
                let (row, _, _) = row(link, source);
                let (item, open) = (link.item.clone(), Rc::clone(open));
                linked = linked.item(row.on_click(move |_, window, cx| open(&item, window, cx)));
            }
            LinkState::Dismissed => {}
        }
    }
    (any_offered.then_some(offered), linked)
}
