//! Where a new session runs, picked under its composer: the setting's button opens its choices
//! found by typing, one line each, as frame A of #694 has them. Open with nothing typed (the
//! scratch folder, current, then the clones), typing (the clones that match, then the
//! repositories on GitHub to clone, with where they would go), and a pasted `owner/name` that is
//! not cloned (nothing matches; it can be cloned), and typing while the clones are still looked for. Real public repositories; the paths are
//! plausible ones.

use std::ops::Range;
use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, SharedString, Window, div, rems, size};

use super::Story;
use crate::samples;
use crate::tokens::Space;
use crate::{
    Cut, Empty, IconName, SearchList, SearchListLabels, SearchListRow, SearchListSection, SearchListState,
    SessionSetting, SourceMark,
};

/// The clones on this machine, and where.
const CLONES: [(&str, &str); 7] = [
    ("podman-desktop/podman-desktop", "~/src/podman-desktop"),
    ("podman-container-tools/podman", "~/src/podman"),
    (
        "podman-desktop/extension-bootc",
        "~/src/podman-desktop-extensions/extension-bootc",
    ),
    ("kubernetes-sigs/kind", "~/go/src/sigs.k8s.io/kind"),
    ("containers/buildah", "~/src/buildah"),
    ("containers/crun", "~/src/crun"),
    ("podman-desktop/e2e", "~/src/podman-desktop-e2e"),
];

/// What GitHub finds for "kube" among the repositories not cloned yet, and where each would go.
const ON_GITHUB: [(&str, &str); 2] = [
    ("kubernetes/kubernetes", "~/src/kubernetes"),
    ("kubernetes-sigs/kubebuilder", "~/go/src/sigs.k8s.io/kubebuilder"),
];

/// A repository pasted by its name, on GitHub but not cloned.
const PASTED: (&str, &str) = ("containers/youki", "~/src/youki");

/// What the keys do, under the list, and where it searches.
const HINT: &str = "Type to search GitHub too · Enter to pick · Esc to close";
const HINT_TYPING: &str = "↑↓ to move · Enter to pick · Esc to close";

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Typing,
    Nothing,
    /// The clones still looked for as something is typed.
    Reading,
    Low,
}

macro_rules! session_setting_stories {
    ($($name:literal => $state:ident, $height:expr;)*) => {
        vec![$(Story {
            component: "SessionSetting",
            name: $name,
            size: size(rems(34.), rems($height)),
            render: |window, cx| draw(State::$state, window, cx),
        }),*]
    };
}

pub(super) fn stories() -> Vec<Story> {
    session_setting_stories! {
        "session-setting-search" => Open, 26.;
        "session-setting-search-typing" => Typing, 26.;
        "session-setting-search-nothing" => Nothing, 26.;
        "session-setting-search-reading" => Reading, 26.;
        // A low window: the list gives up what does not fit, and scrolls.
        "session-setting-search-low" => Low, 16.;
    }
}

/// What is typed in each state.
fn query(state: State) -> &'static str {
    match state {
        State::Open | State::Low => "",
        State::Typing | State::Reading => "kube",
        State::Nothing => PASTED.0,
    }
}

/// Where `query` is in `text`, ignoring case: the owner's matching, by name only.
fn matches(text: &str, query: &str, from: usize) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let lower = text.to_ascii_lowercase();
    lower
        .match_indices(&query.to_ascii_lowercase())
        .map(|(at, found)| from + at..from + at + found.len())
        .collect()
}

/// A repository on GitHub, to clone: its mark, "Clone", its name, where it would go.
fn to_clone(name: &str, path: &str, q: &str) -> SearchListRow {
    SearchListRow::new(name.to_owned())
        .prefix("Clone")
        .title_matches(matches(name, q, 0))
        .media(|_, _| SourceMark::new("GitHub", samples::GITHUB))
        .detail(path.to_owned())
        .detail_cut(Cut::Middle)
        .inline()
        .label(format!("Clone {name} into {path}"))
}

/// The rows for what is typed: the scratch folder and every clone with nothing typed; the clones
/// whose name matches (whatever its case) then the repositories GitHub found, to clone, once
/// something is.
fn rows(q: &str) -> Vec<SearchListRow> {
    let scratch = q.is_empty().then(|| {
        SearchListRow::new("Scratch folder")
            .icon(IconName::Folder)
            .detail("a new empty folder, no repository")
            .inline()
            .checked(true)
            .label("Scratch folder, a new empty folder, current")
    });
    let lower = q.to_lowercase();
    let clones = CLONES
        .iter()
        .filter(|(name, _)| name.to_lowercase().contains(&lower))
        .map(|(name, path)| {
            SearchListRow::new(*name)
                .title_matches(matches(name, q, 0))
                .detail(*path)
                .detail_cut(Cut::Middle)
                .inline()
                .media(|_, _| SourceMark::new("GitHub", samples::GITHUB))
                .label(format!("{name}, in {path}"))
        });
    let found: &[(&str, &str)] = match q {
        "kube" => &ON_GITHUB,
        q if q == PASTED.0 => std::slice::from_ref(&PASTED),
        _ => &[],
    };
    let found = found.iter().map(|(name, path)| to_clone(name, path, q));
    scratch.into_iter().chain(clones).chain(found).collect()
}

fn labels() -> SearchListLabels {
    SearchListLabels {
        field: "Find a repository".into(),
        results: "Where it runs".into(),
        position: Rc::new(|at, count| format!("{at} of {count}").into()),
    }
}

/// The setting under a composer's start edge, its choices open.
fn draw(state: State, window: &mut Window, cx: &mut App) -> AnyElement {
    let key: SharedString = format!("session-setting-search-{}", state as u8).into();
    let list = window.use_keyed_state(key, cx, move |window, cx| {
        let mut list = SearchListState::new("Find a repository, or paste its name", window, cx);
        list.set_query(query(state), window, cx);
        list
    });
    let q = query(state);
    let status: SharedString = match (state, rows(q).len()) {
        // Not counted before they are read.
        (State::Reading, _) => SharedString::default(),
        (State::Nothing, _) => "No clone, 1 to clone".into(),
        (_, 1) => "1 result".into(),
        (_, count) => format!("{count} results").into(),
    };
    let hint = if q.is_empty() { HINT } else { HINT_TYPING };
    let content = {
        let list = list.clone();
        move |_: &mut Window, _: &mut App| {
            let list = SearchList::new("places", &list, labels())
                .status(status.clone())
                .hint(hint);
            if state == State::Reading {
                return list.section(SearchListSection::new("reading").waiting("Looking for your clones…", 3));
            }
            let list = list.rows(rows(q));
            // No clone matches: said over what is left, cloning it.
            if state == State::Nothing {
                list.empty(move |_, _| Empty::new("nothing", IconName::Search, format!("No clone matches “{q}”")))
            } else {
                list
            }
        }
    };
    div()
        .p(Space::Sm)
        .child(
            SessionSetting::new("place", "Where it runs", IconName::Folder, "Scratch folder")
                .search(&list, content)
                .default_open(),
        )
        .into_any_element()
}
