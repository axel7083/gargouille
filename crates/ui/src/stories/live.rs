//! Sample items for the stories: a directory of fake items and a resolver finding them in text,
//! as the app's are fed by the engine and the sources.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ops::Range;
use std::rc::Rc;

use gargouille_model::{ItemKey, ItemRef as Which, ItemState, ItemType, SourceIdentity};
use gpui_kit::{App, AppContext as _, Entity, Window};

use crate::live::{Directory, ItemDirectory, ItemSnapshot, ReferenceResolver, References};
use crate::samples;
use crate::{Menu, MenuItem};

/// One sample item.
struct Sample {
    key: fn() -> ItemKey,
    item_type: ItemType,
    state: ItemState,
    title: &'static str,
    reference: &'static str,
    url: &'static str,
    source: SourceIdentity,
}

const SAMPLES: [Sample; 6] = [
    Sample {
        key: || ItemKey::change("github", "github.com", "acme/widget", 42),
        item_type: ItemType::PullRequest,
        state: ItemState::Open,
        title: "Add a cache in front of the notifications reader",
        reference: "acme/widget#42",
        url: "https://github.com/acme/widget/pull/42",
        source: samples::GITHUB,
    },
    Sample {
        key: || ItemKey::change("github", "github.com", "acme/widget", 40),
        item_type: ItemType::PullRequest,
        state: ItemState::Merged,
        title: "Read notifications in pages",
        reference: "acme/widget#40",
        url: "https://github.com/acme/widget/pull/40",
        source: samples::GITHUB,
    },
    Sample {
        key: || ItemKey::issue("github", "github.com", "acme/widget", 7),
        item_type: ItemType::Issue,
        state: ItemState::Closed,
        title: "Notifications are read twice after a restart",
        reference: "acme/widget#7",
        url: "https://github.com/acme/widget/issues/7",
        source: samples::GITHUB,
    },
    Sample {
        key: || ItemKey::change("gitlab", "gitlab.com", "acme/infra", 88),
        item_type: ItemType::MergeRequest,
        state: ItemState::Open,
        title: "Add the 1.3 release files",
        reference: "acme/infra!88",
        url: "https://gitlab.com/acme/infra/-/merge_requests/88",
        source: samples::GITLAB,
    },
    Sample {
        key: || ItemKey::change("gitlab", "gitlab.com", "acme/infra", 103),
        item_type: ItemType::MergeRequest,
        state: ItemState::Draft,
        title: "Build the images in parallel",
        reference: "acme/infra!103",
        url: "https://gitlab.com/acme/infra/-/merge_requests/103",
        source: samples::GITLAB,
    },
    Sample {
        key: || ItemKey::ticket("jira", "issues.example.com", "KEY-1288"),
        item_type: ItemType::Ticket,
        state: ItemState::Open,
        title: "Ship the 1.3 release",
        reference: "KEY-1288",
        url: "https://issues.example.com/browse/KEY-1288",
        source: samples::JIRA,
    },
];

fn state_label(state: ItemState) -> &'static str {
    match state {
        ItemState::Open => "Open",
        ItemState::Draft => "Draft",
        ItemState::Merged => "Merged",
        ItemState::Closed => "Closed",
        ItemState::Done => "Done",
        ItemState::Unknown => "Unknown",
    }
}

/// The sample items, one entity each, made the first time they are asked for.
#[derive(Default)]
struct SampleDirectory {
    items: RefCell<BTreeMap<ItemKey, Entity<ItemSnapshot>>>,
}

impl ItemDirectory for SampleDirectory {
    fn item(&self, key: &ItemKey, cx: &mut App) -> Option<Entity<ItemSnapshot>> {
        if let Some(entity) = self.items.borrow().get(key) {
            return Some(entity.clone());
        }
        let sample = SAMPLES.iter().find(|sample| (sample.key)() == *key)?;
        let snapshot = ItemSnapshot {
            key: key.clone(),
            item_type: sample.item_type,
            state: sample.state,
            title: sample.title.into(),
            reference: sample.reference.into(),
            state_label: state_label(sample.state).into(),
            source: sample.source,
        };
        let entity = cx.new(|_| snapshot);
        self.items.borrow_mut().insert(key.clone(), entity.clone());
        Some(entity)
    }

    fn open(&self, _key: &ItemKey, _window: &mut Window, _cx: &mut App) {}

    fn suggest(&self, query: &str, _cx: &mut App) -> Vec<ItemKey> {
        let query = query.to_lowercase();
        SAMPLES
            .iter()
            .filter(|sample| {
                sample.reference.to_lowercase().contains(&query) || sample.title.to_lowercase().contains(&query)
            })
            .map(|sample| (sample.key)())
            .collect()
    }

    fn menu(&self, _key: &ItemKey, _window: &mut Window, _cx: &mut App) -> Menu {
        Menu::new()
            .item(MenuItem::new("Open"))
            .item(MenuItem::new("Open in browser"))
            .separator()
            .item(MenuItem::new("Copy reference"))
            .item(MenuItem::new("Copy link"))
    }
}

/// Finds the sample items by their reference, their link, or a bare `#N`/`!N` of the home
/// container, as a source would.
struct SampleResolver;

impl ReferenceResolver for SampleResolver {
    fn find(&self, text: &str, home: Option<&ItemKey>) -> Vec<(Range<usize>, ItemKey)> {
        let mut found: Vec<(Range<usize>, ItemKey)> = Vec::new();
        for sample in &SAMPLES {
            let key = (sample.key)();
            let mut written = vec![sample.url.to_owned(), sample.reference.to_owned()];
            if home.is_some_and(|home| home.host() == key.host() && home.path() == key.path()) {
                match key.item() {
                    Which::Change(number) if key.kind() == "gitlab" => written.push(format!("!{number}")),
                    Which::Issue(number) | Which::Change(number) => written.push(format!("#{number}")),
                    Which::Ticket(_) => {}
                }
            }
            for form in written {
                for (start, _) in text.match_indices(&form) {
                    let range = start..start + form.len();
                    let bounded = |at: Option<char>| at.is_none_or(|c| !c.is_alphanumeric() && c != '/' && c != '#');
                    if !bounded(text[..range.start].chars().next_back()) || !bounded(text[range.end..].chars().next()) {
                        continue;
                    }
                    if found
                        .iter()
                        .all(|(other, _)| other.end <= range.start || range.end <= other.start)
                    {
                        found.push((range, key.clone()));
                    }
                }
            }
        }
        found.sort_by_key(|(range, _)| range.start);
        found
    }
}

/// Sets the sample directory and resolver, once.
pub(super) fn install(cx: &mut App) {
    if !cx.has_global::<Directory>() {
        cx.set_global(Directory(Rc::new(SampleDirectory::default())));
        cx.set_global(References(Rc::new(SampleResolver)));
    }
}

/// The key of a sample item, by its reference.
pub(super) fn key(reference: &str) -> ItemKey {
    let sample = SAMPLES
        .iter()
        .find(|sample| sample.reference == reference)
        .expect("a sample reference");
    (sample.key)()
}
