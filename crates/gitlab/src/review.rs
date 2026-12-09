//! A merge request's changes for its review: its commits, the diffs of a range of them, and the
//! discussions on its lines.

use gargouille_model::{
    ChangeCommit, ChangeRange, ChangedFile, Changes, Comment, FileStatus, FilesLeftOut, ReviewThread, Side, Timestamp,
    bound_patches, count_lines, is_commit_id,
};
use gargouille_source::http::{Request, Response, Transport};
use gargouille_source::{Error, Result};
use serde::Deserialize;

use crate::project_id;

/// Pages of 100 diffs read at most: 1 000 files.
const FILE_PAGES: usize = 10;
/// Pages of 100 commits read at most.
const COMMIT_PAGES: usize = 3;
/// Pages of 100 discussions read at most.
const DISCUSSION_PAGES: usize = 10;

/// The changes of merge request `iid` of `project` over `range`.
pub(crate) async fn changes(
    transport: &dyn Transport,
    project: &str,
    iid: u64,
    range: &ChangeRange,
) -> Result<Changes> {
    if let ChangeRange::Commits { first, last } = range
        && !(is_commit_id(first) && is_commit_id(last))
    {
        return Err(Error::Other("not a commit id".to_owned()));
    }
    let project = format!("/projects/{}", project_id(project));
    let request = format!("{project}/merge_requests/{iid}");
    let hundred = |path: String| Request::get(path).query("per_page", "100");
    let (merge_request, (mut commits, _), (discussions, _)) = futures::try_join!(
        get::<MergeRequest>(transport, Request::get(request.clone())),
        pages::<CommitEntry>(transport, hundred(format!("{request}/commits")), COMMIT_PAGES),
        pages::<Discussion>(transport, hundred(format!("{request}/discussions")), DISCUSSION_PAGES),
    )?;
    // GitLab lists them newest first.
    commits.reverse();
    let refs = merge_request.diff_refs.unwrap_or_default();
    let (base, (diffs, more)) = match range {
        ChangeRange::All => (
            refs.base_sha.clone(),
            pages::<Diff>(transport, hundred(format!("{request}/diffs")), FILE_PAGES).await?,
        ),
        ChangeRange::Commits { first, last } => {
            if ![first, last]
                .iter()
                .all(|sha| commits.iter().any(|commit| commit.id == **sha))
            {
                return Err(Error::NotFound);
            }
            let commit: Commit = get(transport, Request::get(format!("{project}/repository/commits/{first}"))).await?;
            let parent = commit.parent_ids.into_iter().next().ok_or(Error::NotFound)?;
            if !is_commit_id(&parent) {
                return Err(Error::NotFound);
            }
            let diffs = if first == last {
                pages::<Diff>(
                    transport,
                    hundred(format!("{project}/repository/commits/{first}/diff")),
                    FILE_PAGES,
                )
                .await?
            } else {
                let compared: Compared = get(
                    transport,
                    Request::get(format!("{project}/repository/compare"))
                        .query("from", parent.clone())
                        .query("to", last.clone()),
                )
                .await?;
                (compared.diffs, false)
            };
            (parent, diffs)
        }
    };
    let read = diffs.len();
    let mut files: Vec<ChangedFile> = diffs.into_iter().map(Diff::changed).collect();
    bound_patches(&mut files);
    // "1000+" when GitLab stopped counting: no total then.
    let total = merge_request.changes_count.parse::<u32>().ok();
    let files_left_out = more.then(|| FilesLeftOut {
        total: total.filter(|&total| usize::try_from(total).is_ok_and(|total| total > read)),
    });
    let head = refs.head_sha;
    Ok(Changes {
        base,
        threads: discussions
            .into_iter()
            .filter_map(|discussion| discussion.thread(&head))
            .collect(),
        head,
        commits: commits.into_iter().map(CommitEntry::commit).collect(),
        files,
        files_left_out,
    })
}

async fn get<T: serde::de::DeserializeOwned>(transport: &dyn Transport, request: Request) -> Result<T> {
    transport.send(request).await?.json()
}

/// The entries of up to `max` pages of a list, and whether more pages follow.
async fn pages<T: serde::de::DeserializeOwned>(
    transport: &dyn Transport,
    first: Request,
    max: usize,
) -> Result<(Vec<T>, bool)> {
    let mut response: Response = transport.send(first).await?;
    let mut all: Vec<T> = response.json()?;
    for _ in 1..max {
        let Some(next) = response.next_page() else {
            return Ok((all, false));
        };
        response = transport.send(Request::get(next)).await?;
        all.extend(response.json::<Vec<T>>()?);
    }
    Ok((all, response.next_page().is_some()))
}

#[derive(Debug, Deserialize)]
struct MergeRequest {
    diff_refs: Option<DiffRefs>,
    #[serde(default)]
    changes_count: String,
}

#[derive(Debug, Default, Deserialize)]
struct DiffRefs {
    #[serde(default)]
    base_sha: String,
    #[serde(default)]
    head_sha: String,
}

#[derive(Debug, Deserialize)]
struct CommitEntry {
    id: String,
    #[serde(default)]
    title: String,
    author_name: Option<String>,
    authored_date: Option<String>,
    created_at: Option<String>,
}

impl CommitEntry {
    fn commit(self) -> ChangeCommit {
        ChangeCommit {
            sha: self.id,
            title: self.title,
            author: self.author_name,
            at: self
                .authored_date
                .or(self.created_at)
                .as_deref()
                .and_then(Timestamp::parse),
        }
    }
}

#[derive(Debug, Deserialize)]
struct Commit {
    #[serde(default)]
    parent_ids: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct Compared {
    #[serde(default)]
    diffs: Vec<Diff>,
}

#[derive(Debug, Deserialize)]
#[allow(
    clippy::struct_excessive_bools,
    clippy::struct_field_names,
    reason = "a diff's fields, as GitLab names them"
)]
struct Diff {
    old_path: String,
    new_path: String,
    #[serde(default)]
    new_file: bool,
    #[serde(default)]
    renamed_file: bool,
    #[serde(default)]
    deleted_file: bool,
    #[serde(default)]
    diff: String,
    #[serde(default)]
    too_large: Option<bool>,
}

impl Diff {
    fn changed(self) -> ChangedFile {
        let status = if self.new_file {
            FileStatus::Added
        } else if self.deleted_file {
            FileStatus::Removed
        } else if self.renamed_file {
            FileStatus::Renamed
        } else {
            FileStatus::Modified
        };
        let (added, removed) = count_lines(&self.diff);
        // Collapsed, too large or binary: GitLab sends no diff.
        let shown = !self.diff.is_empty() && self.too_large != Some(true);
        ChangedFile {
            path: if status == FileStatus::Removed {
                self.old_path.clone()
            } else {
                self.new_path
            },
            old_path: (status == FileStatus::Renamed).then_some(self.old_path),
            status,
            added,
            removed,
            patch: shown.then_some(self.diff),
        }
    }
}

#[derive(Debug, Deserialize)]
struct Discussion {
    id: String,
    #[serde(default)]
    notes: Vec<Note>,
}

#[derive(Debug, Deserialize)]
struct Note {
    #[serde(rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    system: bool,
    #[serde(default)]
    resolved: bool,
    #[serde(default)]
    body: String,
    author: Option<Author>,
    created_at: Option<String>,
    position: Option<Position>,
}

#[derive(Debug, Deserialize)]
struct Author {
    username: String,
    #[serde(default)]
    bot: bool,
}

#[derive(Debug, Deserialize)]
struct Position {
    old_path: Option<String>,
    new_path: Option<String>,
    old_line: Option<u32>,
    new_line: Option<u32>,
    head_sha: Option<String>,
    line_range: Option<LineRange>,
}

#[derive(Debug, Deserialize)]
struct LineRange {
    start: Option<LinePoint>,
}

#[derive(Debug, Deserialize)]
struct LinePoint {
    old_line: Option<u32>,
    new_line: Option<u32>,
}

impl Discussion {
    /// The thread it is when it starts on a line of the diff; given on another head than
    /// `head`, outdated.
    fn thread(self, head: &str) -> Option<ReviewThread> {
        let first = self.notes.first()?;
        if first.kind.as_deref() != Some("DiffNote") {
            return None;
        }
        let position = first.position.as_ref()?;
        let (side, line, path) = match position.new_line {
            Some(line) => (Side::New, line, position.new_path.as_ref()),
            None => (Side::Old, position.old_line?, position.old_path.as_ref()),
        };
        let path = path.or(position.new_path.as_ref())?.clone();
        let start_line = position
            .line_range
            .as_ref()
            .and_then(|range| range.start.as_ref())
            .and_then(|start| match side {
                Side::New => start.new_line,
                Side::Old => start.old_line,
            })
            .filter(|&start| start != line);
        let outdated = position.head_sha.as_deref().is_some_and(|sha| sha != head);
        let resolved = first.resolved;
        Some(ReviewThread {
            id: self.id,
            path,
            side,
            line: Some(line),
            start_line,
            outdated,
            resolved,
            comments: self
                .notes
                .into_iter()
                .filter(|note| !note.system)
                .map(|note| Comment {
                    author_is_bot: note.author.as_ref().is_some_and(|author| author.bot),
                    author: note.author.map_or_else(String::new, |author| author.username),
                    body: note.body,
                    at: note
                        .created_at
                        .as_deref()
                        .and_then(Timestamp::parse)
                        .unwrap_or(Timestamp(0)),
                })
                .collect(),
        })
    }
}
