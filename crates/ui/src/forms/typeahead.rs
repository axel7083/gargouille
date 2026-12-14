//! Choices offered while typing: a character (`@`, `#`, `/`) starts a query that runs to the
//! caret, and a list of choices follows it, its selection moved by the arrows. For any text
//! field: the composer, a comment.

use std::ops::Range;

/// A character that starts a typeahead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trigger {
    /// The character: `@`, `#`, `/`.
    pub character: char,
    /// Only as the first character of the text: a command.
    pub at_start: bool,
}

impl Trigger {
    /// `character` at the start of a word.
    #[must_use]
    pub const fn word(character: char) -> Self {
        Self {
            character,
            at_start: false,
        }
    }

    /// `character` as the first character of the text.
    #[must_use]
    pub const fn start(character: char) -> Self {
        Self {
            character,
            at_start: true,
        }
    }
}

/// A typeahead under way: which trigger, what it covers (from the trigger to the caret), and the
/// choice selected among those offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typeahead {
    /// The trigger typed.
    pub trigger: Trigger,
    /// From the trigger to the caret: what picking a choice replaces.
    pub range: Range<usize>,
    selected: usize,
    count: usize,
}

impl Typeahead {
    /// The typeahead the caret is in, with its query, for the first of `triggers` that matches:
    /// its character starts a word (or the text), and no space follows it up to the caret.
    #[must_use]
    pub fn find<'a>(text: &'a str, cursor: usize, triggers: &[Trigger]) -> Option<(Self, &'a str)> {
        let before = text.get(..cursor)?;
        triggers.iter().find_map(|trigger| {
            let at = if trigger.at_start {
                before.starts_with(trigger.character).then_some(0)?
            } else {
                before.rfind(trigger.character)?
            };
            let query = &before[at + trigger.character.len_utf8()..];
            // A word starts after a space or an opening bracket or quote: `(@alice)`.
            let starts_word = before[..at]
                .chars()
                .next_back()
                .is_none_or(|before| before.is_whitespace() || matches!(before, '(' | '[' | '{' | '"' | '\''));
            (starts_word && !query.chars().any(char::is_whitespace)).then(|| {
                let typeahead = Self {
                    trigger: *trigger,
                    range: at..cursor,
                    selected: 0,
                    count: 0,
                };
                (typeahead, query)
            })
        })
    }

    /// Offers `count` choices; the first is selected.
    #[must_use]
    pub fn offering(mut self, count: usize) -> Self {
        self.count = count;
        self.selected = 0;
        self
    }

    /// Selects choice `index` among those offered, the last when there are fewer.
    #[must_use]
    pub fn selecting(mut self, index: usize) -> Self {
        self.selected = index.min(self.count.saturating_sub(1));
        self
    }

    /// How many choices it offers.
    #[must_use]
    pub fn count(&self) -> usize {
        self.count
    }

    /// The selected choice, if any is offered.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        (self.count > 0).then_some(self.selected)
    }

    /// Moves the selection by `delta`, wrapping around; `false` when nothing is offered.
    pub fn select(&mut self, delta: isize) -> bool {
        if self.count == 0 {
            return false;
        }
        let count = self.count.cast_signed();
        self.selected = (self.selected.cast_signed() + delta).rem_euclid(count).unsigned_abs();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MENTION: Trigger = Trigger::word('@');
    const COMMAND: Trigger = Trigger::start('/');

    fn find(text: &str, cursor: usize) -> Option<(char, Range<usize>, &str)> {
        Typeahead::find(text, cursor, &[COMMAND, MENTION])
            .map(|(typeahead, query)| (typeahead.trigger.character, typeahead.range, query))
    }

    #[test]
    fn a_mention_starts_a_word_and_ends_at_a_space() {
        assert_eq!(find("ask @wid", 8), Some(('@', 4..8, "wid")));
        assert_eq!(find("@", 1), Some(('@', 0..1, "")));
        assert_eq!(find("mail a@b.c", 10), None);
        assert_eq!(find("(@ali", 5), Some(('@', 1..5, "ali")));
        assert_eq!(find("@widget then", 12), None);
        assert_eq!(find("no mention", 10), None);
    }

    #[test]
    fn a_command_is_the_first_word_after_a_slash() {
        assert_eq!(find("/rev", 4), Some(('/', 0..4, "rev")));
        assert_eq!(find("/", 1), Some(('/', 0..1, "")));
        assert_eq!(find("/review this", 12), None);
        assert_eq!(find("not /a command", 6), None);
    }

    #[test]
    fn the_selection_wraps_and_needs_choices() {
        let (typeahead, _) = Typeahead::find("@a", 2, &[MENTION]).unwrap();
        let mut typeahead = typeahead.offering(3);
        assert_eq!(typeahead.selected(), Some(0));
        assert!(typeahead.select(-1));
        assert_eq!(typeahead.selected(), Some(2));
        assert!(typeahead.select(1));
        assert_eq!(typeahead.selected(), Some(0));
        assert_eq!(typeahead.clone().selecting(1).selected(), Some(1));
        assert_eq!(typeahead.clone().selecting(7).selected(), Some(2), "at most the last");
        let mut none = typeahead.offering(0);
        assert!(!none.select(1));
        assert_eq!(none.selected(), None);
    }
}
