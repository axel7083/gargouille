//! The items the design system shows live (chips in text, `@` suggestions, references in
//! questions and tool output), and the resolver finding them in text: what `gargouille-ui`'s
//! [`live`](gargouille_ui::live) globals read, kept by the bridge.
//!
//! **One entity per item, made by the bridge, never while drawing.** The bridge reads the inbox
//! (every item, done too) in its change batch; in the same update it makes the entity of each
//! item it did not know, and replaces the snapshot of each one that changed: a pull request
//! merged changes in every text naming it in the frame its inbox row changes. Components call
//! [`LiveItems::item`] while they draw: it only looks up, so no entity is made in `render`; an
//! item the inbox does not hold is `None` (the components draw its text). An item leaving the
//! inbox leaves the directory.
//!
//! **The reference context is built once** ([`Engine::reference_context`], on the engine's
//! threads) and read again only in a batch that touched items, feeds or connections; finding
//! references in a text is then [`Engine::find_references`] on it, synchronous and without a
//! read of the store. The [`revision`](ReferenceResolver::revision) changes when the context
//! does, or when items are learned or forgotten (a reference's likeliest item may be another
//! now), and every window is drawn again so texts are marked again. Revisions come from one
//! counter for the process, so the resolver of an engine started again never repeats one.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use gargouille_engine::{Engine, Found, ReferenceContext};
use gargouille_model::{ItemKey, SourceIdentity};
use gargouille_ui::live::{ItemSnapshot, ReferenceResolver};
use gpui_kit::{App, AppContext as _, Entity};

use super::Row;
use crate::inbox::Group;
use crate::text;

/// How many items an `@` suggests, at most.
pub const SUGGESTED: usize = 20;

/// The next revision, for every resolver of the process.
static NEXT_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_revision() -> u64 {
    NEXT_REVISION.fetch_add(1, Ordering::Relaxed)
}

/// An item the directory knows.
struct Known {
    entity: Entity<ItemSnapshot>,
    done: bool,
    /// Its group in the inbox (needs the user, later, done): what an `@` suggests first.
    group: Group,
    /// Its reference and title, lower case: what an `@` query is matched against.
    search: String,
}

/// The items shown live and the resolver of references: shared by the bridge, which feeds it,
/// and the app's [`Directory`](gargouille_ui::live::Directory) and
/// [`References`](gargouille_ui::live::References).
pub struct LiveItems {
    engine: Arc<Engine>,
    /// How each source's items are shown.
    sources: Vec<SourceIdentity>,
    items: RefCell<HashMap<ItemKey, Known>>,
    /// The known items in the inbox's order (needs the user first, newest first).
    order: RefCell<Vec<ItemKey>>,
    context: RefCell<ReferenceContext>,
    revision: Cell<u64>,
}

impl std::fmt::Debug for LiveItems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveItems")
            .field("items", &self.items.borrow().len())
            .field("revision", &self.revision.get())
            .finish_non_exhaustive()
    }
}

impl LiveItems {
    /// Nothing known yet, on `engine`.
    #[must_use]
    pub fn new(engine: Arc<Engine>) -> Self {
        let sources = engine.identities();
        Self {
            engine,
            sources,
            items: RefCell::default(),
            order: RefCell::default(),
            context: RefCell::default(),
            revision: Cell::new(next_revision()),
        }
    }

    /// The entity of `key`, when the inbox holds it. Only looks up: called while drawing.
    #[must_use]
    pub fn item(&self, key: &ItemKey) -> Option<Entity<ItemSnapshot>> {
        self.items.borrow().get(key).map(|known| known.entity.clone())
    }

    /// The inbox group `key` is in, and whether it is marked done; `None` when it is not known.
    #[must_use]
    pub fn place(&self, key: &ItemKey) -> Option<(Group, bool)> {
        self.items.borrow().get(key).map(|known| (known.group, known.done))
    }

    /// The items matching `query` (typed after `@`), [`SUGGESTED`] at most.
    #[must_use]
    pub fn suggest(&self, query: &str) -> Vec<ItemKey> {
        let items = self.items.borrow();
        let order = self.order.borrow();
        suggest(
            query,
            order
                .iter()
                .filter_map(|key| items.get(key).map(|known| (key, known.search.as_str(), known.group))),
        )
    }

    /// Takes the inbox's rows, as the bridge read them: an entity made for each new item, the
    /// snapshot of each changed one replaced (its views notified), the items gone forgotten.
    /// `true` when items were learned or forgotten.
    pub(super) fn set_rows(&self, rows: &[Row], cx: &mut App) -> bool {
        let mut changed = Vec::new();
        let (learned, forgotten) = {
            let mut items = self.items.borrow_mut();
            let before = items.len();
            let mut learned = 0;
            let mut order = Vec::with_capacity(rows.len());
            let mut seen = HashSet::with_capacity(rows.len());
            for row in rows {
                let Some(snapshot) = self.snapshot(row) else { continue };
                if !seen.insert(row.key.clone()) {
                    continue;
                }
                order.push(row.key.clone());
                let search = format!("{} {}", snapshot.reference, snapshot.title).to_lowercase();
                let group = Group::of(row);
                if let Some(known) = items.get_mut(&row.key) {
                    known.done = row.done;
                    known.group = group;
                    known.search = search;
                    if *known.entity.read(cx) != snapshot {
                        changed.push((known.entity.clone(), snapshot));
                    }
                } else {
                    learned += 1;
                    let entity = cx.new(|_| snapshot);
                    items.insert(
                        row.key.clone(),
                        Known {
                            entity,
                            done: row.done,
                            group,
                            search,
                        },
                    );
                }
            }
            items.retain(|key, _| seen.contains(key));
            let forgotten = items.len() < before + learned;
            *self.order.borrow_mut() = order;
            (learned, forgotten)
        };
        // Outside the borrow: what a notification runs may look items up.
        for (entity, snapshot) in changed {
            entity.update(cx, |current, cx| {
                *current = snapshot;
                cx.notify();
            });
        }
        learned > 0 || forgotten
    }

    /// Takes a reference context read again; `true` when it changed.
    pub(super) fn set_context(&self, context: ReferenceContext) -> bool {
        let mut current = self.context.borrow_mut();
        if *current == context {
            return false;
        }
        *current = context;
        true
    }

    /// What finds references may have changed: texts are to be marked again.
    pub(super) fn bump(&self) {
        self.revision.set(next_revision());
    }

    /// The picture of `row`; `None` for a kind this build does not know.
    fn snapshot(&self, row: &Row) -> Option<ItemSnapshot> {
        let source = *self.sources.iter().find(|source| source.id == row.key.kind())?;
        Some(ItemSnapshot {
            key: row.key.clone(),
            item_type: row.item_type,
            state: row.state,
            title: row.title.clone(),
            reference: self.engine.reference(&row.key).into(),
            state_label: text(&format!("state.{}", row.state.as_str())),
            source,
        })
    }
}

impl ReferenceResolver for LiveItems {
    fn find(&self, text: &str, home: Option<&ItemKey>) -> Vec<(Range<usize>, ItemKey)> {
        // The context's home is this text's, for the time of the call: nothing is copied.
        let found = {
            let mut context = self.context.borrow_mut();
            context.home = home.cloned();
            let found = self.engine.find_references(text, &context);
            context.home = None;
            found
        };
        let items = self.items.borrow();
        likeliest(found, |key| items.contains_key(key))
    }

    fn revision(&self) -> u64 {
        self.revision.get()
    }
}

/// Each span of `found` with its likeliest item: the first candidate the directory knows (a
/// GitHub `#12` is an issue or a pull request: the one Gargouille has), else the first.
fn likeliest(found: Vec<Found>, known: impl Fn(&ItemKey) -> bool) -> Vec<(Range<usize>, ItemKey)> {
    found
        .into_iter()
        .filter_map(|Found { range, mut candidates }| {
            let at = candidates.iter().position(&known).unwrap_or(0);
            (at < candidates.len()).then(|| (range, candidates.swap_remove(at)))
        })
        .collect()
}

/// The items of `items` (each with its lower-case reference and title, and its group in the
/// inbox, in the inbox's order) matching `query`: those whose reference holds it, then those
/// whose title does; each as the inbox groups them (needs the user, later, done); [`SUGGESTED`]
/// at most. An empty query suggests what is not done.
fn suggest<'a>(query: &str, items: impl Iterator<Item = (&'a ItemKey, &'a str, Group)>) -> Vec<ItemKey> {
    let query = query.trim().to_lowercase();
    // (by reference, by title) × the inbox's groups
    let mut tiers: [Vec<ItemKey>; 6] = Default::default();
    for (key, search, group) in items {
        let (reference, _) = search.split_once(' ').unwrap_or((search, ""));
        let tier = if reference.contains(&query) {
            0
        } else if search.contains(&query) {
            1
        } else {
            continue;
        };
        let tier = tier * Group::ALL.len() + group as usize;
        if query.is_empty() && group == Group::Done {
            continue;
        }
        if tiers[tier].len() < SUGGESTED {
            tiers[tier].push(key.clone());
        }
        // The best tier full: nothing after can come before it.
        if tiers[0].len() >= SUGGESTED {
            break;
        }
    }
    tiers.into_iter().flatten().take(SUGGESTED).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(path: &str, number: u64) -> ItemKey {
        ItemKey::change("fake", "example.com", path, number)
    }

    #[test]
    fn a_reference_is_the_item_gargouille_knows_among_its_candidates() {
        let issue = ItemKey::issue("fake", "example.com", "acme/widget", 12);
        let change = key("acme/widget", 12);
        let found = vec![Found {
            range: 4..18,
            candidates: vec![issue.clone(), change.clone()],
        }];
        assert_eq!(likeliest(found.clone(), |key| *key == change), [(4..18, change)]);
        assert_eq!(likeliest(found, |_| false), [(4..18, issue)], "none known: the first");
        assert_eq!(
            likeliest(
                vec![Found {
                    range: 0..1,
                    candidates: Vec::new()
                }],
                |_| true
            ),
            []
        );
    }

    #[test]
    fn an_at_suggests_by_reference_then_by_title_what_is_not_done_first() {
        let (one, two, three, four, five) = (
            key("acme/widget", 1),
            key("acme/widget", 2),
            key("acme/gadget", 3),
            key("acme/gadget", 4),
            key("acme/gadget", 5),
        );
        let items = [
            (&one, "acme/widget#1 fix the gadget", Group::Done),
            (&two, "acme/widget#2 add a cache", Group::Later),
            (&three, "acme/gadget#3 read pages", Group::Later),
            (&four, "acme/gadget#4 more", Group::Done),
            (&five, "acme/gadget#5 needs me", Group::NeedsMe),
        ];
        assert_eq!(
            suggest("Gadget", items.iter().copied()),
            [five.clone(), three.clone(), four.clone(), one.clone()]
        );
        assert_eq!(suggest("cache", items.iter().copied()), std::slice::from_ref(&two));
        assert_eq!(
            suggest("", items.iter().copied()),
            [five.clone(), two.clone(), three.clone()],
            "nothing typed: what is not done"
        );
        assert_eq!(suggest("nothing", items.iter().copied()), Vec::<ItemKey>::new());
    }

    #[test]
    fn an_at_suggests_a_bounded_number() {
        let keys: Vec<ItemKey> = (0..100).map(|number| key("acme/widget", number)).collect();
        let items: Vec<(&ItemKey, String)> = keys
            .iter()
            .map(|key| (key, format!("{} change", gargouille_source::plain_reference(key))))
            .collect();
        let suggested = suggest(
            "acme",
            items.iter().map(|(key, search)| (*key, search.as_str(), Group::Later)),
        );
        assert_eq!(suggested, keys[..SUGGESTED]);
    }
}
