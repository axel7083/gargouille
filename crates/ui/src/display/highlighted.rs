//! A text with the parts a search matched marked in it.

use std::ops::Range;

use gpui_kit::{FontWeight, HighlightStyle, Hsla, SharedString, StyledText};

/// `text` on one line, as a row draws it, with `matches` where they are then: over several lines
/// (a description, a comment), each run of spaces and line breaks is one space.
fn one_line(text: SharedString, matches: Vec<Range<usize>>) -> (SharedString, Vec<Range<usize>>) {
    if !text.contains(['\n', '\r']) {
        return (text, matches);
    }
    let mut line = String::with_capacity(text.len());
    // Where each byte of `text` is in `line`, and its end.
    let mut places = Vec::with_capacity(text.len() + 1);
    for letter in text.chars() {
        places.extend(std::iter::repeat_n(line.len(), letter.len_utf8()));
        if !letter.is_whitespace() {
            line.push(letter);
        } else if !line.ends_with(' ') {
            line.push(' ');
        }
    }
    places.push(line.len());
    // One of only spaces that became none is no longer there to mark.
    let matches = matches
        .into_iter()
        .map(|range| places[range.start]..places[range.end])
        .filter(|range| !range.is_empty())
        .collect();
    (line.into(), matches)
}

/// `matches` as they can be drawn in `text`: in order, those that touch as one, those that are not
/// a part of it left out.
fn drawable(text: &str, matches: &[Range<usize>]) -> Vec<Range<usize>> {
    let mut parts: Vec<_> = matches
        .iter()
        .filter(|part| !part.is_empty() && text.get((*part).clone()).is_some())
        .cloned()
        .collect();
    parts.sort_by_key(|part| part.start);
    parts.dedup_by(|next, part| {
        let touches = next.start <= part.end;
        if touches {
            part.end = part.end.max(next.end);
        }
        touches
    });
    parts
}

/// `text` on one line, with `matches` (byte ranges of it) in `color` and bold.
pub(crate) fn highlighted(text: SharedString, matches: &[Range<usize>], color: Hsla) -> StyledText {
    let style = HighlightStyle {
        color: Some(color),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..HighlightStyle::default()
    };
    let matches = drawable(&text, matches);
    let (text, matches) = one_line(text, matches);
    StyledText::new(text).with_highlights(matches.into_iter().map(|range| (range, style)).collect::<Vec<_>>())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_over_several_lines_is_on_one_its_matches_with_it() {
        let text = "…préfixe:\r\n\n  - `v1.0`\n---";
        let at = text.find("1.0").expect("in it");
        let (line, matches) = one_line(text.into(), vec![at..at + 3, 0..text.len()]);
        assert_eq!(line.as_ref(), "…préfixe: - `v1.0` ---");
        assert_eq!(&line[matches[0].clone()], "1.0");
        assert_eq!(matches[1], 0..line.len(), "to its end");
        // Only the spaces after the one kept: nothing of them is left.
        let (line, matches) = one_line("a\n  b".into(), vec![0..1, 2..4]);
        assert_eq!((line.as_ref(), matches.len()), ("a b", 1));
        // On one line already, it is as given.
        let one = ("a  b".into(), vec![0..1, 3..4]);
        assert_eq!(one_line("a  b".into(), vec![0..1, 3..4]), one);
    }

    #[test]
    fn matches_are_put_in_order_and_those_outside_the_text_left_out() {
        let text = "café font";
        assert_eq!(drawable(text, &[6..10, 0..2, 1..3]), [0..3, 6..10]);
        // Past its end, inside a letter, empty.
        assert_eq!(drawable(text, &[6..11, 0..4, 2..2]), Vec::<Range<usize>>::new());
    }
}
