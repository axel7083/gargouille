//! Where a conversation starts, before its first message, wherever it is: an item's tab (the item
//! and those it links) or a session started with several items chosen together. One
//! [`ConversationStart`] around the composer, the items the agent will read attached to the
//! composer as [`ContextChip`]s (each with its mark, each removable). The composer folds them
//! past two lines behind a "+N more", so 30 items take no more room than a few; nothing is listed
//! above it.

use std::rc::Rc;

use gargouille_model::ItemKey;
use gargouille_ui::{ChipFoldLabels, Composer, ContextChip, ConversationStart};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, SharedString, Window};
use gpui_kit::{Div, Stateful, div};

use crate::state::Bridge;
use crate::text;

/// What the agent reads where a conversation starts: `items`, each chip `{chips}-{item}`.
pub(crate) struct Reads<'a> {
    pub(crate) items: &'a [ItemKey],
    pub(crate) chips: &'static str,
}

/// The start `id` around `composer`, named `label`: what the agent reads (`reads`) attached to
/// the composer, each chip removed as `remove` says for its item.
pub(crate) fn conversation_start<R>(
    id: &'static str,
    label: impl Into<SharedString>,
    composer: Composer,
    Reads { items, chips }: Reads<'_>,
    bridge: &Bridge,
    remove: impl Fn(ItemKey) -> R,
    cx: &App,
) -> ConversationStart
where
    R: Fn(&ClickEvent, &mut Window, &mut App) + 'static,
{
    let engine = bridge.engine();
    let chips = items.iter().map(|key| {
        let reference = engine.reference(key);
        ContextChip::new(ElementId::Name(format!("{chips}-{key}").into()), reference.clone())
            .leading(crate::item::mark_of(bridge, key, cx))
            .on_remove(
                rust_i18n::t!("start.leave_out", item = reference).into_owned(),
                remove(key.clone()),
            )
    });
    let composer = composer.attachments(fold_labels(), chips);
    ConversationStart::new(id, label, composer)
}

/// The words of the composer's folded chips.
pub(crate) fn fold_labels() -> ChipFoldLabels {
    ChipFoldLabels {
        more: Rc::new(|hidden| rust_i18n::t!("start.more", count = hidden).into_owned().into()),
        fewer: text("start.fewer"),
    }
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

/// The column `id` a conversation's `start` fills, scrolled when the window is too short for it:
/// a session's on its start, a draft's.
pub(crate) fn start_column(id: &'static str, start: ConversationStart) -> Stateful<Div> {
    div()
        .id(id)
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .child(start.h_auto().flex_grow(1.).flex_shrink_0())
}
