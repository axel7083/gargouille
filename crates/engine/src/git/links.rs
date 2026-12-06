//! What a turn opened or pushed: the pull and merge requests named in its tool calls (each
//! source's own [`find_references`](gargouille_source::find_references), on their content and
//! input: nothing parses an agent's output), and those of the branches pushed from the worktree
//! during it, looked up at the source. Offered for linking, never linked.

use std::collections::BTreeMap;

use gargouille_model::agent::{Entry, SessionAbout, SessionKey, ToolContent, Window, Worktree};
use gargouille_model::{ItemKey, ItemRef};
use gargouille_source::{Lookup, ReferenceContext};

use super::repo;
use crate::{Result, Shared};

/// How many branches pushed in a turn are looked up at the source, at most.
const LOOKED_UP: usize = 10;

/// How many items one turn offers, at most.
pub(crate) const OFFERED: usize = 50;

/// The pull and merge requests the tool calls of session `key`'s last turn name, in order.
pub(crate) async fn in_tool_calls(shared: &Shared, key: SessionKey) -> Result<Vec<ItemKey>> {
    let (about, texts) = shared
        .store(move |store| {
            store.read(|r| {
                let Some(prompt) = r.last_user_message(key)? else {
                    return Ok((None, Vec::new()));
                };
                let Some(turn) = r.transcript_window(key, Window::From(prompt))? else {
                    return Ok((None, Vec::new()));
                };
                let mut texts = Vec::new();
                for entry in &turn.entries {
                    if !matches!(entry.entry, Entry::ToolCall(_)) {
                        continue;
                    }
                    let Some(body) = r.tool_call_content(key, entry.seq)? else {
                        continue;
                    };
                    texts.extend(body.raw_input);
                    texts.extend(body.content.into_iter().flatten().filter_map(|content| match content {
                        ToolContent::Text(text) => Some(text),
                        _ => None,
                    }));
                }
                let about = turn.summary.about.map(|SessionAbout::Item(item)| item);
                Ok((about, texts))
            })
        })
        .await?;
    let context = ReferenceContext {
        home: about,
        hosts: shared.source_hosts(),
        containers: Vec::new(),
    };
    let mut found: Vec<ItemKey> = Vec::new();
    for text in &texts {
        for reference in gargouille_source::find_references(&shared.kinds, text, &context) {
            // Only what is surely a pull or merge request: a bare `#12` may be an issue.
            if let Some(candidate) = reference.candidates.first()
                && matches!(candidate.item(), ItemRef::Change(_))
                && !found.contains(candidate)
                && found.len() < OFFERED
            {
                found.push(candidate.clone());
            }
        }
    }
    Ok(found)
}

/// The pull and merge requests of the branches pushed from `worktree` since its remote-tracking
/// refs were `before`, looked up at its source, [`OFFERED`] at most; a failure is logged.
pub(crate) async fn pushed(shared: &Shared, worktree: &Worktree, before: &BTreeMap<String, String>) -> Vec<ItemKey> {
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
                    if matches!(item.key.item(), ItemRef::Change(_)) && !found.contains(&item.key) {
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
