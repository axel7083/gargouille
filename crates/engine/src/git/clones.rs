//! The git clones already on this machine, for a new session to work in: the user's, found under
//! the folders where they keep them ([`GitOptions::clone_roots`](super::GitOptions::clone_roots),
//! [`CLONE_DEPTH`] deep at most), and Gargouille's own (`clones/<connection>/<repository>` under
//! its root). Each is matched by its remotes to the repositories the connections reach.
//!
//! The list is read once and kept in memory: answered from there, read again when asked, and in
//! the background once older than [`CLONES_FRESH`] (published as a [`Changed::LocalClones`] when
//! it changed). A picker lists them first, then the repositories the connections list that no
//! clone is a remote of ([`choices`]).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use gargouille_model::agent::{LocalClone, RepositoryChoice, SourceRepository};

use super::process::{Git, Run};
use crate::{Changed, Result, Shared};

/// The folders of the home directory where the user's clones are looked for unless
/// `settings.toml` says: `~/github`, `~/src`, `~/code`…
pub const CLONE_FOLDERS: &[&str] = &[
    "github",
    "gitlab",
    "src",
    "code",
    "projects",
    "repos",
    "git",
    "dev",
    "workspace",
];

/// How deep under a root a clone is looked for: `~/src/github.com/acme/widget` is 3.
pub const CLONE_DEPTH: usize = 3;

/// How long the clones found are used before they are looked for again, in the background.
pub const CLONES_FRESH: Duration = Duration::from_mins(5);

/// Where the user's clones are looked for under `home` unless `settings.toml` says: its
/// [`CLONE_FOLDERS`].
#[must_use]
pub fn default_clone_roots(home: &Path) -> Vec<PathBuf> {
    CLONE_FOLDERS.iter().map(|folder| home.join(folder)).collect()
}

/// The clones found, kept in memory.
#[derive(Debug)]
pub(crate) struct Clones {
    /// Where the user's are looked for, absolute.
    roots: Vec<PathBuf>,
    /// The last list read, and when.
    cached: Mutex<Option<(Instant, Arc<Vec<LocalClone>>)>>,
    /// One read at a time.
    reading: tokio::sync::Mutex<()>,
    /// A read runs in the background.
    refreshing: AtomicBool,
}

impl Clones {
    pub(crate) fn new(roots: Vec<PathBuf>) -> Self {
        Self {
            roots: roots
                .into_iter()
                .map(|root| std::path::absolute(&root).unwrap_or(root))
                .collect(),
            cached: Mutex::default(),
            reading: tokio::sync::Mutex::const_new(()),
            refreshing: AtomicBool::new(false),
        }
    }

    fn cached(&self) -> Option<(Instant, Arc<Vec<LocalClone>>)> {
        self.cached.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Keeps `list`: whether it differs from the one kept.
    fn keep(&self, list: Arc<Vec<LocalClone>>) -> bool {
        let mut cached = self.cached.lock().unwrap_or_else(PoisonError::into_inner);
        let changed = cached.as_ref().is_none_or(|(_, kept)| **kept != *list);
        *cached = Some((Instant::now(), list));
        changed
    }

    /// The list kept is stale (tests).
    #[cfg(test)]
    pub(crate) fn age(&self) {
        if let Some((at, _)) = self.cached.lock().unwrap_or_else(PoisonError::into_inner).as_mut() {
            *at = Instant::now()
                .checked_sub(CLONES_FRESH + Duration::from_secs(1))
                .unwrap_or(*at);
        }
    }
}

/// The clones on this machine: the user's (by path), then Gargouille's own (by path). From
/// memory unless `refresh` asks or none was read yet; stale, read again in the background.
pub(crate) async fn local(shared: &Arc<Shared>, refresh: bool) -> Result<Vec<LocalClone>> {
    let clones = &shared.git.clones;
    if !refresh && let Some((at, list)) = clones.cached() {
        if at.elapsed() >= CLONES_FRESH && !clones.refreshing.swap(true, Ordering::SeqCst) {
            let shared = Arc::clone(shared);
            tokio::spawn(async move {
                {
                    let _reading = shared.git.clones.reading.lock().await;
                    read_again(&shared).await;
                }
                shared.git.clones.refreshing.store(false, Ordering::SeqCst);
            });
        }
        return Ok(list.as_ref().clone());
    }
    let _reading = clones.reading.lock().await;
    // Read meanwhile by another call.
    if !refresh && let Some((_, list)) = clones.cached() {
        return Ok(list.as_ref().clone());
    }
    Ok(read_again(shared).await.as_ref().clone())
}

/// Looks for the clones again and keeps them: published when they changed. Its caller holds
/// the reading lock.
async fn read_again(shared: &Arc<Shared>) -> Arc<Vec<LocalClone>> {
    let list = Arc::new(read(shared).await);
    if shared.git.clones.keep(Arc::clone(&list)) {
        shared.publish_unrecorded(Changed::LocalClones, String::new()).await;
    }
    list
}

/// Looks for the clones: under the roots, then under Gargouille's own root.
async fn read(shared: &Shared) -> Vec<LocalClone> {
    let roots = shared.git.clones.roots.clone();
    let own_root = shared.git.root.join("clones");
    let connections: Vec<String> = shared
        .sources
        .connections
        .iter()
        .map(|config| config.id.clone())
        .collect();
    let found = tokio::task::spawn_blocking(move || {
        let mut mine: Vec<PathBuf> = roots.iter().flat_map(|root| walk(root, Some(CLONE_DEPTH))).collect();
        mine.sort();
        mine.dedup();
        let mut own = Vec::new();
        for connection in connections {
            let under = own_root.join(&connection);
            for path in walk(&under, None) {
                let repository = path.strip_prefix(&under).ok().and_then(|relative| {
                    let parts: Vec<String> = relative
                        .components()
                        .map(|part| part.as_os_str().to_string_lossy().into_owned())
                        .collect();
                    Some(parts.join("/")).filter(|repository| super::valid_repository(repository))
                });
                if let Some(repository) = repository {
                    own.push((path, connection.clone(), repository));
                }
            }
        }
        own.sort();
        (mine, own)
    })
    .await;
    let (mine, own) = found.unwrap_or_else(|error| {
        tracing::warn!("cannot look for clones: {error}");
        (Vec::new(), Vec::new())
    });
    let reached = reached(shared);
    let git = &shared.git.git;
    let mut clones: Vec<LocalClone> = futures::stream::iter(mine)
        .map(|path| {
            let reached = &reached;
            async move {
                let repositories = match remotes(git, &path).await {
                    Ok(remotes) => matched(reached, &remotes),
                    Err(error) => {
                        tracing::debug!(path = %path.display(), "cannot read the clone's remotes: {error}");
                        Vec::new()
                    }
                };
                LocalClone {
                    path,
                    repositories,
                    gargouille: false,
                }
            }
        })
        .buffered(8)
        .collect()
        .await;
    clones.extend(own.into_iter().map(|(path, connection, repository)| LocalClone {
        path,
        repositories: vec![SourceRepository { connection, repository }],
        gargouille: true,
    }));
    clones
}

/// The connections Gargouille's git reaches, with where their repositories are: `(id, base URL)`.
fn reached(shared: &Shared) -> Vec<(String, String)> {
    shared
        .sources
        .connections
        .iter()
        .filter_map(|config| {
            let kind = shared.kinds.iter().find(|kind| kind.id() == config.kind)?;
            Some((config.id.clone(), kind.git_access(config)?.base_url))
        })
        .collect()
}

/// The repositories `remotes` (URLs, in order) are among those of `reached`, each once.
fn matched(reached: &[(String, String)], remotes: &[String]) -> Vec<SourceRepository> {
    let mut repositories = Vec::new();
    for url in remotes {
        for (connection, base_url) in reached {
            if let Some(repository) = repository_at(base_url, url) {
                let found = SourceRepository {
                    connection: connection.clone(),
                    repository,
                };
                if !repositories.contains(&found) {
                    repositories.push(found);
                }
            }
        }
    }
    repositories
}

/// The folders under `root` holding a clone (a `.git` folder), `depth` levels deep at most (any
/// depth: `None`); hidden folders, links and what is inside a clone left out. `root` itself
/// counts.
fn walk(root: &Path, depth: Option<usize>) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![(root.to_path_buf(), 0)];
    while let Some((folder, level)) = folders.pop() {
        if folder.join(".git").is_dir() {
            found.push(folder);
            continue;
        }
        if depth.is_some_and(|depth| level >= depth) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let hidden = entry.file_name().to_string_lossy().starts_with('.');
            // A link is not followed: no loop, no clone found twice.
            if !hidden && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push((entry.path(), level + 1));
            }
        }
    }
    found
}

/// The fetch URLs of the clone at `dir`'s remotes: `origin`'s first, the others by name.
async fn remotes(git: &Git, dir: &Path) -> Result<Vec<String>> {
    let listed = git.output(Run::new(dir, ["remote", "-v"])).await?;
    let mut remotes: Vec<(String, String)> = listed
        .lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once('\t')?;
            let url = rest.strip_suffix(" (fetch)")?;
            Some((name.to_owned(), url.to_owned()))
        })
        .collect();
    remotes.sort_by(|(a, _), (b, _)| (a != "origin", a).cmp(&(b != "origin", b)));
    Ok(remotes.into_iter().map(|(_, url)| url).collect())
}

/// The repository (`acme/widget`) a remote's `url` is under `base_url` (where a connection's
/// repositories are: `https://github.com/`), whatever the URL's form: `https`, `ssh`, scp-like
/// (`git@github.com:acme/widget.git`), `file`; with or without `.git`, a user or a port, the host
/// in any case. `None` when it is not one of its repositories.
pub(crate) fn repository_at(base_url: &str, url: &str) -> Option<String> {
    let base = location(base_url)?;
    let base = if base.ends_with('/') { base } else { format!("{base}/") };
    let at = location(url)?;
    let rest = at.strip_prefix(&base)?.trim_end_matches('/');
    let rest = rest.strip_suffix(".git").unwrap_or(rest);
    super::valid_repository(rest).then(|| rest.to_owned())
}

/// Where a git URL points, as `host/path` (the host in lower case, without a user or a port; the
/// path as given), or a `file` URL's path.
fn location(url: &str) -> Option<String> {
    let url = url.trim();
    let (authority, path) = match url.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => return Some(rest.to_owned()),
        Some((_, rest)) => rest.split_once('/').unwrap_or((rest, "")),
        // scp-like: `[user@]host:path`, no slash before the colon.
        None => {
            let (authority, path) = url.split_once(':')?;
            if authority.contains(['/', '\\']) {
                return None;
            }
            (authority, path.trim_start_matches('/'))
        }
    };
    let host = authority.rsplit('@').next().unwrap_or(authority);
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    };
    if host.is_empty() {
        return None;
    }
    Some(format!("{}/{path}", host.to_ascii_lowercase()))
}

/// What a picker lists: the clones ([`local`]), then the repositories the connections list
/// ([`super::repositories`], read again when `refresh` asks) that no clone is a remote of, each
/// once. A connection whose repositories cannot be listed lists none.
pub(crate) async fn choices(shared: &Arc<Shared>, refresh: bool) -> Result<Vec<RepositoryChoice>> {
    let clones = local(shared, refresh).await?;
    let mut seen: HashSet<(String, String)> = clones
        .iter()
        .flat_map(|clone| &clone.repositories)
        .map(|found| (found.connection.clone(), found.repository.to_lowercase()))
        .collect();
    let mut choices: Vec<RepositoryChoice> = clones.into_iter().map(RepositoryChoice::Cloned).collect();
    for (connection, _) in reached(shared) {
        let listed = match super::repositories(shared, connection.clone(), refresh).await {
            Ok(listed) => listed,
            Err(error) => {
                tracing::debug!(connection, "its repositories are not listed: {error}");
                continue;
            }
        };
        for repository in listed.repositories {
            if seen.insert((connection.clone(), repository.path.to_lowercase())) {
                choices.push(RepositoryChoice::NotCloned {
                    connection: connection.clone(),
                    repository,
                });
            }
        }
    }
    Ok(choices)
}
