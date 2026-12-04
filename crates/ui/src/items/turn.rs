//! The parts of an agent's turn, from the agent model: tool calls as [`TraceLine`]s, a plan, a
//! permission to give. One place where a tool's kind becomes an icon and its status a line's.

use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use gargouille_model::ItemKey;
use gargouille_model::agent::{PermissionKind, PlanEntry, PlanStatus, ToolCall, ToolContent, ToolKind, ToolStatus};
use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div};

use super::{LineStatus, TraceLine};
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, Label, Markdown};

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
    /// its words are read against `home`, the conversation's item.
    pub fn tool_call(id: impl Into<ElementId>, call: &ToolCall, home: Option<&ItemKey>) -> Self {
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
        // What it gave, reduced once to what is shown: its words, and each change's counts.
        let parts: Vec<Part> = call
            .content
            .iter()
            .flatten()
            .filter_map(|content| match content {
                ToolContent::Text(text) => Some(Part::Text(text.clone().into())),
                ToolContent::Diff {
                    path,
                    old_text,
                    new_text,
                } => {
                    let (added, removed) = line_changes(old_text.as_deref().unwrap_or_default(), new_text);
                    Some(Part::Diff {
                        file: file_name(path).into(),
                        added,
                        removed,
                    })
                }
                // A sub-agent's session is shown through the sub-agent, not inside the call.
                ToolContent::Session(_) | ToolContent::Other => None,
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
    home: Option<ItemKey>,
}

/// One thing a tool call gave, as shown.
enum Part {
    /// Its words, in Markdown.
    Text(SharedString),
    /// A file it changed, counted.
    Diff {
        file: SharedString,
        added: usize,
        removed: usize,
    },
}

impl RenderOnce for ToolDetail {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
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
                    Part::Diff { file, added, removed } => DiffStat::counted(
                        ElementId::Name(format!("{id}-diff-{index}").into()),
                        file,
                        added,
                        removed,
                    )
                    .into_any_element(),
                }
            }))
    }
}

/// A file a change touches, and how much: its name, lines added and removed.
#[derive(Debug, IntoElement)]
pub struct DiffStat {
    style: StyleRefinement,
    id: ElementId,
    file: SharedString,
    added: usize,
    removed: usize,
}

impl DiffStat {
    /// The change of `file` from `old` to `new`, counted now.
    pub fn new(id: impl Into<ElementId>, file: impl Into<SharedString>, old: &str, new: &str) -> Self {
        let (added, removed) = line_changes(old, new);
        Self::counted(id, file, added, removed)
    }

    /// A change of `file` already counted: `added` and `removed` lines.
    pub fn counted(id: impl Into<ElementId>, file: impl Into<SharedString>, added: usize, removed: usize) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            file: file.into(),
            added,
            removed,
        }
    }
}

impl RenderOnce for DiffStat {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (muted, success, danger) = (theme.muted_foreground, theme.success, theme.danger);
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(format!("{} +{} −{}", self.file, self.added, self.removed))
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(Icon::new(IconName::File).text_color(muted))
            .child(
                Label::new(self.file)
                    .id((self.id.clone(), "file"))
                    .typography(Typography::Sm),
            )
            .child(
                Label::new(format!("+{}", self.added))
                    .id((self.id.clone(), "added"))
                    .typography(Typography::Sm)
                    .text_color(success),
            )
            .child(
                Label::new(format!("−{}", self.removed))
                    .id((self.id, "removed"))
                    .typography(Typography::Sm)
                    .text_color(danger),
            ))
        .refine_style(&style)
    }
}

impl Styled for DiffStat {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Lines added and removed from `old` to `new`: lines in one and not in the other, by count. A
/// line moved within the file counts as neither.
fn line_changes(old: &str, new: &str) -> (usize, usize) {
    let mut counts: HashMap<&str, isize> = HashMap::new();
    for line in old.lines() {
        *counts.entry(line).or_default() -= 1;
    }
    for line in new.lines() {
        *counts.entry(line).or_default() += 1;
    }
    counts.values().fold((0, 0), |(added, removed), &count| {
        (
            added + count.max(0).unsigned_abs(),
            removed + count.min(0).unsigned_abs(),
        )
    })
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
}

impl Plan {
    /// A plan titled `title` ("Plan").
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            entries: Vec::new(),
        }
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

impl RenderOnce for Plan {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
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
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::List)
            .aria_label(self.title.clone())
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .p(Space::Md)
            .rounded(Radius::Lg.get(cx))
            .border_1()
            .border_color(border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(Icon::new(IconName::ListChecks).text_color(muted))
                    .child(
                        Label::new(self.title)
                            .id((id.clone(), "title"))
                            .typography(Typography::Sm)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(div().flex_1())
                    .child(Label::secondary(format!("{done}/{total}")).id((id.clone(), "count"))),
            )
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
                    .child(div().pt(Space::Xxs).child(Icon::new(icon).text_color(color)))
                    .child(
                        Label::new(text)
                            .id((entry_id, "text"))
                            .flex_1()
                            .when(status == PlanStatus::Completed, |label| {
                                label.text_color(muted).line_through()
                            })
                            .when(status == PlanStatus::InProgress, |label| {
                                label.font_weight(FontWeight::MEDIUM)
                            }),
                    )
            })))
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
/// (allow once, always, reject). Nothing runs before a click.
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
                    .items_center()
                    .gap(Space::Sm)
                    .child(
                        Icon::new(if waiting {
                            IconName::ShieldQuestionMark
                        } else {
                            IconName::ShieldCheck
                        })
                        .text_color(if waiting { warning } else { muted }),
                    )
                    .child(
                        Label::new(self.title)
                            .id((id.clone(), "title"))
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

    #[test]
    fn a_change_counts_the_lines_added_and_removed() {
        assert_eq!(line_changes("a\nb\nc\n", "a\nB\nc\nd\n"), (2, 1));
        assert_eq!(line_changes("", "new\nfile\n"), (2, 0));
        assert_eq!(line_changes("same\n", "same\n"), (0, 0));
    }
}
