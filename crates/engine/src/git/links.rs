//! What a turn opened or pushed: the pull and merge requests named in its tool calls (each
//! source's own [`find_references`](gargouille_source::find_references), on their content and
//! input: nothing parses an agent's output), and those of the branches pushed from the worktree
//! during it, looked up at the source. Offered for linking, never linked.

use std::collections::{BTreeMap, HashSet};

use gargouille_model::agent::{Entry, SessionAbout, SessionKey, ToolContent, Window, Worktree};
use gargouille_model::{ItemKey, ItemRef};
use gargouille_source::{Lookup, ReferenceContext};

use super::repo;
use crate::agents::home;
use crate::{Result, Shared};

/// How many branches pushed in a turn are looked up at the source, at most.
const LOOKED_UP: usize = 10;

/// How many items one turn offers, at most: a short list to choose from.
pub(crate) const OFFERED: usize = 10;

/// How many pull or merge requests a tool's output may name and still be the agent's work on
/// them (one it created, one it viewed, its base): more is a listing (`gh pr list`, a log).
const NAMED_BY_WORK: usize = 3;

/// The pull and merge requests the tool calls of session `key`'s last turn worked on, in order:
/// what one call gives a tool or prints when it names a few (a listing of many, a text written,
/// is not work on them, #884), none of those `known` already; [`OFFERED`] at most.
pub(crate) async fn in_tool_calls(shared: &Shared, key: SessionKey, known: &HashSet<ItemKey>) -> Result<Vec<ItemKey>> {
    let hosts = shared.connection_hosts().collect();
    let (home, texts) = shared
        .store(move |store| {
            store.read(|r| {
                let Some(prompt) = r.last_user_message(key)? else {
                    return Ok((None, Vec::new()));
                };
                let Some(turn) = r.transcript_window(key, Window::From(prompt))? else {
                    return Ok((None, Vec::new()));
                };
                // Each tool call's input, and its output's texts.
                let mut texts = Vec::new();
                for entry in &turn.entries {
                    if !matches!(entry.entry, Entry::ToolCall(_)) {
                        continue;
                    }
                    let Some(body) = r.tool_call_content(key, entry.seq)? else {
                        continue;
                    };
                    let output: Vec<String> = body
                        .content
                        .into_iter()
                        .flatten()
                        .filter_map(|content| match content {
                            ToolContent::Text(text) => Some(text),
                            _ => None,
                        })
                        .collect();
                    texts.push((body.raw_input, output));
                }
                Ok((home::read_in(r, key, &hosts)?, texts))
            })
        })
        .await?;
    let context = ReferenceContext {
        home,
        hosts: shared.source_hosts(),
        containers: Vec::new(),
    };
    // Only what is surely a pull or merge request: a bare `#12` may be an issue.
    let changes = |text: &str| -> Vec<ItemKey> {
        let mut named = Vec::new();
        for reference in gargouille_source::find_references(&shared.kinds, text, &context) {
            if let Some(candidate) = reference.candidates.first()
                && matches!(candidate.item(), ItemRef::Change(_))
                && !named.contains(candidate)
            {
                named.push(candidate.clone());
            }
        }
        named
    };
    let mut found: Vec<ItemKey> = Vec::new();
    for (input, output) in &texts {
        // A few named in one call is work on them; more is a listing, or a text written (a
        // changelog), whether given to the tool or printed by it.
        let given = input.as_deref().map_or_default(changes);
        let printed: Vec<ItemKey> = output
            .iter()
            .flat_map(|text| changes(text))
            .fold(Vec::new(), |mut all, item| {
                if !all.contains(&item) {
                    all.push(item);
                }
                all
            });
        for named in [given, printed] {
            if named.len() > NAMED_BY_WORK {
                continue;
            }
            for item in named {
                if found.len() < OFFERED && !known.contains(&item) && !found.contains(&item) {
                    found.push(item);
                }
            }
        }
    }
    Ok(found)
}

/// What session `key` knows already, never offered again nor counted in a turn's few: its links,
/// whatever their state (offered, linked, dismissed), and the item it is about.
pub(crate) async fn known(shared: &Shared, key: SessionKey) -> Result<HashSet<ItemKey>> {
    shared
        .store(move |store| {
            store.read(|r| {
                let mut known: HashSet<ItemKey> = r.session_links(key)?.into_iter().map(|link| link.item).collect();
                if let Some(SessionAbout::Item(item)) = r.session(key)?.and_then(|session| session.about) {
                    known.insert(item);
                }
                Ok(known)
            })
        })
        .await
}

/// The pull and merge requests of the branches pushed from `worktree` since its remote-tracking
/// refs were `before`, looked up at its source, none of those `known` already, [`OFFERED`] at
/// most; a failure is logged.
pub(crate) async fn pushed(
    shared: &Shared,
    worktree: &Worktree,
    before: &BTreeMap<String, String>,
    known: &HashSet<ItemKey>,
) -> Vec<ItemKey> {
    let git = &shared.git.git;
    let branches = match (
        repo::remote_refs(git, &worktree.path).await,
        repo::remotes(git, &worktree.path).await,
    ) {
        (Ok(after), Ok(remotes)) => repo::pushed_branches(before, &after, &remotes),
        (Err(error), _) | (_, Err(error)) => {
            tracing::warn!(path = %worktree.path.display(), "cannot read what was pushed: {error}");
            return Vec::new();
        }
    };
    if branches.is_empty() {
        return Vec::new();
    }
    let connector = match crate::ready(shared)
        .await
        .and_then(|()| shared.connector(&worktree.connection))
    {
        Ok(connector) => connector,
        Err(error) => {
            tracing::warn!(
                connection = worktree.connection,
                "cannot look up what was pushed: {error}"
            );
            return Vec::new();
        }
    };
    let mut found: Vec<ItemKey> = Vec::new();
    for branch in branches.into_iter().take(LOOKED_UP) {
        let query = Lookup::Branch {
            repository: worktree.repository.clone(),
            branch,
        };
        match connector.lookup(&query).await {
            Ok(items) => {
                for item in items {
                    if found.len() >= OFFERED {
                        return found;
                    }
                    if matches!(item.key.item(), ItemRef::Change(_))
                        && !known.contains(&item.key)
                        && !found.contains(&item.key)
                    {
                        found.push(item.key);
                    }
                }
            }
            Err(gargouille_source::Error::Unsupported) => return found,
            Err(error) => tracing::warn!(
                connection = worktree.connection,
                "cannot look up a branch pushed: {error}"
            ),
        }
    }
    found
}
