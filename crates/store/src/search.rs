//! The full-text index of stored items (`item_search`, SQLite FTS5): what the command palette
//! searches. One row per item, its rowid the item's `id`; the writer keeps it in step with the
//! item, its labels and its details, in the same transaction ([`Writer::put_item`],
//! [`Writer::put_details`]). It is cache: wiped and rebuilt with it.
//!
//! [`Reader::search_text`] reads what the user typed as plain words, never as FTS5's query
//! language: each word must start a word of the item's text, whatever the case and accents.

use std::ops::Range;

use gargouille_model::{Item, ItemKey, ItemRef, Section};
use rusqlite::params;

use crate::read::{ITEM_COLUMNS, item_from};
use crate::{Reader, Result, Writer};

/// Where an item matched a search, in the order a snippet is taken from: the first field that
/// matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SearchField {
    /// Its title.
    Title,
    /// Its reference: its number, a ticket's key.
    Reference,
    /// Its repository, project, or a ticket's project.
    Repository,
    /// Who opened it.
    Author,
    /// One of its labels.
    Labels,
    /// Its description, once its details were read.
    Description,
    /// One of its comments (the latest the details hold), once its details were read.
    Comments,
}

impl SearchField {
    /// Every field, in the order a snippet is taken from.
    const ALL: [Self; 7] = [
        Self::Title,
        Self::Reference,
        Self::Repository,
        Self::Author,
        Self::Labels,
        Self::Description,
        Self::Comments,
    ];

    /// Its column in `item_search`.
    fn column(self) -> usize {
        match self {
            Self::Title => 0,
            Self::Reference => 1,
            Self::Author => 2,
            Self::Repository => 3,
            Self::Labels => 4,
            Self::Description => 5,
            Self::Comments => 6,
        }
    }
}

/// The columns of what an item says of itself, searched first.
const OWN_COLUMNS: &str = "title reference author repository labels";

/// What opens and closes a match in a snippet as SQLite returns it: control characters, which the
/// text indexed never holds (they are taken out when it is written).
const OPEN: char = '\u{2}';
const CLOSE: char = '\u{3}';

/// How many words a snippet of a long field holds around its match.
const SNIPPET_WORDS: u32 = 12;

/// A part of a field around where it matched, and the matches in it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snippet {
    /// The text, `…` where it was cut.
    pub text: String,
    /// Where it matched, byte ranges of `text`.
    pub marks: Vec<Range<usize>>,
}

/// A stored item a search found.
#[derive(Debug, Clone, PartialEq)]
pub struct TextHit {
    /// The item, with its labels.
    pub item: Item,
    /// The first field it matched in ([`SearchField`]'s order).
    pub field: SearchField,
    /// That field around the match.
    pub snippet: Snippet,
}

impl Reader<'_> {
    /// The stored items matching every word of `text`, the best first, `limit` at most: those
    /// matching in what they say of themselves (title, reference, repository, author, labels),
    /// ranked by bm25 (the title weighing most), then those matching only with their description
    /// or comments, ranked the same way. Each word must
    /// start a word of the item's title, reference, repository, author, labels, description or
    /// comments, whatever the case and accents; what is no word (`#`, `-`) is left out. Nothing
    /// for a text without words.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn search_text(&self, text: &str, limit: usize) -> Result<Vec<TextHit>> {
        let Some(query) = fts_query(text) else {
            return Ok(Vec::new());
        };
        // First what the items say of themselves: few columns, short, read fast whatever matches.
        // Only when they do not fill the list, the whole text: what is found there comes after.
        // A word common to thousands of comments then costs nothing while titles hold it.
        let mut hits = self.ranked(&format!("{{{OWN_COLUMNS}}} : ({query})"), limit)?;
        if hits.len() < limit {
            let found: std::collections::HashSet<ItemKey> = hits.iter().map(|hit| hit.item.key.clone()).collect();
            let deep = self.ranked(&query, limit + hits.len())?;
            hits.extend(deep.into_iter().filter(|hit| !found.contains(&hit.item.key)));
            hits.truncate(limit);
        }
        Ok(hits)
    }

    /// The stored items FTS5 query `query` matches, the best first (`rank`), `limit` at most,
    /// each with the first field it matched in and its snippet.
    fn ranked(&self, query: &str, limit: usize) -> Result<Vec<TextHit>> {
        let snippets: Vec<String> = SearchField::ALL
            .iter()
            .map(|field| {
                format!(
                    "snippet(item_search, {}, char(2), char(3), '…', {SNIPPET_WORDS})",
                    field.column()
                )
            })
            .collect();
        // `ORDER BY rank LIMIT` is sorted by FTS5 itself: the snippets are made for the rows
        // returned only.
        let sql = format!(
            "SELECT items.key, {snippets} FROM item_search JOIN items ON items.id = item_search.rowid
             WHERE item_search MATCH ?1 ORDER BY rank LIMIT ?2",
            snippets = snippets.join(", ")
        );
        let mut statement = self.connection.prepare_cached(&sql)?;
        let rows = statement
            .query_map(params![query, i64::try_from(limit).unwrap_or(i64::MAX)], |row| {
                let key: String = row.get(0)?;
                let mut snippets = Vec::with_capacity(SearchField::ALL.len());
                for at in 1..=SearchField::ALL.len() {
                    snippets.push(row.get::<_, Option<String>>(at)?);
                }
                Ok((key, snippets))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut hits = Vec::with_capacity(rows.len());
        for (key, snippets) in rows {
            let key: ItemKey = key
                .parse()
                .map_err(|error: gargouille_model::KeyError| crate::Error::Corrupt {
                    column: "items.key",
                    reason: error.to_string(),
                })?;
            let Some(item) = self.item(&key)? else { continue };
            let (field, snippet) = SearchField::ALL
                .iter()
                .zip(snippets)
                .find_map(|(field, snippet)| snippet.filter(|said| said.contains(OPEN)).map(|said| (*field, said)))
                .unwrap_or((SearchField::Title, String::new()));
            hits.push(TextHit {
                item,
                field,
                snippet: marks(&snippet),
            });
        }
        Ok(hits)
    }

    /// The stored items numbered `number` (`12`, a ticket's `KAFKA-12`), whatever its case: the
    /// candidates of a reference typed.
    ///
    /// # Errors
    ///
    /// When the query fails or a stored value is corrupt.
    pub fn items_numbered(&self, number: &str) -> Result<Vec<Item>> {
        let mut statement = self.connection.prepare_cached(&format!(
            "SELECT {ITEM_COLUMNS} FROM items WHERE number = ?1 COLLATE NOCASE ORDER BY updated_at DESC, key"
        ))?;
        let items = statement
            .query_map([number], |row| Ok(item_from(row, 0)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        items.into_iter().map(|item| self.with_labels(item?)).collect()
    }
}

impl Writer<'_> {
    /// Writes what item `key` says of itself (its title, reference, author, repository, labels)
    /// into its row of the index, adding the row for a new item: called whenever the item or its
    /// labels change.
    pub(crate) fn index_item(&self, key: &str, item: &Item) -> Result<()> {
        let id: i64 = self
            .transaction
            .query_row("SELECT id FROM items WHERE key = ?1", [key], |row| row.get(0))?;
        let (reference, repository) = match item.key.item() {
            ItemRef::Issue(number) | ItemRef::Change(number) => (number.to_string(), item.key.path().to_owned()),
            ItemRef::Ticket(ticket) => (
                ticket.clone(),
                ticket.split_once('-').map_or("", |(project, _)| project).to_owned(),
            ),
        };
        let labels: Vec<&str> = item.labels.iter().map(|label| label.name.as_str()).collect();
        let fields = [
            clean(&item.title),
            reference,
            clean(item.author.as_deref().unwrap_or_default()),
            repository,
            clean(&labels.join("\n")),
        ];
        let updated = self.transaction.execute(
            "UPDATE item_search SET title = ?2, reference = ?3, author = ?4, repository = ?5, labels = ?6
             WHERE rowid = ?1",
            params![id, fields[0], fields[1], fields[2], fields[3], fields[4]],
        )?;
        if updated == 0 {
            self.transaction.execute(
                "INSERT INTO item_search (rowid, title, reference, author, repository, labels, description, comments)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', '')",
                params![id, fields[0], fields[1], fields[2], fields[3], fields[4]],
            )?;
        }
        Ok(())
    }

    /// Writes what item `key`'s details say (its description, its comments) into its row of the
    /// index: called whenever they change. The item is stored, so its row is there.
    pub(crate) fn index_details(&self, key: &str, sections: &[Section]) -> Result<()> {
        let mut description = Vec::new();
        let mut comments = Vec::new();
        for section in sections {
            match section {
                Section::Description(text) => description.push(text.as_str()),
                Section::Discussion(discussion) => {
                    comments.extend(discussion.comments.iter().map(|comment| comment.body.as_str()));
                }
                _ => {}
            }
        }
        self.transaction.execute(
            "UPDATE item_search SET description = ?2, comments = ?3
             WHERE rowid = (SELECT id FROM items WHERE key = ?1)",
            params![key, clean(&description.join("\n\n")), clean(&comments.join("\n\n"))],
        )?;
        Ok(())
    }
}

/// `text` as it is indexed: without the characters marking a snippet's matches.
fn clean(text: &str) -> String {
    text.replace([OPEN, CLOSE], " ")
}

/// What the user typed as an FTS5 query: each word a quoted prefix (`"wid"*`), all of them
/// required; words without a letter or digit left out (FTS5 finds nothing in them, and an empty
/// phrase is a syntax error). `None` when no word is left.
fn fts_query(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split_whitespace()
        .filter(|word| word.chars().any(char::is_alphanumeric))
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// A snippet as SQLite writes it, its matches between [`OPEN`] and [`CLOSE`]: the text without
/// them, and where they were.
fn marks(said: &str) -> Snippet {
    let mut snippet = Snippet::default();
    let mut open = None;
    for c in said.chars() {
        match c {
            OPEN => open = Some(snippet.text.len()),
            CLOSE => {
                if let Some(start) = open.take() {
                    snippet.marks.push(start..snippet.text.len());
                }
            }
            c => snippet.text.push(c),
        }
    }
    snippet
}
