//! Git operations on a clone and its worktrees: where a repository's top is, fetching a ref into
//! a local one, adding and removing a worktree, pushing, cloning, the remote-tracking refs. Those
//! talking to a forge take its [`Credentials`].

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::process::{Credentials, Git, Run};
use crate::{Error, Result};

/// The top of the repository `dir` is in, absolute.
pub(crate) async fn top_level(git: &Git, dir: &Path) -> Result<PathBuf> {
    let top = git.output(Run::new(dir, ["rev-parse", "--show-toplevel"])).await?;
    if top.is_empty() {
        return Err(Error::Git(format!("{} is not in a working tree", dir.display())));
    }
    Ok(PathBuf::from(top))
}

/// The ref of `url`'s default branch (`refs/heads/main`), asked to the forge.
pub(crate) async fn default_branch(
    git: &Git,
    dir: &Path,
    url: &str,
    credentials: Option<&Credentials>,
) -> Result<String> {
    let said = git
        .output(Run::new(dir, ["ls-remote", "--symref", "--", url, "HEAD"]).credentials(credentials))
        .await?;
    // `ref: refs/heads/main<TAB>HEAD`
    said.lines()
        .find_map(|line| {
            line.strip_prefix("ref: ")?
                .split_once('\t')?
                .0
                .strip_prefix("refs/heads/")
        })
        .map(|branch| format!("refs/heads/{branch}"))
        .ok_or_else(|| Error::Git("the repository does not say its default branch".into()))
}

/// Fetches `source` of `url` into local ref `destination` of the repository at `dir`: no tags,
/// and no `FETCH_HEAD` (shared by every worktree of a clone).
pub(crate) async fn fetch(
    git: &Git,
    dir: &Path,
    url: &str,
    source: &str,
    destination: &str,
    credentials: Option<&Credentials>,
) -> Result<()> {
    let refspec = format!("+{source}:{destination}");
    git.output(
        Run::new(
            dir,
            [
                "fetch",
                "--quiet",
                "--no-tags",
                "--no-write-fetch-head",
                "--",
                url,
                refspec.as_str(),
            ],
        )
        .credentials(credentials),
    )
    .await?;
    Ok(())
}

/// Adds a worktree of `clone` at `path`, on new branch `branch` at `start` (tracking nothing).
pub(crate) async fn add_worktree(git: &Git, clone: &Path, path: &Path, branch: &str, start: &str) -> Result<()> {
    let args: Vec<OsString> = vec![
        "worktree".into(),
        "add".into(),
        "--quiet".into(),
        "--no-track".into(),
        "-b".into(),
        branch.into(),
        "--".into(),
        path.into(),
        start.into(),
    ];
    git.output(Run::new(clone, args)).await?;
    Ok(())
}

/// Removes worktree `path` of `clone`, unsaved work included, then `branch`: only a worktree
/// under `root`, never the clone itself. A worktree already gone is forgotten.
pub(crate) async fn remove_worktree(
    git: &Git,
    root: &Path,
    clone: &Path,
    path: &Path,
    branch: Option<&str>,
) -> Result<()> {
    let (path, clone) = (std::path::absolute(path), std::path::absolute(clone));
    let (Ok(path), Ok(clone)) = (path, clone) else {
        return Err(Error::Git("a worktree's path cannot be made absolute".into()));
    };
    let under_root = std::path::absolute(root).is_ok_and(|root| path.starts_with(&root) && path != root);
    if !under_root || path == clone || clone.starts_with(&path) {
        return Err(Error::Git(format!(
            "{} is not a worktree Gargouille created: left alone",
            path.display()
        )));
    }
    if path.exists() {
        let args: Vec<OsString> = vec![
            "worktree".into(),
            "remove".into(),
            "--force".into(),
            "--".into(),
            path.into(),
        ];
        git.output(Run::new(&clone, args)).await?;
    } else {
        git.output(Run::new(&clone, ["worktree", "prune"])).await?;
    }
    if let Some(branch) = branch {
        git.output(Run::new(&clone, ["branch", "--quiet", "-D", "--", branch]))
            .await?;
    }
    Ok(())
}

/// Deletes the refs under `prefix` (`refs/gargouille/5/`) of the repository at `dir`.
pub(crate) async fn delete_refs(git: &Git, dir: &Path, prefix: &str) -> Result<()> {
    let refs = git
        .output(Run::new(dir, ["for-each-ref", "--format=%(refname)", "--", prefix]))
        .await?;
    for name in refs.lines().filter(|name| !name.is_empty()) {
        git.output(Run::new(dir, ["update-ref", "-d", "--", name])).await?;
    }
    Ok(())
}

/// Whether `branch` may name a branch.
pub(crate) async fn valid_branch(git: &Git, dir: &Path, branch: &str) -> Result<bool> {
    if branch.starts_with('-') || branch.trim() != branch {
        return Ok(false);
    }
    // The full ref, strictly: `--branch` would expand `@{-1}`.
    let name = format!("refs/heads/{branch}");
    git.status(Run::new(dir, ["check-ref-format", name.as_str()])).await
}

/// Pushes `HEAD` of `dir` to `branch` of `url`: created, or moved forward; never forced, and no
/// hook runs (`--no-verify`).
pub(crate) async fn push(
    git: &Git,
    dir: &Path,
    url: &str,
    branch: &str,
    credentials: Option<&Credentials>,
) -> Result<()> {
    let refspec = format!("HEAD:refs/heads/{branch}");
    git.output(
        Run::new(
            dir,
            [
                "push",
                "--quiet",
                "--no-verify",
                "--porcelain",
                "--",
                url,
                refspec.as_str(),
            ],
        )
        .credentials(credentials),
    )
    .await?;
    Ok(())
}

/// Clones `url` into `path`, which must not exist yet.
pub(crate) async fn clone(git: &Git, url: &str, path: &Path, credentials: Option<&Credentials>) -> Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| Error::Git(format!("{} has no parent", path.display())))?;
    tokio::fs::create_dir_all(parent)
        .await
        .map_err(|error| Error::Git(format!("cannot create {}: {error}", parent.display())))?;
    let args: Vec<OsString> = vec!["clone".into(), "--quiet".into(), "--".into(), url.into(), path.into()];
    git.output(Run::new(parent, args).credentials(credentials)).await?;
    Ok(())
}

/// The remote-tracking refs of the repository at `dir`, by name, with their commit.
pub(crate) async fn remote_refs(git: &Git, dir: &Path) -> Result<BTreeMap<String, String>> {
    let refs = git
        .output(Run::new(
            dir,
            ["for-each-ref", "--format=%(refname) %(objectname)", "refs/remotes/"],
        ))
        .await?;
    Ok(refs
        .lines()
        .filter_map(|line| line.rsplit_once(' '))
        .map(|(name, id)| (name.to_owned(), id.to_owned()))
        .collect())
}

/// The branches whose remote-tracking ref is new or moved from `before` to `after`, by name at
/// their remote (`refs/remotes/origin/fix` is `fix`; a remote's `HEAD` is none), each once, in
/// the order of their refs' names. `remotes` tells where a remote's name ends (it may hold a
/// `/`): the longest that fits.
pub(crate) fn pushed_branches(
    before: &BTreeMap<String, String>,
    after: &BTreeMap<String, String>,
    remotes: &[String],
) -> Vec<String> {
    let mut branches: Vec<String> = Vec::new();
    for (name, id) in after {
        if before.get(name) == Some(id) {
            continue;
        }
        let Some(rest) = name.strip_prefix("refs/remotes/") else {
            continue;
        };
        let branch = remotes
            .iter()
            .filter_map(|remote| rest.strip_prefix(remote.as_str())?.strip_prefix('/'))
            .min_by_key(|branch| branch.len());
        if let Some(branch) = branch
            && branch != "HEAD"
            && !branches.iter().any(|known| known == branch)
        {
            branches.push(branch.to_owned());
        }
    }
    branches
}

/// The remotes of the repository at `dir`.
pub(crate) async fn remotes(git: &Git, dir: &Path) -> Result<Vec<String>> {
    Ok(git
        .output(Run::new(dir, ["remote"]))
        .await?
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect())
}
