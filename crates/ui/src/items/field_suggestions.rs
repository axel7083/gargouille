//! What the fields that offer suggestions share (the composer, the comment editor): references
//! typed in full become items, and the list hangs from its trigger in the field.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gargouille_model::{Container, ItemKey};
use gpui_kit::component::input::{InlineToken, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Div, ElementId, Entity, FocusHandle, Pixels, Point, Window, canvas, div, point, size,
};

use super::ItemMark;
use crate::forms::typeahead::Typeahead;
use crate::{Popover, PopoverSide, Suggestion, live};

/// The token of `key`, written `text`.
pub(super) fn token(key: &ItemKey, text: &str) -> InlineToken {
    InlineToken::new(key.to_string(), text.to_owned())
}

/// Turns the references the user has finished typing in `input` into items; with `ended`, the
/// text is finished (sent), so a reference at its very end is too.
///
/// Marks them over the text without editing it: the caret stays where the user is typing (after
/// what was just pasted), and undo takes back what they typed, not the items.
pub(super) fn tokenize_references(input: &Entity<TextareaState>, home: Option<&Container>, ended: bool, cx: &mut App) {
    let content = input.read(cx).content();
    let text = content.text().clone();
    let tokens = content.tokens().iter().map(|span| span.range()).collect::<Vec<_>>();
    let references = finished(&text, live::find_references(&text, home, cx), &tokens, ended);
    if references.is_empty() {
        return;
    }
    let content = references.iter().fold(content, |content, (range, key)| {
        let token = token(key, &text[range.clone()]);
        content.clone().with_token(range.clone(), token).unwrap_or(content)
    });
    input.update(cx, |input, cx| {
        let selections = input.selections();
        let outside = selections
            .iter()
            .map(|(selection, reversed)| (outside(selection, &references), *reversed))
            .collect::<Vec<_>>();
        // An item is one unit: no selection may cut through it.
        if outside != selections {
            input.set_selections(outside, cx);
        }
        // Refused while an input method composes: the edit that ends it comes here again.
        let _ = input.set_tokens(content, cx);
    });
}

/// `selection` without its ends inside a reference: a caret goes after it, a selection takes all
/// of it.
fn outside(selection: &Range<usize>, references: &[(Range<usize>, ItemKey)]) -> Range<usize> {
    let around = |at: usize| {
        references
            .iter()
            .map(|(range, _)| range)
            .find(|range| range.start < at && at < range.end)
    };
    let end = around(selection.end).map_or(selection.end, |range| range.end);
    if selection.is_empty() {
        return end..end;
    }
    around(selection.start).map_or(selection.start, |range| range.start)..end
}

/// The references of `found` the user has finished typing (a space follows, or the text ends
/// when it is `ended`) and that are not already items.
pub(super) fn finished(
    text: &str,
    found: Vec<(Range<usize>, ItemKey)>,
    tokens: &[Range<usize>],
    ended: bool,
) -> Vec<(Range<usize>, ItemKey)> {
    found
        .into_iter()
        .filter(|(range, _)| {
            let after = &text[range.end..];
            after.starts_with(char::is_whitespace) || (ended && after.is_empty())
        })
        .filter(|(range, _)| {
            tokens
                .iter()
                .all(|token| token.end <= range.start || range.end <= token.start)
        })
        .collect()
}

/// Where a list of suggestions hangs: at its trigger in the field, inside the field's room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Hang {
    /// Where the trigger is drawn, from the start of the field's text.
    at: Point<Pixels>,
    /// The room the list stays in, in the window: as wide as the field's island, as tall as the
    /// window.
    room: Bounds<Pixels>,
}

/// Where the island a field is in (the composer, the comment editor) was drawn last, in the
/// window: its list of suggestions stays over it.
pub(super) type Room = Rc<Cell<Option<Bounds<Pixels>>>>;

/// The [`Room`] of the island `id`, kept across frames.
pub(super) fn room(id: &ElementId, window: &mut Window, cx: &mut App) -> Room {
    window
        .use_keyed_state((id.clone(), "room"), cx, |_, _| Room::default())
        .read(cx)
        .clone()
}

/// Measures `room` as it is drawn: a child, over all of its island (which is `relative`).
pub(super) fn measure(room: Room) -> impl IntoElement {
    canvas(move |bounds, _, _| room.set(Some(bounds)), |_, (), _, _| {})
        .absolute()
        .inset_0()
}

/// Where `typeahead`'s trigger is drawn in `input`, and the room its list stays in: the island
/// `room` measured, else the field. The list hangs from the trigger. `None` while the field was
/// never laid out.
pub(super) fn trigger_at(input: &TextareaState, typeahead: &Typeahead, room: &Room, window: &Window) -> Option<Hang> {
    let trigger = typeahead.range.start;
    input
        .range_to_bounds(&(trigger..trigger + 1))
        .zip(input.text_bounds())
        .map(|(trigger, field)| {
            let island = room.get().unwrap_or(field);
            Hang {
                at: trigger.origin - field.origin,
                room: Bounds::new(
                    point(island.left(), Pixels::ZERO),
                    size(island.size.width, window.viewport_size().height),
                ),
            }
        })
}

/// `list` in a [`Popover`] anchored at the `trigger`: it opens above it, over what is above the
/// field, no wider than the field's island and kept over it; the field keeps the focus; a click outside
/// calls `dismiss`.
pub(super) fn anchored_list(
    id: ElementId,
    trigger: Option<Hang>,
    focus: &FocusHandle,
    list: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    dismiss: impl Fn(&mut Window, &mut App) + 'static,
) -> Div {
    // A mark of no size at the trigger.
    let at = trigger.map_or_else(Point::default, |trigger| trigger.at);
    div().absolute().left(at.x).top(at.y).w_0().child(
        Popover::anchored(id, list)
            .open(true)
            .side(PopoverSide::Above)
            .when_some(trigger, |popover, trigger| popover.within(trigger.room))
            .keep_focus(focus)
            .on_dismiss(dismiss),
    )
}

/// `key` as a suggestion: its mark, reference and title. An item gone from the directory stays,
/// as its key, so the list keeps the places a pick is read from.
pub(super) fn item_suggestion(key: &ItemKey, cx: &mut App) -> Suggestion {
    match live::snapshot(key, cx) {
        Some(item) => Suggestion::new(item.reference.clone())
            .detail(item.title.clone())
            .label(item.summary())
            .leading(ItemMark::new(item.item_type, item.state, item.source).beside()),
        None => Suggestion::new(key.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_is_finished_once_a_space_follows_and_not_an_item_yet() {
        let key: ItemKey = "github:github.com/acme/widget#7".parse().unwrap();
        let text = "see #7 and #7";
        let found = vec![(4..6, key.clone()), (11..13, key.clone())];
        assert_eq!(finished(text, found.clone(), &[], false), vec![(4..6, key.clone())]);
        let typed = [4..6, 11..11];
        assert_eq!(finished(text, found, &typed, false), vec![]);
    }

    #[test]
    fn a_selection_never_cuts_a_reference() {
        let key: ItemKey = "github:github.com/acme/widget#7".parse().unwrap();
        let references = [(4..6, key)];
        assert_eq!(outside(&(5..5), &references), 6..6, "a caret goes after it");
        assert_eq!(outside(&(5..9), &references), 4..9);
        assert_eq!(outside(&(0..5), &references), 0..6);
        for beside in [4..4, 6..6, 0..4, 6..9] {
            assert_eq!(outside(&beside, &references), beside);
        }
    }

    #[test]
    fn a_reference_ending_a_sent_text_is_finished() {
        let key: ItemKey = "github:github.com/acme/widget#7".parse().unwrap();
        let found = vec![(4..6, key.clone())];
        assert_eq!(finished("see #7", found.clone(), &[], false), vec![]);
        assert_eq!(finished("see #7", found, &[], true), vec![(4..6, key)]);
    }
}
