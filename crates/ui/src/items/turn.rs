//! The parts of an agent's turn, from the agent model: tool calls as [`TraceLine`]s, a plan, a
//! permission to give. One place where a tool's kind becomes an icon and its status a line's.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gargouille_model::Container;
use gargouille_model::agent::{PermissionKind, PlanEntry, PlanStatus, ToolCall, ToolContent, ToolKind, ToolStatus};
use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, ClickEvent, Div, ElementId, FontWeight, Hsla, Role, ScrollHandle, SharedString, TestSupportExt as _, Window,
    div,
};

use super::{LineStatus, TraceLine};
use crate::navigation::rows_scrollbar;
use crate::tokens::{ControlSize, Radius, ScrollbarWidth, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, Change, DiffStat, Label, Markdown, change};

/// The icon of a tool of `kind`.
#[must_use]
pub fn tool_icon(kind: ToolKind) -> IconName {
    match kind {
        ToolKind::Read => IconName::FileText,
        ToolKind::Edit => IconName::FilePen,
        ToolKind::Delete => IconName::Trash,
        ToolKind::Move => IconName::ArrowRightLeft,
        ToolKind::Search => IconName::Search,
        ToolKind::Execute => IconName::SquareTerminal,
        ToolKind::Think => IconName::Brain,
        ToolKind::Fetch => IconName::Globe,
        ToolKind::SwitchMode => IconName::Repeat,
        ToolKind::Other => IconName::Wrench,
    }
}

impl From<ToolStatus> for LineStatus {
    fn from(status: ToolStatus) -> Self {
        match status {
            ToolStatus::Pending => Self::Pending,
            ToolStatus::InProgress => Self::Running,
            ToolStatus::Paused => Self::Paused,
            ToolStatus::Completed => Self::Done,
            ToolStatus::Failed => Self::Failed,
            ToolStatus::Cancelled => Self::Cancelled,
        }
    }
}

impl TraceLine {
    /// A tool call as the agent reported it: its kind's icon, its title, the files it touches;
    /// folded under it, the command it runs, its words and the files it changes. References in
    /// its words are read in `home`, the conversation's repository.
    pub fn tool_call(id: impl Into<ElementId>, call: &ToolCall, home: Option<&Container>) -> Self {
        let id = id.into();
        let status = call.status.map_or(LineStatus::Pending, LineStatus::from);
        let command = (call.kind == Some(ToolKind::Execute))
            .then(|| call.raw_input.as_deref().and_then(command_of))
            .flatten();
        let title = call.title.clone().or_else(|| command.clone()).unwrap_or_default();
        let mut line = TraceLine::new(id.clone(), title, status).icon(tool_icon(call.kind.unwrap_or(ToolKind::Other)));
        let files: Vec<String> = call
            .locations
            .iter()
            .flatten()
            .map(|location| {
                let name = file_name(&location.path);
                location.line.map_or(name.clone(), |line| format!("{name}:{line}"))
            })
            .collect();
        if !files.is_empty() {
            line = line.description(files.join(", "));
        }
        // What it gave, as shown: its words, and each file it changed; a patch is read only once
        // shown (`ToolDetail`).
        let parts: Vec<Part> = call
            .content
            .iter()
            .flatten()
            .enumerate()
            .flat_map(|(content_index, content)| match content {
                ToolContent::Text(text) => vec![Part::Text(text.clone().into())],
                ToolContent::Diff {
                    path,
                    old_text,
                    new_text,
                } => vec![Part::Diff {
                    file: file_name(path).into(),
                    path: path.display().to_string().into(),
                    old: old_text.clone().unwrap_or_default().into(),
                    new: new_text.clone().into(),
                }],
                // ACP v2: the files changed and one patch for them all; each file shows its part.
                ToolContent::Changes { changes, patch } => {
                    let patch: Option<SharedString> = patch.as_ref().map(|patch| patch.text.clone().into());
                    changes
                        .iter()
                        .map(|change| Part::Patch {
                            file: file_name(&change.path).into(),
                            path: change.path.clone(),
                            content: content_index,
                            patch: patch.clone(),
                        })
                        .collect()
                }
                // A sub-agent's session is shown through the sub-agent, not inside the call.
                ToolContent::Session(_) | ToolContent::Terminal(_) | ToolContent::Other => Vec::new(),
            })
            .collect();
        if command.is_some() || !parts.is_empty() {
            line = line.detail(ToolDetail {
                id,
                command: command.map(SharedString::from),
                parts,
                home: home.cloned(),
            });
        }
        line
    }
}

/// What a tool call gave, under its line.
#[derive(IntoElement)]
struct ToolDetail {
    id: ElementId,
    command: Option<SharedString>,
    parts: Vec<Part>,
    home: Option<Container>,
}

/// One thing a tool call gave, as shown.
enum Part {
    /// Its words, in Markdown.
    Text(SharedString),
    /// A file it changed: its texts before and after, diffed only when shown.
    Diff {
        file: SharedString,
        path: SharedString,
        old: SharedString,
        new: SharedString,
    },
    /// A file it changed, as the agent's patch says (ACP v2): the patch of every file of
    /// content `content`, split and counted once when first shown.
    Patch {
        file: SharedString,
        path: PathBuf,
        content: usize,
        patch: Option<SharedString>,
    },
}

impl RenderOnce for ToolDetail {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        div()
            .flex()
            .flex_col()
            .gap(Space::Sm)
            // As a code block, like the code in what the tool said.
            .children(self.command.map(|command| {
                Markdown::new(
                    ElementId::Name(format!("{id}-command").into()),
                    fenced(&format!("$ {command}")),
                )
            }))
            .children(self.parts.into_iter().enumerate().map(|(index, part)| {
                match part {
                    Part::Text(text) => Markdown::new(ElementId::Name(format!("{id}-text-{index}").into()), text)
                        .when_some(self.home.clone(), Markdown::home)
                        .into_any_element(),
                    Part::Diff { file, path, old, new } => {
                        let diff_id = ElementId::Name(format!("{id}-diff-{index}").into());
                        let change = diffed(&diff_id, &path, &old, &new, window, cx);
                        DiffStat::counted(diff_id, file, change.added, change.removed)
                            .patch(change.patch)
                            .into_any_element()
                    }
                    Part::Patch {
                        file,
                        path,
                        content,
                        patch,
                    } => {
                        let sections = patch.map(|patch| {
                            let key = ElementId::Name(format!("{id}-patch-{content}").into());
                            let cache = window.use_keyed_state((key, "sections"), cx, |_, _| None);
                            cache.update(cx, |cache, _| cached_sections(cache, &patch, Sections::split))
                        });
                        let section = sections.as_ref().and_then(|sections| sections.find(&path));
                        DiffStat::counted(
                            ElementId::Name(format!("{id}-diff-{index}").into()),
                            file,
                            section.map_or(0, |section| section.added),
                            section.map_or(0, |section| section.removed),
                        )
                        .patch(section.map_or_default(|section| section.text.clone()))
                        .into_any_element()
                    }
                }
            }))
    }
}

/// The change from `old` to `new`, diffed once and kept under `id` until the texts change: not
/// on every frame of a long conversation.
fn diffed(
    id: &ElementId,
    path: &str,
    old: &SharedString,
    new: &SharedString,
    window: &mut Window,
    cx: &mut App,
) -> Change {
    let cache = window.use_keyed_state((id.clone(), "change"), cx, |_, _| {
        None::<(SharedString, SharedString, Change)>
    });
    if let Some((_, _, change)) = cache
        .read(cx)
        .as_ref()
        .filter(|(cached_old, cached_new, _)| cached_old == old && cached_new == new)
    {
        return change.clone();
    }
    let change = change(path, old, new);
    cache.update(cx, |cache, _| *cache = Some((old.clone(), new.clone(), change.clone())));
    change
}

/// The sections of `text` kept in `cache`: split by `split` only when the cache holds another
/// patch's (or none), so a patch shown is read once, not on every frame.
fn cached_sections(
    cache: &mut Option<(SharedString, Rc<Sections>)>,
    text: &SharedString,
    split: impl FnOnce(&str) -> Sections,
) -> Rc<Sections> {
    match cache {
        Some((cached, sections)) if cached == text => Rc::clone(sections),
        _ => {
            let sections = Rc::new(split(text));
            *cache = Some((text.clone(), Rc::clone(&sections)));
            sections
        }
    }
}

/// One file's part of a patch: its text from its header on, and its lines added and removed
/// (inside its hunks only).
#[derive(Debug, Default)]
struct Section {
    /// The paths it names, in its `diff --git` header (`a/` and `b/` dropped) and its `---` and
    /// `+++` lines; never `/dev/null`.
    paths: Vec<PathBuf>,
    text: SharedString,
    added: usize,
    removed: usize,
}

/// A patch (`git diff`, or a unified diff of several files), split into its files' sections.
#[derive(Debug, Default)]
struct Sections(Vec<Section>);

/// Where a line of a patch stands.
enum Hunk {
    /// Inside a hunk, with the lines it still has, as its `@@` header says.
    Counted { old: usize, new: usize },
    /// Inside a hunk whose header does not say: until a line that is not one of a hunk.
    Open,
}

/// A line of a hunk.
enum HunkLine {
    Added,
    Removed,
    Other,
}

impl Hunk {
    /// `rest`, a hunk header after `@@ ` (`-1,3 +1,4 @@`).
    fn parse(rest: &str) -> Self {
        let count = |range: Option<&str>, sign: char| {
            let range = range?.strip_prefix(sign)?;
            match range.split_once(',') {
                Some((_, count)) => count.parse::<usize>().ok(),
                None => range.parse::<usize>().ok().map(|_| 1),
            }
        };
        let mut ranges = rest.split_whitespace();
        match (count(ranges.next(), '-'), count(ranges.next(), '+')) {
            (Some(old), Some(new)) => Self::Counted { old, new },
            _ => Self::Open,
        }
    }

    /// `line` as a line of this hunk; `None` once the hunk ended.
    fn line(&mut self, line: &str) -> Option<HunkLine> {
        let first = line.bytes().next();
        // `\ No newline at end of file`: about the line before.
        if first == Some(b'\\') {
            return Some(HunkLine::Other);
        }
        match self {
            Self::Counted { old, new } => match first {
                Some(b'+') if *new > 0 => {
                    *new -= 1;
                    Some(HunkLine::Added)
                }
                Some(b'-') if *old > 0 => {
                    *old -= 1;
                    Some(HunkLine::Removed)
                }
                // An empty line: context whose space was trimmed.
                Some(b' ') | None if *old > 0 && *new > 0 => {
                    *old -= 1;
                    *new -= 1;
                    Some(HunkLine::Other)
                }
                _ => None,
            },
            Self::Open => match first {
                Some(b'+') => Some(HunkLine::Added),
                Some(b'-') => Some(HunkLine::Removed),
                Some(b' ') | None => Some(HunkLine::Other),
                _ => None,
            },
        }
    }
}

impl Sections {
    /// Splits `text` at each file's header: `diff --git`, or `---` then `+++` outside a hunk.
    fn split(text: &str) -> Self {
        /// A section being read: its text, whether it began with `diff --git` and whether its
        /// `---`/`+++` header was read.
        struct Reading {
            section: Section,
            text: String,
            git: bool,
            headed: bool,
        }
        let mut sections = Vec::new();
        let finish = |sections: &mut Vec<Section>, reading: Option<Reading>| {
            if let Some(Reading { mut section, text, .. }) = reading {
                section.text = text.into();
                sections.push(section);
            }
        };
        let start = |git: bool| Reading {
            section: Section::default(),
            text: String::new(),
            git,
            headed: false,
        };
        let mut reading: Option<Reading> = None;
        let mut hunk: Option<Hunk> = None;
        let mut lines = text.split_inclusive('\n').peekable();
        while let Some(raw) = lines.next() {
            let line = raw.trim_end_matches(['\n', '\r']);
            if let Some(kind) = hunk.as_mut().and_then(|hunk| hunk.line(line)) {
                if let Some(reading) = reading.as_mut() {
                    reading.text.push_str(raw);
                    match kind {
                        HunkLine::Added => reading.section.added += 1,
                        HunkLine::Removed => reading.section.removed += 1,
                        HunkLine::Other => {}
                    }
                }
                continue;
            }
            hunk = None;
            if let Some(header) = line.strip_prefix("diff --git ") {
                finish(&mut sections, reading.take());
                let mut git = start(true);
                git.section.paths.extend(git_paths(header));
                git.text.push_str(raw);
                reading = Some(git);
                continue;
            }
            if let Some(old) = line.strip_prefix("--- ")
                && let Some(new_raw) = lines.next_if(|next| next.starts_with("+++ "))
            {
                // The header of the `diff --git` just begun, or a file of its own.
                if !reading.as_ref().is_some_and(|reading| reading.git && !reading.headed) {
                    finish(&mut sections, reading.take());
                    reading = Some(start(false));
                }
                let file = reading.get_or_insert_with(|| start(false));
                file.headed = true;
                let new = new_raw.trim_end_matches(['\n', '\r']).trim_start_matches("+++ ");
                file.section
                    .paths
                    .extend([header_path(old, "a/"), header_path(new, "b/")].into_iter().flatten());
                file.text.push_str(raw);
                file.text.push_str(new_raw);
                continue;
            }
            if let Some(header) = line.strip_prefix("@@ ") {
                hunk = Some(Hunk::parse(header));
            }
            if let Some(reading) = reading.as_mut() {
                reading.text.push_str(raw);
            }
        }
        finish(&mut sections, reading);
        Self(sections)
    }

    /// The section about `file`: the one naming the longest end of its path, on whole
    /// components (`src/lib.rs` is the end of `/home/me/repo/src/lib.rs`; `a.rs` is not the end
    /// of `/r/a.rs.bak` or of `/r/xa.rs`).
    fn find(&self, file: &Path) -> Option<&Section> {
        self.0
            .iter()
            .filter_map(|section| {
                section
                    .paths
                    .iter()
                    .filter(|path| !path.as_os_str().is_empty() && file.ends_with(path))
                    .map(|path| path.components().count())
                    .max()
                    .map(|length| (length, section))
            })
            .max_by_key(|(length, _)| *length)
            .map(|(_, section)| section)
    }
}

/// The paths of a `diff --git` header after `diff --git `: `a/<old> b/<new>`, or the same path
/// twice without prefixes.
fn git_paths(header: &str) -> Vec<PathBuf> {
    let header = header.replace('"', "");
    if let Some(rest) = header.strip_prefix("a/")
        && let Some((old, new)) = rest.split_once(" b/")
    {
        return vec![old.into(), new.into()];
    }
    // The same path twice, around the space in the middle.
    let middle = header.len() / 2;
    if header.len() % 2 == 1
        && header.is_char_boundary(middle)
        && header.as_bytes()[middle] == b' '
        && header[..middle] == header[middle + 1..]
    {
        return vec![header[..middle].into()];
    }
    header.split_whitespace().map(PathBuf::from).collect()
}

/// The path of a `---` or `+++` line after its marker, without `prefix` (`a/`, `b/`), a
/// timestamp or quotes; `None` for `/dev/null`.
fn header_path(path: &str, prefix: &str) -> Option<PathBuf> {
    let path = path.split('\t').next().unwrap_or_default().trim().trim_matches('"');
    if path == "/dev/null" || path.is_empty() {
        return None;
    }
    Some(path.strip_prefix(prefix).unwrap_or(path).into())
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// `code` as a fenced Markdown code block, its fence longer than any run of backticks in it.
fn fenced(code: &str) -> String {
    let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or_default();
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}\n{code}\n{fence}")
}

/// The command of an `execute` call's input: `{"command": "git diff"}`, or the words of
/// `{"command": ["git", "diff"]}`; `None` for anything else.
fn command_of(raw_input: &str) -> Option<String> {
    let input: serde_json::Value = serde_json::from_str(raw_input).ok()?;
    match input.get("command")? {
        serde_json::Value::String(command) => Some(command.clone()),
        serde_json::Value::Array(words) => {
            let words = words
                .iter()
                .map(serde_json::Value::as_str)
                .collect::<Option<Vec<_>>>()?;
            Some(words.join(" "))
        }
        _ => None,
    }
}

/// What the agent plans to do, step by step, each with where it stands.
///
/// Follows the plan of [shadcn-svelte's AI elements](https://www.shadcn-svelte.com/docs/components).
#[derive(Debug, IntoElement)]
pub struct Plan {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    entries: Vec<(SharedString, PlanStatus)>,
    scrolls: bool,
    steps_only: bool,
}

impl Plan {
    /// A plan titled `title` ("Plan").
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            entries: Vec::new(),
            scrolls: false,
            steps_only: false,
        }
    }

    /// Without its frame nor its title, in a card that has its own: its marks in a row's column
    /// of marks, [`Space::Lg`] wide.
    #[must_use]
    pub(crate) fn steps_only(mut self) -> Self {
        self.steps_only = true;
        self
    }

    /// Its steps scroll under its title where it is given less height than they take, from the
    /// step it is on as it is first drawn.
    #[must_use]
    pub(crate) fn scrolls(mut self) -> Self {
        self.scrolls = true;
        self
    }

    /// The step it is on: the first in progress, else the first to do, else the first.
    fn current(&self) -> usize {
        let first = |is: PlanStatus| self.entries.iter().position(|(_, status)| *status == is);
        first(PlanStatus::InProgress)
            .or_else(|| first(PlanStatus::Pending))
            .unwrap_or_default()
    }

    /// Where its steps are scrolled, kept while it is drawn: from the one it is on, the one before
    /// in sight, then where the reader scrolls.
    fn scroll(&self, window: &mut Window, cx: &mut App) -> ScrollHandle {
        let first = self.current().saturating_sub(1);
        let scroll = window.use_keyed_state((self.id.clone(), "scroll"), cx, move |_, _| {
            let scroll = ScrollHandle::new();
            scroll.scroll_to_top_of_item(first);
            scroll
        });
        scroll.read(cx).clone()
    }

    /// Adds a step; repeat for several.
    #[must_use]
    pub fn entry(mut self, text: impl Into<SharedString>, status: PlanStatus) -> Self {
        self.entries.push((text.into(), status));
        self
    }

    /// Adds the steps of the agent's checklist.
    #[must_use]
    pub fn entries(mut self, entries: &[PlanEntry]) -> Self {
        self.entries
            .extend(entries.iter().map(|entry| (entry.content.clone().into(), entry.status)));
        self
    }
}

/// The title of the plan `id`, and how many steps are done of how many.
fn plan_title(id: &ElementId, title: SharedString, (done, total): (usize, usize), muted: Hsla) -> Div {
    div()
        .flex()
        .items_center()
        .gap(Space::Sm)
        .child(Icon::new(IconName::ListChecks).text_color(muted))
        .child(
            Label::new(title)
                .id((id.clone(), "title"))
                .typography(Typography::Sm)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(div().flex_1())
        .child(Label::secondary(format!("{done}/{total}")).id((id.clone(), "count")))
}

impl RenderOnce for Plan {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (muted, border, primary, success) = (theme.muted_foreground, theme.border, theme.primary, theme.success);
        let done = self
            .entries
            .iter()
            .filter(|(_, status)| *status == PlanStatus::Completed)
            .count();
        let total = self.entries.len();
        let id = self.id.clone();
        let steps_only = self.steps_only;
        let scroll = self.scrolls.then(|| self.scroll(window, cx));
        let rem = window.rem_size();
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::List)
            .aria_label(self.title.clone())
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .when(!steps_only, |plan| {
                plan.p(Space::Md)
                    .rounded(Radius::Lg.get(cx))
                    .border_1()
                    .border_color(border)
            })
            .children((!steps_only).then(|| plan_title(&id, self.title, (done, total), muted)))
            .child({
                let steps = div()
                    .id((id.clone(), "steps"))
                    .flex()
                    .flex_col()
                    .gap(Space::Xs)
                    .children(self.entries.into_iter().enumerate().map(|(index, (text, status))| {
                        let (icon, color) = match status {
                            PlanStatus::Pending => (IconName::Circle, muted),
                            PlanStatus::InProgress => (IconName::CircleDot, primary),
                            PlanStatus::Completed => (IconName::CircleCheck, success),
                        };
                        let entry_id = ElementId::Name(format!("{id}-{index}").into());
                        div()
                            .id(entry_id.clone())
                            .test_support()
                            .role(Role::ListItem)
                            .aria_label(text.clone())
                            .flex()
                            .items_start()
                            .gap(Space::Sm)
                            .child(
                                div()
                                    .pt(Space::Xxs)
                                    .when(steps_only, |slot| {
                                        slot.w(Space::Lg).flex_shrink_0().flex().justify_center()
                                    })
                                    .child(Icon::new(icon).text_color(color)),
                            )
                            .child(
                                Label::new(text)
                                    .id((entry_id, "text"))
                                    .flex_1()
                                    // A long step wraps.
                                    .min_w_0()
                                    .when(status == PlanStatus::Completed, |label| {
                                        label.text_color(muted).line_through()
                                    })
                                    .when(status == PlanStatus::InProgress, |label| {
                                        label.font_weight(FontWeight::MEDIUM)
                                    }),
                            )
                    }));
                match scroll {
                    Some(scroll) => div()
                        .relative()
                        .flex()
                        .flex_col()
                        .min_h_0()
                        // Clear of the scrollbar over its end.
                        .child(
                            steps
                                .min_h_0()
                                .pr(ScrollbarWidth::Reach.rems())
                                .overflow_y_scroll()
                                .track_scroll(&scroll),
                        )
                        .child(rows_scrollbar(&scroll, rem))
                        .into_any_element(),
                    None => steps.into_any_element(),
                }
            }))
        .refine_style(&style)
    }
}

impl Styled for Plan {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The agent asks to do something and waits: what it wants to run, and the options it offers
/// (allow once, always, reject). Nothing runs before a click. Its title and options, which may
/// hold a whole command, wrap in the card, never cut: the user reads all of what they allow.
///
/// Follows the confirmation of [shadcn-svelte's AI elements](https://www.shadcn-svelte.com/docs/components).
#[derive(IntoElement)]
pub struct Confirmation {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    tool: Option<TraceLine>,
    options: Vec<(SharedString, PermissionKind, ClickHandler)>,
    answer: Option<SharedString>,
}

impl Confirmation {
    /// Asks `title` ("Claude wants to run a command").
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            tool: None,
            options: Vec::new(),
            answer: None,
        }
    }

    /// What it wants to run: [`TraceLine::tool_call`], open.
    #[must_use]
    pub fn tool(mut self, line: TraceLine) -> Self {
        self.tool = Some(line.default_open(true));
        self
    }

    /// Adds an option, in the agent's words and order; allowing once is the primary one.
    #[must_use]
    pub fn option(
        mut self,
        label: impl Into<SharedString>,
        kind: PermissionKind,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.options.push((label.into(), kind, Rc::new(on_click)));
        self
    }

    /// Answered: shows what was chosen ("Allowed once") instead of the options.
    #[must_use]
    pub fn answer(mut self, answer: impl Into<SharedString>) -> Self {
        self.answer = Some(answer.into());
        self
    }
}

impl RenderOnce for Confirmation {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (warning, border, muted) = (theme.warning, theme.border, theme.muted_foreground);
        let waiting = self.answer.is_none();
        let id = self.id.clone();
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.title.clone())
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .p(Space::Md)
            .rounded(Radius::Lg.get(cx))
            .border_1()
            .border_color(if waiting { warning } else { border })
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(Space::Sm)
                    .child(
                        // As tall as the title's first line: the icon stays beside it.
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .h(Typography::Md.lines(1))
                            .child(
                                Icon::new(if waiting {
                                    IconName::ShieldQuestionMark
                                } else {
                                    IconName::ShieldCheck
                                })
                                .text_color(if waiting { warning } else { muted }),
                            ),
                    )
                    .child(
                        Label::new(self.title)
                            .id((id.clone(), "title"))
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::MEDIUM),
                    ),
            )
            .children(self.tool)
            .map(|card| match self.answer {
                Some(answer) => card.child(Label::secondary(answer).id((id.clone(), "answer"))),
                None => card.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(Space::Sm)
                        .children(
                            self.options
                                .into_iter()
                                .enumerate()
                                .map(|(index, (label, kind, handler))| {
                                    Button::new(ElementId::Name(format!("{id}-option-{index}").into()), label)
                                        .size(ControlSize::Sm)
                                        .wrap_label()
                                        .variant(if kind == PermissionKind::AllowOnce {
                                            ButtonVariant::Primary
                                        } else {
                                            ButtonVariant::Outline
                                        })
                                        .on_click(move |event, window, cx| handler(event, window, cx))
                                }),
                        ),
                ),
            }))
        .refine_style(&style)
    }
}

impl Styled for Confirmation {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Confirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Confirmation")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_is_read_as_json() {
        assert_eq!(
            command_of(r#"{"cwd":"a \"command\": x","command":"ls"}"#).as_deref(),
            Some("ls")
        );
        assert_eq!(command_of(r#"{"command":["git","diff"]}"#).as_deref(), Some("git diff"));
        assert_eq!(command_of(r#"{"command":"echo \u2192"}"#).as_deref(), Some("echo →"));
        assert_eq!(command_of(r#"{"command":3}"#), None);
    }

    #[test]
    fn a_command_is_read_from_its_input() {
        assert_eq!(
            command_of(r#"{"command":"git diff --stat"}"#).as_deref(),
            Some("git diff --stat")
        );
        assert_eq!(
            command_of(r#"{"cwd":"/x","command": "echo \"hi\"\nls"}"#).as_deref(),
            Some("echo \"hi\"\nls")
        );
        assert_eq!(command_of(r#"{"path":"/x"}"#), None);
        assert_eq!(command_of(r#"{"command":"unterminated"#), None);
    }

    #[test]
    fn a_command_with_backticks_keeps_its_fence() {
        assert_eq!(fenced("ls"), "```\nls\n```");
        assert_eq!(fenced("echo ```"), "````\necho ```\n````");
    }

    /// The section of `patch` about `file`: its text and counts.
    fn section(patch: &str, file: &str) -> Option<(String, usize, usize)> {
        let sections = Sections::split(patch);
        sections
            .find(Path::new(file))
            .map(|section| (section.text.to_string(), section.added, section.removed))
    }

    #[test]
    fn a_patch_gives_each_file_its_section_and_counts() {
        let patch = "diff --git /w/a.rs /w/a.rs\n--- /w/a.rs\n+++ /w/a.rs\n@@ -1,2 +1,3 @@\n a\n-b\n+B\n+c\n\
                     diff --git /w/b.rs /w/b.rs\ndeleted file mode 100644\n--- /w/b.rs\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n";
        let (a, added, removed) = section(patch, "/w/a.rs").unwrap();
        assert!(a.starts_with("diff --git /w/a.rs") && !a.contains("/w/b.rs"), "{a}");
        assert_eq!((added, removed), (2, 1));
        let (_, added, removed) = section(patch, "/w/b.rs").unwrap();
        assert_eq!((added, removed), (0, 1));
        assert_eq!(section(patch, "/w/c.rs"), None);
    }

    /// `git diff` as it is: paths relative to the repository, the change's path absolute.
    const GIT_DIFF: &str = "diff --git a/src/lib.rs b/src/lib.rs\n\
                            index 1111111..2222222 100644\n\
                            --- a/src/lib.rs\n\
                            +++ b/src/lib.rs\n\
                            @@ -1,3 +1,3 @@\n\
                            \x20fn a() {}\n\
                            --- an SQL comment, removed\n\
                            +++ a counter, added\n\
                            \x20fn b() {}\n\
                            diff --git a/src/main.rs b/src/main.rs\n\
                            --- a/src/main.rs\n\
                            +++ b/src/main.rs\n\
                            @@ -1 +1,2 @@\n\
                            \x20fn main() {}\n\
                            +// more\n";

    #[test]
    fn a_git_diff_section_is_found_by_the_end_of_an_absolute_path() {
        let (lib, ..) = section(GIT_DIFF, "/home/user/repo/src/lib.rs").unwrap();
        assert!(
            lib.starts_with("diff --git a/src/lib.rs") && !lib.contains("main.rs"),
            "{lib}"
        );
        let (main, added, removed) = section(GIT_DIFF, "/home/user/repo/src/main.rs").unwrap();
        assert!(main.starts_with("diff --git a/src/main.rs"), "{main}");
        assert_eq!((added, removed), (1, 0));
        // Not another file of the same name.
        assert_eq!(section(GIT_DIFF, "/home/user/repo/tests/lib.rs"), None);
    }

    #[test]
    fn lines_are_counted_inside_hunks_only() {
        // `--- …` and `+++ …` inside a hunk are a line removed and a line added.
        let (lib, added, removed) = section(GIT_DIFF, "/home/user/repo/src/lib.rs").unwrap();
        assert_eq!((added, removed), (1, 1), "{lib}");
        // A unified diff without `diff --git`: its `---`/`+++` headers split it.
        let plain = "--- a/x.sql\n+++ b/x.sql\n@@ -1,2 +1 @@\n--- a comment\n keep\n\
                     --- a/y.sql\n+++ b/y.sql\n@@ -1 +1 @@\n-old\n+new\n\\ No newline at end of file\n";
        assert_eq!(
            section(plain, "/r/x.sql").map(|(_, added, removed)| (added, removed)),
            Some((0, 1))
        );
        let (y, added, removed) = section(plain, "/r/y.sql").unwrap();
        assert!(y.starts_with("--- a/y.sql") && y.ends_with("file\n"), "{y}");
        assert_eq!((added, removed), (1, 1));
    }

    #[test]
    fn a_path_matches_whole_components_only() {
        let patch = "diff --git a/a.rs.bak b/a.rs.bak\n--- a/a.rs.bak\n+++ b/a.rs.bak\n@@ -1 +1 @@\n-x\n+y\n\
                     diff --git a/xa.rs b/xa.rs\n--- a/xa.rs\n+++ b/xa.rs\n@@ -1 +1 @@\n-x\n+y\n\
                     diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n@@ -1 +1,3 @@\n x\n+y\n+z\n";
        let (a, added, removed) = section(patch, "/r/a.rs").unwrap();
        assert!(a.starts_with("diff --git a/a.rs b/a.rs"), "{a}");
        assert_eq!((added, removed), (2, 0));
        assert_eq!(section(patch, "/r/s.rs"), None);
    }

    #[test]
    fn a_file_created_or_deleted_is_found_by_its_other_side() {
        let patch = "diff --git a/new.rs b/new.rs\nnew file mode 100644\n--- /dev/null\n+++ b/new.rs\n\
                     @@ -0,0 +1,2 @@\n+a\n+b\n\
                     diff --git a/old.rs b/old.rs\ndeleted file mode 100644\n--- a/old.rs\n+++ /dev/null\n\
                     @@ -1 +0,0 @@\n-a\n";
        let (_, added, removed) = section(patch, "/r/new.rs").unwrap();
        assert_eq!((added, removed), (2, 0));
        let (_, added, removed) = section(patch, "/r/old.rs").unwrap();
        assert_eq!((added, removed), (0, 1));
        assert_eq!(section(patch, "/dev/null"), None);
    }

    #[test]
    fn a_patch_is_split_once_while_it_stays_the_same() {
        let mut cache = None;
        let splits = std::cell::Cell::new(0);
        let split = |text: &str| {
            splits.set(splits.get() + 1);
            Sections::split(text)
        };
        // A new `SharedString` each frame, as the tool call is drawn again.
        for _ in 0..3 {
            let patch = SharedString::from(GIT_DIFF.to_owned());
            let sections = cached_sections(&mut cache, &patch, split);
            assert!(sections.find(Path::new("/r/src/lib.rs")).is_some());
        }
        assert_eq!(splits.get(), 1);
        cached_sections(&mut cache, &SharedString::from("diff --git a/b b/b\n"), split);
        assert_eq!(splits.get(), 2);
    }
}
