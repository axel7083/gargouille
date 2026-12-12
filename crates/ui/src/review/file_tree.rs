//! The files a change touches, as a list or a tree: what you have seen of each, and how much
//! changed. Virtualised, so a change of thousands of files stays fast.

use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

use gpui_kit::component::{ActiveTheme as _, StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Context, ElementId, EventEmitter, FocusHandle, Focusable, KeyDownEvent, MouseButton, Rems, Role, SharedString,
    StyleRefinement, TestSupportExt as _, Window, div,
};

use super::child;
use crate::keyboard;
use crate::navigation::target;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Row, Space, Typography, TypographyExt as _};
use crate::{
    Button, ButtonVariant, Checkbox, Empty, Icon, IconName, IconSize, IconTone, Label, ListBox, ListScroll, Progress,
    ViewSwitch,
};

/// A file a change touches: its path, its lines added and removed, the comments on it, and
/// whether you have seen it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangedFile {
    /// Its path, `/`-separated, from the repository's root.
    pub path: SharedString,
    /// Lines added.
    pub added: usize,
    /// Lines removed.
    pub removed: usize,
    /// Comments on it: threads and replies.
    pub comments: usize,
    /// Whether you marked it viewed.
    pub viewed: bool,
}

impl ChangedFile {
    /// `path`, `added` lines added and `removed` removed; not viewed, no comment.
    pub fn new(path: impl Into<SharedString>, added: usize, removed: usize) -> Self {
        Self {
            path: path.into(),
            added,
            removed,
            comments: 0,
            viewed: false,
        }
    }

    /// The comments on it.
    #[must_use]
    pub fn comments(mut self, comments: usize) -> Self {
        self.comments = comments;
        self
    }

    /// Whether you marked it viewed.
    #[must_use]
    pub fn viewed(mut self, viewed: bool) -> Self {
        self.viewed = viewed;
        self
    }

    /// Its name, after its last `/`.
    #[must_use]
    pub fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }

    /// Its folder, before its last `/`; empty at the root.
    #[must_use]
    pub fn folder(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(folder, _)| folder)
    }
}

/// How a [`FileTree`] shows its files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FileTreeMode {
    /// One row per file, its whole path: what a long review scans quickest.
    List,
    /// In their folders, which fold; a folder with one folder in it is joined to it
    /// (`runtime/task`).
    #[default]
    Tree,
}

/// What a [`FileTree`] tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileTreeEvent {
    /// A file was opened (a click, Enter): show its change.
    Open(SharedString),
    /// A file was marked viewed or not (its box, Space).
    Viewed {
        /// The file's path.
        path: SharedString,
        /// Whether it is viewed now.
        viewed: bool,
    },
}

/// A row of the tree, before folding.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Node {
    /// A folder: its whole path, what it reads (joined folders), and where its subtree ends.
    Folder {
        path: SharedString,
        label: SharedString,
        depth: usize,
        end: usize,
    },
    /// A file, by its index in the files.
    File { file: usize, depth: usize },
}

impl Node {
    fn depth(&self) -> usize {
        match self {
            Self::Folder { depth, .. } | Self::File { depth, .. } => *depth,
        }
    }
}

/// A folder, while the tree is built.
#[derive(Default)]
struct Dir {
    dirs: BTreeMap<String, Dir>,
    files: Vec<usize>,
}

/// The rows of `files` in `mode`, folders first then files, each by name.
fn nodes(files: &[ChangedFile], mode: FileTreeMode) -> Vec<Node> {
    let mut order: Vec<usize> = (0..files.len()).collect();
    order.sort_by(|a, b| files[*a].path.cmp(&files[*b].path));
    if mode == FileTreeMode::List {
        return order.into_iter().map(|file| Node::File { file, depth: 0 }).collect();
    }
    let mut root = Dir::default();
    for file in order {
        let mut dir = &mut root;
        for part in files[file].folder().split('/').filter(|part| !part.is_empty()) {
            dir = dir.dirs.entry(part.to_owned()).or_default();
        }
        dir.files.push(file);
    }
    let mut nodes = Vec::new();
    flatten(&root, "", 0, &mut nodes);
    nodes
}

fn flatten(dir: &Dir, prefix: &str, depth: usize, nodes: &mut Vec<Node>) {
    for (name, sub) in &dir.dirs {
        // A folder holding one folder and no file is joined to it: `runtime/task`.
        let (mut label, mut sub) = (name.clone(), sub);
        while sub.files.is_empty() && sub.dirs.len() == 1 {
            let Some((next, inner)) = sub.dirs.iter().next() else {
                break;
            };
            label = format!("{label}/{next}");
            sub = inner;
        }
        let path = if prefix.is_empty() {
            label.clone()
        } else {
            format!("{prefix}/{label}")
        };
        let at = nodes.len();
        nodes.push(Node::Folder {
            path: path.clone().into(),
            label: label.into(),
            depth,
            end: 0,
        });
        flatten(sub, &path, depth + 1, nodes);
        let end = nodes.len();
        if let Some(Node::Folder { end: slot, .. }) = nodes.get_mut(at) {
            *slot = end;
        }
    }
    nodes.extend(dir.files.iter().map(|file| Node::File { file: *file, depth }));
}

/// What a key or a click asks of the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Effect {
    Open(usize),
    ToggleViewed(usize),
}

/// The tree without gpui: its files, its rows, what is folded and selected.
#[derive(Debug, Default)]
struct Model {
    files: Vec<ChangedFile>,
    mode: FileTreeMode,
    nodes: Vec<Node>,
    /// The folders folded, by path: kept across a switch to the list and back.
    closed: HashSet<SharedString>,
    /// The rows shown: indices into `nodes`.
    visible: Vec<usize>,
    /// The rows shown, as the list's keys.
    keys: Rc<[u64]>,
    /// The row selected, as an index into `nodes`.
    selected: Option<usize>,
}

impl Model {
    fn new(files: Vec<ChangedFile>) -> Self {
        let mut model = Self {
            files,
            ..Self::default()
        };
        model.rebuild();
        model
    }

    /// The node of `path` (a file's or a folder's), if any.
    fn node_of(&self, path: &str) -> Option<usize> {
        self.nodes.iter().position(|node| match node {
            Node::Folder { path: folder, .. } => folder.as_ref() == path,
            Node::File { file, .. } => self.files[*file].path.as_ref() == path,
        })
    }

    fn path_of(&self, node: usize) -> Option<SharedString> {
        Some(match self.nodes.get(node)? {
            Node::Folder { path, .. } => path.clone(),
            Node::File { file, .. } => self.files[*file].path.clone(),
        })
    }

    /// Builds the rows again, keeping the selection on the same path.
    fn rebuild(&mut self) {
        let selected = self.selected.and_then(|node| self.path_of(node));
        self.rebuild_selecting(selected);
    }

    /// Builds the rows of the files now held, selecting `selected` if it is still there.
    fn rebuild_selecting(&mut self, selected: Option<SharedString>) {
        self.nodes = nodes(&self.files, self.mode);
        self.selected = selected.and_then(|path| self.node_of(&path));
        self.refold();
    }

    /// Replaces the files, keeping the selection on the same path if it is still there: the
    /// path is read before the files change, since the rows point into them.
    fn set_files(&mut self, files: Vec<ChangedFile>) {
        let selected = self.selected.and_then(|node| self.path_of(node));
        self.files = files;
        self.rebuild_selecting(selected);
    }

    /// The paths of every file, in the order of the rows: folded folders included.
    fn ordered_paths(&self) -> Vec<SharedString> {
        self.nodes
            .iter()
            .filter_map(|node| match node {
                Node::File { file, .. } => Some(self.files[*file].path.clone()),
                Node::Folder { .. } => None,
            })
            .collect()
    }

    /// Whether a folder shown is open: Collapse all, else Expand all.
    fn any_shown_open(&self) -> bool {
        self.visible.iter().any(|node| self.is_open(*node))
    }

    /// The rows shown, past the folded folders.
    fn refold(&mut self) {
        self.visible.clear();
        let mut at = 0;
        while at < self.nodes.len() {
            self.visible.push(at);
            at = match &self.nodes[at] {
                Node::Folder { path, end, .. } if self.closed.contains(path) => *end,
                _ => at + 1,
            };
        }
        self.keys = self.visible.iter().map(|node| *node as u64).collect();
        // A selection folded away goes to its folder, which is shown.
        if let Some(selected) = self.selected
            && !self.visible.contains(&selected)
        {
            self.selected = self.visible.iter().rev().copied().find(|row| match &self.nodes[*row] {
                Node::Folder { end, .. } => *row < selected && selected < *end,
                Node::File { .. } => false,
            });
        }
    }

    fn is_open(&self, node: usize) -> bool {
        match &self.nodes[node] {
            Node::Folder { path, .. } => !self.closed.contains(path),
            Node::File { .. } => false,
        }
    }

    fn set_open(&mut self, node: usize, open: bool) {
        if let Some(Node::Folder { path, .. }) = self.nodes.get(node) {
            if open {
                self.closed.remove(path);
            } else {
                self.closed.insert(path.clone());
            }
            self.refold();
        }
    }

    fn set_all_open(&mut self, open: bool) {
        if open {
            self.closed.clear();
        } else {
            self.closed = self
                .nodes
                .iter()
                .filter_map(|node| match node {
                    Node::Folder { path, .. } => Some(path.clone()),
                    Node::File { .. } => None,
                })
                .collect();
        }
        self.refold();
    }

    /// The row the selection is on.
    fn selected_row(&self) -> Option<usize> {
        let selected = self.selected?;
        self.visible.iter().position(|node| *node == selected)
    }

    /// The folder `node` is in, if any.
    fn parent(&self, node: usize) -> Option<usize> {
        let depth = self.nodes[node].depth().checked_sub(1)?;
        (0..node)
            .rev()
            .find(|at| matches!(self.nodes[*at], Node::Folder { depth: d, .. } if d == depth))
    }

    /// Clicks `node`: selects it, opens a file or folds or unfolds a folder.
    fn click(&mut self, node: usize) -> Option<Effect> {
        self.selected = Some(node);
        match self.nodes[node] {
            Node::Folder { .. } => {
                let open = self.is_open(node);
                self.set_open(node, !open);
                None
            }
            Node::File { file, .. } => Some(Effect::Open(file)),
        }
    }

    /// What a key does (the WAI-ARIA tree view): whether it took it, and what the owner hears.
    fn key(&mut self, event: &KeyDownEvent) -> (bool, Option<Effect>) {
        let count = self.visible.len();
        if count == 0 {
            return (false, None);
        }
        // Up, Down, Home and End: a list's.
        if keyboard::moves(event).is_some() {
            if let Some(row) = target(event, count, self.selected_row()) {
                self.selected = Some(self.visible[row]);
            }
            return (true, None);
        }
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return (false, None);
        }
        let Some(node) = self.selected else {
            return (false, None);
        };
        let folder = matches!(self.nodes[node], Node::Folder { .. });
        match keystroke.key.as_str() {
            // Right unfolds a folder, then goes into it.
            "right" if folder => {
                if self.is_open(node) {
                    if self
                        .nodes
                        .get(node + 1)
                        .is_some_and(|next| next.depth() > self.nodes[node].depth())
                    {
                        self.selected = Some(node + 1);
                    }
                } else {
                    self.set_open(node, true);
                }
                (true, None)
            }
            // Left folds an open folder, else goes to the folder it is in.
            "left" => {
                if folder && self.is_open(node) {
                    self.set_open(node, false);
                } else if let Some(parent) = self.parent(node) {
                    self.selected = Some(parent);
                }
                (true, None)
            }
            "enter" if !event.is_held => (true, self.click(node)),
            "space" if !event.is_held => match self.nodes[node] {
                Node::File { file, .. } => (true, Some(Effect::ToggleViewed(file))),
                Node::Folder { .. } => (true, self.click(node)),
            },
            _ => (false, None),
        }
    }
}

/// The state of a [`FileTree`]: its files, how it shows them, what is folded and selected. Made
/// by its owner, which hears its [`FileTreeEvent`]s and tells it what changed elsewhere
/// ([`FileTreeState::set_viewed`] when a file is marked viewed in the diff).
pub struct FileTreeState {
    model: Model,
    focus: FocusHandle,
    scroll: ListScroll,
}

impl EventEmitter<FileTreeEvent> for FileTreeState {}

impl std::fmt::Debug for FileTreeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileTreeState")
            .field("files", &self.model.files.len())
            .field("mode", &self.model.mode)
            .finish_non_exhaustive()
    }
}

impl Focusable for FileTreeState {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl FileTreeState {
    /// The tree of `files`, all folders open.
    pub fn new(files: impl IntoIterator<Item = ChangedFile>, cx: &mut App) -> Self {
        Self {
            model: Model::new(files.into_iter().collect()),
            focus: cx.focus_handle().tab_stop(true),
            scroll: ListScroll::new(),
        }
    }

    /// Shows `mode`, the files as a list or a tree.
    #[must_use]
    pub fn with_mode(mut self, mode: FileTreeMode) -> Self {
        self.model.mode = mode;
        self.model.rebuild();
        self
    }

    /// Its files.
    #[must_use]
    pub fn files(&self) -> &[ChangedFile] {
        &self.model.files
    }

    /// Replaces its files (the change was pushed to), keeping what is folded and selected.
    pub fn set_files(&mut self, files: impl IntoIterator<Item = ChangedFile>, cx: &mut Context<Self>) {
        self.model.set_files(files.into_iter().collect());
        cx.notify();
    }

    /// How it shows its files.
    #[must_use]
    pub fn mode(&self) -> FileTreeMode {
        self.model.mode
    }

    /// Shows the files as a list or a tree.
    pub fn set_mode(&mut self, mode: FileTreeMode, cx: &mut Context<Self>) {
        if self.model.mode != mode {
            self.model.mode = mode;
            self.model.rebuild();
            cx.notify();
        }
    }

    /// How many files are viewed.
    #[must_use]
    pub fn viewed_count(&self) -> usize {
        self.model.files.iter().filter(|file| file.viewed).count()
    }

    /// Marks `path` viewed or not, as the owner learnt elsewhere; no event.
    pub fn set_viewed(&mut self, path: &str, viewed: bool, cx: &mut Context<Self>) {
        if let Some(file) = self.model.files.iter_mut().find(|file| file.path.as_ref() == path) {
            file.viewed = viewed;
            cx.notify();
        }
    }

    /// Whether the folder `path` is open; `false` for what is not a folder.
    #[must_use]
    pub fn is_open(&self, path: &str) -> bool {
        self.model.node_of(path).is_some_and(|node| self.model.is_open(node))
    }

    /// Opens or folds the folder `path`.
    pub fn set_open(&mut self, path: &str, open: bool, cx: &mut Context<Self>) {
        if let Some(node) = self.model.node_of(path) {
            self.model.set_open(node, open);
            cx.notify();
        }
    }

    /// Folds every folder.
    pub fn collapse_all(&mut self, cx: &mut Context<Self>) {
        self.model.set_all_open(false);
        cx.notify();
    }

    /// Opens every folder.
    pub fn expand_all(&mut self, cx: &mut Context<Self>) {
        self.model.set_all_open(true);
        cx.notify();
    }

    /// The paths of the rows shown, folders and files, in order.
    #[must_use]
    pub fn visible_paths(&self) -> Vec<SharedString> {
        self.model
            .visible
            .iter()
            .filter_map(|node| self.model.path_of(*node))
            .collect()
    }

    /// The paths of all the files, in the order the tree shows them in its current mode: by
    /// path in a list; in a tree, folders before files at each level, each by name. The files
    /// in folded folders are in it too, where they would show. For the tree's owner to show
    /// the change ([`ReviewDiffState`](super::ReviewDiffState)) in the same order.
    ///
    /// The order of the files it holds: give it the change's files first
    /// ([`set_files`](Self::set_files)), then read it.
    #[must_use]
    pub fn ordered_paths(&self) -> Vec<SharedString> {
        self.model.ordered_paths()
    }

    /// The path of the row selected (a file's or a folder's).
    #[must_use]
    pub fn selected(&self) -> Option<SharedString> {
        self.model.selected.and_then(|node| self.model.path_of(node))
    }

    /// Selects the file `path` (the one the diff shows), opening the folders it is in, and
    /// scrolls to it.
    pub fn select(&mut self, path: &str, cx: &mut Context<Self>) {
        let Some(node) = self.model.node_of(path) else {
            return;
        };
        let mut parent = self.model.parent(node);
        while let Some(folder) = parent {
            if let Node::Folder { path, .. } = &self.model.nodes[folder] {
                self.model.closed.remove(path);
            }
            parent = self.model.parent(folder);
        }
        self.model.selected = Some(node);
        self.model.refold();
        self.reveal();
        cx.notify();
    }

    fn reveal(&self) {
        if let Some(row) = self.model.selected_row() {
            self.scroll.reveal(row);
        }
    }

    fn apply(&mut self, effect: Option<Effect>, cx: &mut Context<Self>) {
        match effect {
            Some(Effect::Open(file)) => cx.emit(FileTreeEvent::Open(self.model.files[file].path.clone())),
            Some(Effect::ToggleViewed(file)) => self.toggle_viewed(file, cx),
            None => {}
        }
        self.reveal();
        cx.notify();
    }

    fn toggle_viewed(&mut self, file: usize, cx: &mut Context<Self>) {
        let file = &mut self.model.files[file];
        file.viewed = !file.viewed;
        cx.emit(FileTreeEvent::Viewed {
            path: file.path.clone(),
            viewed: file.viewed,
        });
        cx.notify();
    }
}

/// The words of a [`FileTree`], translated by its owner: counts too, so each language says
/// them its own way.
#[derive(Clone)]
pub struct FileTreeLabels {
    /// Its title, and the tree's name: "Files".
    pub title: SharedString,
    /// The switch between list and tree: "Show the files as".
    pub show_as: SharedString,
    /// The switch's list: "List".
    pub list: SharedString,
    /// The switch's tree: "Tree".
    pub tree: SharedString,
    /// "Collapse all".
    pub collapse_all: SharedString,
    /// "Expand all".
    pub expand_all: SharedString,
    /// The bar of the files viewed: "Files viewed".
    pub progress: SharedString,
    /// With no file: "No changed files".
    pub empty: SharedString,
    /// Under it: "This change touches no file."
    pub empty_description: SharedString,
    /// Read after a viewed file's path: "viewed".
    pub file_viewed: SharedString,
    /// How many files are viewed, of how many: "2 of 4 viewed".
    pub viewed: Rc<dyn Fn(usize, usize) -> SharedString>,
    /// A file's comments, read after its lines: "1 comment", "5 comments".
    pub comments: Rc<dyn Fn(usize) -> SharedString>,
    /// A file's box, given its path: "Viewed tokio/src/lib.rs".
    pub mark_viewed: Rc<dyn Fn(&str) -> SharedString>,
}

impl std::fmt::Debug for FileTreeLabels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileTreeLabels")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// The files a change touches, as a tree of folders or a list: per file whether you viewed it
/// (a box), its comments and its lines added and removed; above them how many you viewed, the
/// switch between list and tree, and Collapse all and Expand all.
///
/// One tab stop, the WAI-ARIA [tree view](https://www.w3.org/WAI/ARIA/apg/patterns/treeview/):
/// Up and Down move, Home and End go to the ends, Right unfolds a folder then goes into it,
/// Left folds it or goes to its folder, Enter opens a file (or folds a folder), Space marks a
/// file viewed. Its rows are drawn only when visible, so thousands of files stay fast. Its
/// state is a [`FileTreeState`], kept by its owner.
#[derive(IntoElement)]
pub struct FileTree {
    id: ElementId,
    state: gpui_kit::Entity<FileTreeState>,
    labels: Rc<FileTreeLabels>,
    style: StyleRefinement,
}

impl FileTree {
    /// The tree `state` holds, in `labels`' words.
    pub fn new(id: impl Into<ElementId>, state: &gpui_kit::Entity<FileTreeState>, labels: FileTreeLabels) -> Self {
        Self {
            id: id.into(),
            state: state.clone(),
            labels: Rc::new(labels),
            style: StyleRefinement::default(),
        }
    }
}

impl Styled for FileTree {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for FileTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileTree").field("id", &self.id).finish_non_exhaustive()
    }
}

/// The indent of a row at `depth`.
fn indent(depth: usize) -> Rems {
    #[expect(clippy::cast_precision_loss, reason = "a tree is not millions of folders deep")]
    Rems(Space::Md.rems().0 * depth as f32)
}

/// A folder's row: its chevron, its icon, its name.
fn folder_row(
    id: &ElementId,
    model: &Model,
    node: usize,
    path: &SharedString,
    label: &SharedString,
    depth: usize,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let open = model.is_open(node);
    div()
        .id(child(id, path.clone()))
        .role(Role::TreeItem)
        .aria_label(path.clone())
        .aria_level(depth + 1)
        .aria_expanded(open)
        .pl(indent(depth))
        .child(
            Icon::new(if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            })
            .size(IconSize::Sm)
            .tone(IconTone::Muted),
        )
        .child(
            Icon::new(if open { IconName::FolderOpen } else { IconName::Folder })
                .size(IconSize::Sm)
                .tone(IconTone::Muted),
        )
        .child(
            Label::new(label.clone())
                .id(child(id, format!("{path}/name")))
                .typography(Typography::Sm)
                .truncate()
                .min_w_0()
                .flex_1(),
        )
}

/// A file's row: its box (viewed), its name, its comments and its lines added and removed.
fn file_row(
    id: &ElementId,
    state: &gpui_kit::Entity<FileTreeState>,
    model: &Model,
    file_index: usize,
    depth: usize,
    labels: &FileTreeLabels,
    cx: &App,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let theme = cx.theme();
    let file = &model.files[file_index];
    let list = model.mode == FileTreeMode::List;
    let path = file.path.clone();
    let viewed_state = state.clone();
    let comments = (file.comments > 0).then(|| {
        div()
            .flex()
            .items_center()
            .gap(Space::Xxs)
            .child(
                Icon::new(IconName::MessageSquare)
                    .size(IconSize::Sm)
                    .tone(IconTone::Muted),
            )
            .child(
                Label::new(file.comments.to_string())
                    .id(child(id, format!("{path}/comments")))
                    .typography(Typography::Xs)
                    .muted(true),
            )
    });
    // Its path, whether it is viewed, its lines, its comments: "harness.rs, viewed, +10 −6,
    // 1 comment", in the owner's words.
    let mut said = vec![file.path.clone()];
    if file.viewed {
        said.push(labels.file_viewed.clone());
    }
    said.push(format!("+{} −{}", file.added, file.removed).into());
    if file.comments > 0 {
        said.push((labels.comments)(file.comments));
    }
    let said = said.join(", ");
    div()
        .id(child(id, path.clone()))
        .role(Role::TreeItem)
        .aria_label(said)
        .aria_level(depth + 1)
        // A file lines up with the folders' names, past their chevron.
        .pl(Rems(indent(depth).0 + if list { 0. } else { Space::Lg.rems().0 }))
        .child(
            // Its own click: the row's (opening the file) does not follow it.
            div()
                .flex_shrink_0()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    Checkbox::new(child(id, format!("{path}/viewed")), "")
                        .accessible_label((labels.mark_viewed)(&path))
                        .size(ControlSize::Sm)
                        .tab_stop(false)
                        .checked(file.viewed)
                        .flex_shrink_0()
                        .on_change(move |_, _, cx| {
                            viewed_state.update(cx, |state, cx| state.toggle_viewed(file_index, cx));
                        }),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_baseline()
                .gap(Space::Xs)
                .overflow_hidden()
                .child(
                    Label::new(file.name().to_owned())
                        .id(child(id, format!("{path}/name")))
                        .typography(Typography::Sm)
                        .truncate()
                        .min_w_0(),
                )
                .when(list && !file.folder().is_empty(), |line| {
                    line.child(
                        Label::secondary(file.folder().to_owned())
                            .id(child(id, format!("{path}/folder")))
                            .typography(Typography::Xs)
                            .truncate()
                            .min_w_0()
                            // Its basis is nothing: the folder gives way before the name.
                            .flex_1(),
                    )
                }),
        )
        .children(comments.map(|comments| comments.flex_shrink_0()))
        .child(
            Label::new(format!("+{}", file.added))
                .id(child(id, format!("{path}/added")))
                .typography(Typography::Xs)
                .text_color(theme.success)
                .flex_shrink_0(),
        )
        .child(
            Label::new(format!("−{}", file.removed))
                .id(child(id, format!("{path}/removed")))
                .typography(Typography::Xs)
                .text_color(theme.danger)
                .flex_shrink_0(),
        )
}

/// A row: a folder or a file.
fn row(
    id: &ElementId,
    state: &gpui_kit::Entity<FileTreeState>,
    node: usize,
    focused: bool,
    labels: &FileTreeLabels,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::AnyElement {
    let model = &state.read(cx).model;
    let theme = cx.theme();
    let (hover, active) = (theme.list_hover, theme.list_active);
    let selected = model.selected == Some(node);
    let height = cx.density().row_height(Row::OneLine);
    let base = match &model.nodes[node] {
        Node::Folder { path, label, depth, .. } => folder_row(id, model, node, path, label, *depth),
        Node::File { file, depth } => file_row(id, state, model, *file, *depth, labels, cx),
    };
    let click = state.clone();
    base.test_support()
        .aria_selected(selected)
        .h(height)
        .w_full()
        .overflow_hidden()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .pr(Space::Sm)
        .rounded(Radius::Md.get(cx))
        .cursor_pointer()
        .hover(move |row| row.bg(hover))
        .when(selected, |row| row.bg(active))
        .when(selected && focused, |row| row.focus_ring_style(window, cx))
        .on_click(move |_, _, cx| {
            click.update(cx, |state, cx| {
                let effect = state.model.click(node);
                state.apply(effect, cx);
            });
        })
        .into_any_element()
}

impl FileTree {
    /// Its head: the title, how many files are viewed, the switch, Collapse or Expand all.
    fn header(&self, cx: &App) -> gpui_kit::Div {
        let state = self.state.read(cx);
        let (count, viewed, mode) = (state.model.files.len(), state.viewed_count(), state.model.mode);
        let has_folders = state.model.nodes.iter().any(|node| matches!(node, Node::Folder { .. }));
        // A folder shown open: Collapse all; all folded: Expand all.
        let any_open = state.model.any_shown_open();
        let id = &self.id;
        let switch = {
            let state = self.state.clone();
            ViewSwitch::new(child(id, "mode"), self.labels.show_as.clone())
                .view(self.labels.list.clone())
                .view(self.labels.tree.clone())
                .size(ControlSize::Sm)
                .selected(usize::from(mode == FileTreeMode::Tree))
                .on_select(move |index, _, cx| {
                    let mode = if *index == 0 {
                        FileTreeMode::List
                    } else {
                        FileTreeMode::Tree
                    };
                    state.update(cx, |state, cx| state.set_mode(mode, cx));
                })
        };
        let fold = |name: &'static str, icon, label: SharedString, open: bool| {
            let state = self.state.clone();
            Button::icon(child(id, name), icon, label.clone())
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .tooltip(label)
                .on_click(move |_, _, cx| {
                    state.update(cx, |state, cx| {
                        if open {
                            state.expand_all(cx);
                        } else {
                            state.collapse_all(cx);
                        }
                    });
                })
        };
        div()
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(Space::Xs)
                    .flex_1()
                    .min_w_0()
                    .child(
                        Label::new(self.labels.title.clone())
                            .id(child(id, "title"))
                            .font_weight(gpui_kit::FontWeight::MEDIUM),
                    )
                    .child(
                        Label::secondary((self.labels.viewed)(viewed, count))
                            .id(child(id, "viewed"))
                            .typography(Typography::Sm)
                            .truncate(),
                    ),
            )
            .child(switch)
            .when(mode == FileTreeMode::Tree && has_folders, |header| {
                header.child(if any_open {
                    fold(
                        "collapse-all",
                        IconName::ChevronsDownUp,
                        self.labels.collapse_all.clone(),
                        false,
                    )
                } else {
                    fold(
                        "expand-all",
                        IconName::ChevronsUpDown,
                        self.labels.expand_all.clone(),
                        true,
                    )
                })
            })
    }
}

impl RenderOnce for FileTree {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = self.state.read(cx);
        let (count, viewed, rows) = (state.model.files.len(), state.viewed_count(), state.model.visible.len());
        let row_keys = state.model.keys.clone();
        let (focus, scroll) = (state.focus.clone(), state.scroll.clone());
        let focused = focus.is_focused(window) && window.last_input_was_keyboard();
        let selected = state.model.selected_row();
        let header = self.header(cx);
        let id = self.id;
        #[expect(clippy::cast_precision_loss, reason = "a count of files, far below 2^23")]
        let progress = if count == 0 {
            0.
        } else {
            viewed as f32 * 100. / count as f32
        };
        let list = if count == 0 {
            Empty::new(child(&id, "empty"), IconName::FileDiff, self.labels.empty.clone())
                .description(self.labels.empty_description.clone())
                .into_any_element()
        } else {
            let (rows_state, rows_id, rows_labels) = (self.state.clone(), id.clone(), self.labels.clone());
            let keys = self.state.clone();
            // A list of its rows, as a tree: Left and Right, Enter and Space are the tree's.
            ListBox::new(child(&id, "tree"), self.labels.title.clone())
                .tree()
                .focus(&focus)
                .selected(selected)
                .on_key(move |event, _, cx| {
                    keys.update(cx, |state, cx| {
                        let (took, effect) = state.model.key(event);
                        if took {
                            state.apply(effect, cx);
                        }
                        took
                    })
                })
                .rows(rows, move |at, window, cx| {
                    let node = rows_state.read(cx).model.visible.get(at).copied();
                    node.map_or_else(
                        || div().into_any_element(),
                        |node| row(&rows_id, &rows_state, node, focused, &rows_labels, window, cx),
                    )
                })
                .row_keys(row_keys)
                .track_scroll(&scroll)
                .row_height(cx.density().row_height(Row::OneLine).to_pixels(window.rem_size()))
                .flex_1()
                .min_h_0()
                .into_any_element()
        };
        div()
            .id(id.clone())
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .min_h_0()
            .child(header)
            .child(Progress::new(child(&id, "progress"), self.labels.progress.clone()).value(progress))
            .child(list)
            .refine_style(&self.style)
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::Keystroke;

    use super::*;

    fn key(source: &'static str) -> KeyDownEvent {
        KeyDownEvent {
            keystroke: Keystroke::parse(source).expect("a keystroke"),
            is_held: false,
            prefer_character_input: false,
        }
    }

    fn tokio() -> Model {
        Model::new(vec![
            ChangedFile::new("tokio/tests/task_local_set.rs", 47, 0),
            ChangedFile::new("tokio/src/runtime/task/harness.rs", 10, 6).comments(1),
            ChangedFile::new("tokio/src/runtime/task/mod.rs", 1, 0).viewed(true),
            ChangedFile::new("tokio/src/task/local.rs", 8, 3).comments(5),
        ])
    }

    fn shown(model: &Model) -> Vec<String> {
        model
            .visible
            .iter()
            .map(|node| match &model.nodes[*node] {
                Node::Folder { label, depth, .. } => format!("{}{label}/", "  ".repeat(*depth)),
                Node::File { file, depth } => format!("{}{}", "  ".repeat(*depth), model.files[*file].name()),
            })
            .collect()
    }

    fn selected(model: &Model) -> Option<String> {
        model
            .selected
            .and_then(|node| model.path_of(node))
            .map(|path| path.to_string())
    }

    #[test]
    fn folders_come_first_and_a_folder_of_one_folder_is_joined_to_it() {
        assert_eq!(
            shown(&tokio()),
            [
                "tokio/",
                "  src/",
                "    runtime/task/",
                "      harness.rs",
                "      mod.rs",
                "    task/",
                "      local.rs",
                "  tests/",
                "    task_local_set.rs",
            ]
        );
    }

    #[test]
    fn the_list_is_every_file_by_path() {
        let mut model = tokio();
        model.mode = FileTreeMode::List;
        model.rebuild();
        assert_eq!(shown(&model), ["harness.rs", "mod.rs", "local.rs", "task_local_set.rs"]);
    }

    #[test]
    fn the_files_order_is_the_rows_order_in_both_modes_folded_folders_included() {
        let mut model = Model::new(vec![
            ChangedFile::new("zz.rs", 1, 0),
            ChangedFile::new("src/a.rs", 1, 0),
            ChangedFile::new("README.md", 1, 0),
            ChangedFile::new("src/z/b.rs", 1, 0),
            // A folder of one folder, joined to it: `docs/api`.
            ChangedFile::new("docs/api/c.md", 1, 0),
        ]);
        model.set_all_open(false);
        assert_eq!(
            model.ordered_paths(),
            ["docs/api/c.md", "src/z/b.rs", "src/a.rs", "README.md", "zz.rs"],
            "in a tree, folders before files at each level, each by name"
        );
        // Everything open, it is the files' rows as shown.
        let shown_files = |model: &Model| -> Vec<SharedString> {
            model
                .visible
                .iter()
                .filter_map(|node| match &model.nodes[*node] {
                    Node::File { file, .. } => Some(model.files[*file].path.clone()),
                    Node::Folder { .. } => None,
                })
                .collect()
        };
        model.set_all_open(true);
        assert_eq!(model.ordered_paths(), shown_files(&model));
        model.mode = FileTreeMode::List;
        model.rebuild();
        assert_eq!(
            model.ordered_paths(),
            ["README.md", "docs/api/c.md", "src/a.rs", "src/z/b.rs", "zz.rs"],
            "in a list, by path"
        );
        assert_eq!(model.ordered_paths(), shown_files(&model));
    }

    #[test]
    fn collapse_all_shows_the_top_folders_and_expand_all_everything() {
        let mut model = tokio();
        model.set_all_open(false);
        assert_eq!(shown(&model), ["tokio/"]);
        model.set_all_open(true);
        assert_eq!(shown(&model).len(), 9);
    }

    #[test]
    fn a_selection_folded_away_goes_to_its_folder() {
        let mut model = tokio();
        model.selected = model.node_of("tokio/src/task/local.rs");
        let task = model.node_of("tokio/src/task").expect("a folder");
        model.set_open(task, false);
        assert_eq!(selected(&model).as_deref(), Some("tokio/src/task"));
        model.set_all_open(false);
        assert_eq!(selected(&model).as_deref(), Some("tokio"));
    }

    #[test]
    fn the_arrows_move_fold_and_go_in_and_out() {
        let mut model = tokio();
        assert_eq!(model.key(&key("down")), (true, None));
        assert_eq!(
            selected(&model).as_deref(),
            Some("tokio"),
            "nothing selected: the first"
        );
        model.key(&key("left"));
        assert_eq!(shown(&model), ["tokio/"], "Left folds an open folder");
        model.key(&key("right"));
        assert_eq!(shown(&model).len(), 9, "Right unfolds it");
        model.key(&key("right"));
        assert_eq!(selected(&model).as_deref(), Some("tokio/src"), "then goes into it");
        model.key(&key("end"));
        assert_eq!(selected(&model).as_deref(), Some("tokio/tests/task_local_set.rs"));
        model.key(&key("down"));
        assert_eq!(
            selected(&model).as_deref(),
            Some("tokio/tests/task_local_set.rs"),
            "the last stays"
        );
        model.key(&key("left"));
        assert_eq!(
            selected(&model).as_deref(),
            Some("tokio/tests"),
            "Left on a file: its folder"
        );
        model.key(&key("home"));
        assert_eq!(selected(&model).as_deref(), Some("tokio"));
        assert_eq!(model.key(&key("ctrl-down")), (false, None), "a shortcut");
    }

    #[test]
    fn enter_opens_a_file_and_space_marks_it_viewed() {
        let mut model = tokio();
        model.selected = model.node_of("tokio/src/runtime/task/harness.rs");
        let harness = model.files.iter().position(|file| file.name() == "harness.rs");
        assert_eq!(model.key(&key("enter")), (true, harness.map(Effect::Open)));
        assert_eq!(model.key(&key("space")), (true, harness.map(Effect::ToggleViewed)));
        model.key(&key("left"));
        assert_eq!(model.key(&key("enter")), (true, None), "Enter on a folder folds it");
        assert_eq!(shown(&model).len(), 7);
    }

    #[test]
    fn the_selection_keeps_its_path_across_a_switch_to_the_list() {
        let mut model = tokio();
        model.selected = model.node_of("tokio/src/task/local.rs");
        model.mode = FileTreeMode::List;
        model.rebuild();
        assert_eq!(selected(&model).as_deref(), Some("tokio/src/task/local.rs"));
    }

    #[test]
    fn new_files_keep_the_selection_by_path_or_drop_it() {
        let mut model = tokio();
        model.selected = model.node_of("tokio/tests/task_local_set.rs");
        // Fewer files, in another order: the rows pointed into the old ones.
        model.set_files(vec![
            ChangedFile::new("tokio/tests/task_local_set.rs", 47, 0),
            ChangedFile::new("tokio/src/task/local.rs", 8, 3),
        ]);
        assert_eq!(selected(&model).as_deref(), Some("tokio/tests/task_local_set.rs"));
        model.set_files(Vec::new());
        assert_eq!(selected(&model), None);
    }

    #[test]
    fn folding_the_top_folder_offers_expand_all() {
        let mut model = tokio();
        assert!(model.any_shown_open());
        let top = model.node_of("tokio").expect("a folder");
        model.set_open(top, false);
        assert!(!model.any_shown_open(), "its subfolders are open but not shown");
        let keys: Vec<u64> = model.visible.iter().map(|node| *node as u64).collect();
        assert_eq!(*model.keys, *keys, "the list's keys follow the rows shown");
    }

    #[test]
    fn thousands_of_files_build_quickly() {
        let files: Vec<ChangedFile> = (0..5000)
            .map(|at| ChangedFile::new(format!("crates/c{}/src/m{}/f{at}.rs", at % 40, at % 7), 1, 1))
            .collect();
        let mut model = Model::new(files);
        assert_eq!(model.visible.len(), 5000 + 1 + 40 + 40 * 7);
        model.set_all_open(false);
        assert_eq!(model.visible.len(), 1);
    }
}
