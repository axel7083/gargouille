//! The command palette's search over items (#686): a link pasted, a reference typed, free text
//! over the full-text index of stored items (`gargouille_store`'s `item_search`), and a search at
//! a source when the user asks for it.
//!
//! The store part is a round's ([`RoundQuery::palette`]): what it finds is of one state of the
//! store. Only a link to an item not stored reads its source ([`fetch::item`]'s bounds); typing
//! never does.

use std::collections::HashSet;

use gargouille_model::{Item, ItemKey, Revision};
use gargouille_source::Lookup;
use gargouille_store::{SearchField, Snippet, TextHit};

use crate::round::{self, RoundQuery};
use crate::{Result, Shared, fetch};

/// How many items the palette's search lists at most.
pub const PALETTE_ITEMS: usize = 20;

/// What the palette found for a text, read from one state of the store.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteResults {
    /// The store's revision it was read at.
    pub revision: Revision,
    /// The items found, the best first: a reference typed or a link pasted, then free text's
    /// matches, ranked.
    pub items: Vec<PaletteItem>,
}

/// An item the palette found, and how.
#[derive(Debug, Clone, PartialEq)]
pub struct PaletteItem {
    /// The item, stored.
    pub item: Item,
    /// How it was found.
    pub found: PaletteMatch,
}

/// How the palette found an item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteMatch {
    /// The text is its reference, as its source writes it.
    Reference,
    /// The text is a link to it.
    Link,
    /// The text's words are in it.
    Text {
        /// The first field they matched in.
        field: SearchField,
        /// That field around the match.
        snippet: Snippet,
    },
}

/// What the palette was asked, read before the store: a link, or a text that may be a reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Nothing to search.
    Nothing,
    /// A link to this item, as a source kind reads it.
    Link(ItemKey),
    /// A text: its words are searched, and when it may be a reference, the stored items numbered
    /// `number` are its candidates.
    Text {
        /// The text, trimmed.
        text: String,
        /// What it would number, were it a reference: its last run of letters, digits, `-` and
        /// `_` (`12` of `acme/widget#12`, `KEY-12`), when it is one word holding a digit.
        number: Option<String>,
    },
}

impl Asked {
    /// Reads `text` as typed or pasted, against the source kinds of `shared`.
    pub(crate) fn read(shared: &Shared, text: &str) -> Self {
        let text = text.trim();
        if text.is_empty() {
            return Self::Nothing;
        }
        let one_word = !text.contains(char::is_whitespace);
        if one_word && let Some(key) = shared.kinds.iter().find_map(|kind| kind.parse_link(text)) {
            return Self::Link(key);
        }
        let tail = text
            .char_indices()
            .rev()
            .take_while(|(_, c)| c.is_alphanumeric() || *c == '-' || *c == '_')
            .last()
            .map_or("", |(start, _)| &text[start..]);
        let number = (one_word && tail.chars().any(|c| c.is_ascii_digit())).then(|| tail.to_owned());
        Self::Text {
            text: text.to_owned(),
            number,
        }
    }
}

/// What the store holds of what the palette was asked, read in a round's one read.
#[derive(Debug, Default)]
pub(crate) struct Stored {
    /// The item linked to, stored.
    link: Option<Item>,
    /// The stored items numbered as the text would be: its candidates as a reference.
    numbered: Vec<Item>,
    /// What the full-text index found.
    hits: Vec<TextHit>,
}

impl Stored {
    /// What `r` holds of `asked`.
    pub(crate) fn read_in(r: &gargouille_store::Reader<'_>, asked: &Asked) -> gargouille_store::Result<Self> {
        match asked {
            Asked::Nothing => Ok(Self::default()),
            Asked::Link(key) => Ok(Self {
                link: r.item(key)?,
                ..Self::default()
            }),
            Asked::Text { text, number } => {
                let numbered = match number {
                    Some(number) => r.items_numbered(number)?,
                    None => Vec::new(),
                };
                // Room for the references found, which the index may find too.
                let hits = r.search_text(text, PALETTE_ITEMS + numbered.len())?;
                Ok(Self {
                    link: None,
                    numbered,
                    hits,
                })
            }
        }
    }

    /// What the palette shows of it, at `revision`: the item linked to; or the references first
    /// (those whose reference, as their kind writes it, is the text), then the index's matches.
    pub(crate) fn results(self, shared: &Shared, asked: &Asked, revision: Revision) -> PaletteResults {
        let mut items: Vec<PaletteItem> = self
            .link
            .into_iter()
            .map(|item| PaletteItem {
                item,
                found: PaletteMatch::Link,
            })
            .collect();
        if let Asked::Text { text, .. } = asked {
            items.extend(
                self.numbered
                    .into_iter()
                    .filter(|item| is_reference(&gargouille_source::reference(&shared.kinds, &item.key), text))
                    .map(|item| PaletteItem {
                        item,
                        found: PaletteMatch::Reference,
                    }),
            );
            let references: HashSet<ItemKey> = items.iter().map(|found| found.item.key.clone()).collect();
            items.extend(
                self.hits
                    .into_iter()
                    .filter(|hit| !references.contains(&hit.item.key))
                    .map(|hit| PaletteItem {
                        item: hit.item,
                        found: PaletteMatch::Text {
                            field: hit.field,
                            snippet: hit.snippet,
                        },
                    }),
            );
        }
        items.truncate(PALETTE_ITEMS);
        PaletteResults { revision, items }
    }
}

/// Whether `typed` names the item written `written` (`acme/widget#12`): the same, whatever the
/// case, or its end from a mark (`#12`, `!88`) or from a path's part (`widget#12`). A bare number
/// is no reference: `12` is searched as text.
fn is_reference(written: &str, typed: &str) -> bool {
    if written.eq_ignore_ascii_case(typed) {
        return true;
    }
    let Some(start) = written.len().checked_sub(typed.len()) else {
        return false;
    };
    let (Some(before), Some(end)) = (written.get(..start), written.get(start..)) else {
        return false;
    };
    end.eq_ignore_ascii_case(typed) && (typed.starts_with(|c: char| !c.is_alphanumeric()) || before.ends_with('/'))
}

/// [`crate::Engine::palette_search`]: a round's palette, then a link's item read from its source
/// when it is not stored.
pub(crate) async fn search(shared: &Shared, text: String) -> Result<PaletteResults> {
    let link = match Asked::read(shared, &text) {
        Asked::Link(key) => Some(key),
        Asked::Nothing | Asked::Text { .. } => None,
    };
    let asked = RoundQuery {
        palette: Some(text),
        ..RoundQuery::default()
    };
    let round = round::read(shared, asked).await?;
    let results = round.palette.unwrap_or_else(|| {
        Ok(PaletteResults {
            revision: round.revision,
            items: Vec::new(),
        })
    })?;
    let Some(link) = link.filter(|_| results.items.is_empty()) else {
        return Ok(results);
    };
    let Some(item) = fetch::item(shared, link).await? else {
        return Ok(results);
    };
    // Stored now, perhaps under its own key (an issue's link to a pull request): read again, of
    // one state of the store.
    let asked = RoundQuery {
        stored_items: vec![item.key],
        ..RoundQuery::default()
    };
    let round = round::read(shared, asked).await?;
    Ok(PaletteResults {
        revision: round.revision,
        items: round
            .stored_items?
            .into_iter()
            .map(|item| PaletteItem {
                item,
                found: PaletteMatch::Link,
            })
            .collect(),
    })
}

/// [`crate::Engine::forge_search`].
pub(crate) async fn forge_search(shared: &Shared, connection: String, text: String) -> Result<Vec<Item>> {
    crate::ready(shared).await?;
    fetch::may_ask(shared, &connection)?;
    let connector = shared.connector(&connection)?;
    let found = {
        let _slot = shared.fetches.slot().await?;
        connector.lookup(&Lookup::Search(text)).await
    };
    let items = match found {
        Ok(items) => items,
        Err(error) => {
            fetch::pass_by(shared, &connection, &error);
            return Err(error.into());
        }
    };
    let stored = items.clone();
    let ((), commit) = shared
        .store(move |store| store.write(|w| stored.iter().try_for_each(|item| w.put_item(item))))
        .await?;
    shared.publish(commit);
    Ok(items)
}
