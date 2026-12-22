//! Items as they are now, for every component that shows one.
//!
//! A component showing an item takes its key, never its state: it reads the item's entity from
//! the [`ItemDirectory`] while it draws. gpui redraws every view that read an entity when that
//! entity changes, so a pull request turning draft, merged or closed changes everywhere it is
//! shown, and nowhere else. The app's directory is fed by the engine; the stories use samples.
//!
//! References in text come from one [`References`] resolver, so a description, a comment and a
//! conversation find the same items. Nothing here knows a source by name.

use std::ops::Range;
use std::rc::Rc;

use gargouille_model::{Container, ItemKey, ItemState, ItemType, SourceIdentity};
use gpui_kit::{App, Entity, Global, SharedString, Window};

use crate::Menu;

/// What a picture of an item needs: what it is, its state, its title, where it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSnapshot {
    /// The item.
    pub key: ItemKey,
    /// What it is.
    pub item_type: ItemType,
    /// Its state now.
    pub state: ItemState,
    /// Its title.
    pub title: SharedString,
    /// How it is written where it is shown: `acme/widget#12`, `KEY-7`.
    pub reference: SharedString,
    /// Its state in words, translated: "Merged".
    pub state_label: SharedString,
    /// Where it comes from.
    pub source: SourceIdentity,
}

impl ItemSnapshot {
    /// What it is in one line, for assistive technology: "acme/widget#12, Merged, Fix the
    /// cache".
    #[must_use]
    pub fn summary(&self) -> SharedString {
        format!("{}, {}, {}", self.reference, self.state_label, self.title).into()
    }
}

/// Where components find items: one live entity per item, and what to do with one.
pub trait ItemDirectory {
    /// The entity of `key`, shared by everything showing it; `None` for an item nobody knows.
    fn item(&self, key: &ItemKey, cx: &mut App) -> Option<Entity<ItemSnapshot>>;

    /// Opens `key`: its tab.
    fn open(&self, key: &ItemKey, window: &mut Window, cx: &mut App);

    /// What can be done with `key`, on right click: the same menu wherever the item is shown.
    fn menu(&self, key: &ItemKey, window: &mut Window, cx: &mut App) -> Menu;

    /// The items that match `query` (typed after `@`), the most likely first; none by default.
    fn suggest(&self, query: &str, cx: &mut App) -> Vec<ItemKey> {
        let _ = (query, cx);
        Vec::new()
    }
}

/// The directory in use, set once by the app (or a story).
#[derive(Clone)]
pub struct Directory(pub Rc<dyn ItemDirectory>);

impl Global for Directory {}

impl std::fmt::Debug for Directory {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Directory")
    }
}

/// The live snapshot of `key`, read so the caller's view redraws when it changes.
pub fn snapshot(key: &ItemKey, cx: &mut App) -> Option<ItemSnapshot> {
    let directory = cx.try_global::<Directory>()?.0.clone();
    let entity = directory.item(key, cx)?;
    Some(entity.read(cx).clone())
}

/// Opens `key` with the directory in use.
pub fn open(key: &ItemKey, window: &mut Window, cx: &mut App) {
    if let Some(directory) = cx.try_global::<Directory>().map(|directory| directory.0.clone()) {
        directory.open(key, window, cx);
    }
}

/// The right-click menu of `key`, with the directory in use; empty without one.
pub fn menu(key: &ItemKey, window: &mut Window, cx: &mut App) -> Menu {
    match cx.try_global::<Directory>().map(|directory| directory.0.clone()) {
        Some(directory) => directory.menu(key, window, cx),
        None => Menu::new(),
    }
}

/// The items that match `query`, with the directory in use; none without one.
pub fn suggest(query: &str, cx: &mut App) -> Vec<ItemKey> {
    match cx.try_global::<Directory>().map(|directory| directory.0.clone()) {
        Some(directory) => directory.suggest(query, cx),
        None => Vec::new(),
    }
}

/// Finds the items a text names: the sources' own patterns, behind one resolver.
pub trait ReferenceResolver {
    /// The items `text` names, a bare reference (`#12`) read in `home`, or not at all without
    /// one: byte ranges in order, without overlap, each
    /// with the item it most likely is.
    fn find(&self, text: &str, home: Option<&Container>) -> Vec<(Range<usize>, ItemKey)>;

    /// Changes when what it finds may change (a project or a connection added): texts marked
    /// with it are marked again. Constant by default.
    fn revision(&self) -> u64 {
        0
    }
}

/// The resolver in use, set once by the app (or a story).
#[derive(Clone)]
pub struct References(pub Rc<dyn ReferenceResolver>);

impl Global for References {}

impl std::fmt::Debug for References {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("References")
    }
}

/// The revision of the resolver in use; 0 without one.
#[must_use]
pub fn references_revision(cx: &App) -> u64 {
    cx.try_global::<References>()
        .map_or(0, |references| references.0.revision())
}

/// The items `text` names, with the resolver in use; none without one.
#[must_use]
pub fn find_references(text: &str, home: Option<&Container>, cx: &App) -> Vec<(Range<usize>, ItemKey)> {
    cx.try_global::<References>()
        .map_or_else(Vec::new, |references| references.0.find(text, home))
}
