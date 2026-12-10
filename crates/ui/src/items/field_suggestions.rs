//! What the fields that offer suggestions share (the composer, the comment editor): references
//! typed in full become items, and the list hangs from its trigger in the field.

use std::ops::Range;

use gargouille_model::ItemKey;
use gpui_kit::component::input::{InlineToken, TextareaState};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Bounds, Div, ElementId, Entity, FocusHandle, Pixels, Point, Window, div, point, size};

use super::ItemMark;
use crate::forms::typeahead::Typeahead;
use crate::tokens::Space;
use crate::{Popover, PopoverSide, Suggestion, live};

/// The token of `key`, written `text`.
pub(super) fn token(key: &ItemKey, text: &str) -> InlineToken {
    InlineToken::new(key.to_string(), text.to_owned())
}

/// Turns the references the user has finished typing in `input` into items.
pub(super) fn tokenize_references(
    input: &Entity<TextareaState>,
    home: Option<&ItemKey>,
    window: &mut Window,
    cx: &mut App,
) {
    let (text, tokens) = {
        let input = input.read(cx);
        let tokens = input.tokens().iter().map(|span| span.range()).collect::<Vec<_>>();
        (input.value(), tokens)
    };
    let found = live::find_references(&text, home, cx);
    // From the end, so the ranges before stay where they are.
    for (range, key) in finished(&text, found, &tokens).into_iter().rev() {
        let token = token(&key, &text[range.clone()]);
        input.update(cx, |input, cx| {
            let _ = input.replace_range_with_token(range, token, window, cx);
        });
    }
}

/// The references of `found` the user has finished typing (a space follows) and that are not
/// already items.
pub(super) fn finished(
    text: &str,
    found: Vec<(Range<usize>, ItemKey)>,
    tokens: &[Range<usize>],
) -> Vec<(Range<usize>, ItemKey)> {
    found
        .into_iter()
        .filter(|(range, _)| text[range.end..].starts_with(char::is_whitespace))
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
    /// The room the list stays in, in the window: as wide as the field and its padding, as tall
    /// as the window.
    room: Bounds<Pixels>,
}

/// Where `typeahead`'s trigger is drawn in `input`, and the room its list stays in: the list
/// hangs from it. `None` while the field was never laid out.
pub(super) fn trigger_at(input: &TextareaState, typeahead: &Typeahead, window: &Window) -> Option<Hang> {
    let trigger = typeahead.range.start;
    input
        .range_to_bounds(&(trigger..trigger + 1))
        .zip(input.text_bounds())
        .map(|(trigger, field)| {
            // The field's text and the padding around it, where the list's rows line up with it.
            let padding = Space::Md.rems().to_pixels(window.rem_size());
            Hang {
                at: trigger.origin - field.origin,
                room: Bounds::new(
                    point(field.left() - padding, Pixels::ZERO),
                    size(field.size.width + padding * 2., window.viewport_size().height),
                ),
            }
        })
}

/// `list` in a [`Popover`] anchored at the `trigger`: it opens above it, over what is above the
/// field, no wider than the field and kept over it; the field keeps the focus; a click outside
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
        assert_eq!(finished(text, found.clone(), &[]), vec![(4..6, key.clone())]);
        let typed = [4..6, 11..11];
        assert_eq!(finished(text, found, &typed), vec![]);
    }
}
