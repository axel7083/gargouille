//! Where a conversation starts, before its first message, wherever it is: an item's tab (the item
//! and those it links) or a session started with several items chosen together. One
//! [`ConversationStart`] around the composer, the items the agent will read above it as
//! [`ContextChip`]s (each with its mark, each removable), said "`<agent>` reads".

use gargouille_model::ItemKey;
use gargouille_ui::{Composer, ContextChip, ConversationStart};
use gpui_kit::{App, ClickEvent, ElementId, SharedString, Window};

use crate::state::Bridge;
use crate::text;

/// What the agent reads where a conversation starts: `items`, by `agent` (not known yet:
/// `None`), each chip `{chips}-{item}`.
pub(crate) struct Reads<'a> {
    pub(crate) agent: Option<&'a str>,
    pub(crate) items: &'a [ItemKey],
    pub(crate) chips: &'static str,
}

/// The start `id` around `composer`, named `label`: what the agent reads above it (`reads`),
/// "`agent` reads" before them ("The agent reads" while it is not known), each chip removed as
/// `remove` says for its item.
pub(crate) fn conversation_start<R>(
    id: &'static str,
    label: impl Into<SharedString>,
    composer: Composer,
    Reads { agent, items, chips }: Reads<'_>,
    bridge: &Bridge,
    remove: impl Fn(ItemKey) -> R,
    cx: &App,
) -> ConversationStart
where
    R: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let reads: SharedString = match agent {
        Some(agent) => rust_i18n::t!("start.reads", agent = agent).into_owned().into(),
        None => text("start.reads_unknown"),
    };
    let engine = bridge.engine();
    items.iter().fold(
        ConversationStart::new(id, label, composer).context_label(reads),
        |start, key| {
            let reference = engine.reference(key);
            start.context(
                ContextChip::new(ElementId::Name(format!("{chips}-{key}").into()), reference.clone())
                    .leading(crate::item::mark_of(bridge, key, cx))
                    .on_remove(
                        rust_i18n::t!("start.leave_out", item = reference).into_owned(),
                        remove(key.clone()),
                    ),
            )
        },
    )
}

/// The name of a session's start about `items`, chosen together: about the one item, about how
/// many, or a plain message to the agent once none is left.
pub(crate) fn items_label(bridge: &Bridge, items: &[ItemKey]) -> SharedString {
    match items {
        [] => text("start.composer"),
        [item] => rust_i18n::t!("start.label", item = bridge.engine().reference(item))
            .into_owned()
            .into(),
        _ => rust_i18n::t!("start.label_items", count = items.len())
            .into_owned()
            .into(),
    }
}
