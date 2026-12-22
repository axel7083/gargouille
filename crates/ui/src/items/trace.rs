use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::marker::{
    Marker as KitMarker, MarkerAlignment, MarkerContent, MarkerIcon, MarkerLoadingStyle, MarkerVariant,
};
use gpui_kit::component::shimmer::ShimmerText;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::keyboard;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Row, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, ChoiceCard, Input, InputState, Label};

/// Where a line of a [`Trace`] stands: a tool call, a thought, a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineStatus {
    /// Not started.
    Pending,
    /// Running now: its title shimmers.
    Running,
    /// Waiting for the user.
    Paused,
    /// Done.
    Done,
    /// Failed.
    Failed,
    /// Cancelled.
    Cancelled,
}

impl LineStatus {
    /// It as a mark before a row's name: a spinner `id`, named `label`, while it runs; an icon
    /// otherwise, one that is done in the colour `done`.
    pub(crate) fn mark(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        done: gpui_kit::Hsla,
        cx: &App,
    ) -> AnyElement {
        let theme = cx.theme();
        let (icon, color) = match self {
            Self::Running => {
                return crate::Spinner::new(id, label).size(ControlSize::Sm).into_any_element();
            }
            Self::Failed => (IconName::CircleX, theme.danger),
            Self::Cancelled => (IconName::CircleSlash, theme.muted_foreground),
            Self::Paused => (IconName::CirclePause, theme.warning),
            Self::Pending => (IconName::CircleDashed, theme.muted_foreground),
            Self::Done => (IconName::CircleCheck, done),
        };
        Icon::new(icon).text_color(color).into_any_element()
    }
}

impl LineStatus {
    /// The icon of a line that says no kind of its own.
    fn icon(self) -> IconName {
        match self {
            Self::Pending => IconName::CircleDashed,
            Self::Running => IconName::LoaderCircle,
            Self::Paused => IconName::CirclePause,
            Self::Done => IconName::CircleCheck,
            Self::Failed => IconName::CircleX,
            Self::Cancelled => IconName::CircleSlash,
        }
    }
}

/// One line of an agent's turn: it thought, ran a command, read a file. What it gave (a command,
/// its output, a change) folds under it.
///
/// Follows [shadcn-svelte's trace](https://www.shadcn-svelte.com/docs/components/trace) line.
#[derive(IntoElement)]
pub struct TraceLine {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    status: LineStatus,
    icon: Option<IconName>,
    description: Option<SharedString>,
    detail: Option<AnyElement>,
    default_open: bool,
    trailing: Vec<AnyElement>,
}

impl TraceLine {
    /// A line saying `title` ("Ran git diff --stat"), in `status`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, status: LineStatus) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            status,
            icon: None,
            description: None,
            detail: None,
            default_open: false,
            trailing: Vec::new(),
        }
    }

    /// What kind of line it is, as an icon: a brain for a thought, a terminal for a command.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A few words after the title, quieter: the files it touched.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What it gave, folded under it: the command, its output, the change.
    #[must_use]
    pub fn detail(mut self, detail: impl IntoElement) -> Self {
        self.detail = Some(detail.into_any_element());
        self
    }

    /// Shows its detail when first drawn; a click folds it.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Something after its words, on the same line (an image it read, small), beside its button
    /// and not in it; repeat for several.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }
}

impl RenderOnce for TraceLine {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (muted, danger, warning, border, hover) = (
            theme.muted_foreground,
            theme.danger,
            theme.warning,
            theme.border,
            theme.list_hover,
        );
        let open = self.detail.as_ref().map(|_| {
            let default = self.default_open;
            window.use_keyed_state((self.id.clone(), "open"), cx, move |_, _| default)
        });
        let is_open = open.as_ref().is_some_and(|open| *open.read(cx));
        let color = match self.status {
            LineStatus::Failed => danger,
            _ => muted,
        };
        let icon = self.icon.unwrap_or(self.status.icon());
        // The status, at the end, when the icon says the kind and the status is not plain.
        let badge = self.icon.and(match self.status {
            LineStatus::Paused => Some((IconName::CirclePause, warning)),
            LineStatus::Failed => Some((IconName::CircleX, danger)),
            LineStatus::Cancelled => Some((IconName::CircleSlash, muted)),
            LineStatus::Pending | LineStatus::Running | LineStatus::Done => None,
        });
        let title = if self.status == LineStatus::Running {
            // One line, as every line's title: a long one is cut, never wrapped over the next.
            ShimmerText::new(one_line(&self.title))
                .id((self.id.clone(), "title"))
                .truncate()
                .into_any_element()
        } else {
            Label::new(one_line(&self.title))
                .id((self.id.clone(), "title"))
                .text_color(color)
                .truncate()
                .into_any_element()
        };
        let row_id = ElementId::from((self.id.clone(), "row"));
        let row = div()
            .id(row_id.clone())
            .test_support()
            .role(if open.is_some() { Role::Button } else { Role::Status })
            .aria_label(self.title)
            .when(open.is_some(), |row| row.aria_expanded(is_open))
            .h(cx.density().row_height(Row::OneLine))
            .flex()
            .items_center()
            .gap(Space::Sm)
            .px(Space::Xs)
            .rounded(Radius::Md.get(cx))
            .text_color(color)
            .child(Icon::new(icon).text_color(color))
            .child(
                div()
                    .id((self.id.clone(), "title-room"))
                    .test_support()
                    .min_w_0()
                    .flex_shrink(1.)
                    .child(title),
            )
            .children(self.description.map(|description| {
                Label::secondary(description)
                    .id((self.id.clone(), "description"))
                    .min_w_0()
                    .flex_shrink(1.)
                    .truncate()
            }))
            .children(badge.map(|(icon, color)| Icon::new(icon).text_color(color)))
            .when_some(open.clone(), |row, open| {
                // A disclosure: a click, a tab stop, Enter or Space shows or hides what it gave.
                keyboard::disclosure(row, &open, &row_id, window, cx)
                    .cursor_pointer()
                    .hover(move |row| row.bg(hover))
                    .child(
                        Icon::new(if is_open {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .text_color(muted),
                    )
            });
        (div()
            .id(self.id)
            .flex()
            .flex_col()
            .child(with_trailing(row, self.trailing))
            .when(is_open, |line| {
                line.children(self.detail.map(|detail| {
                    // Under the line's icon, a rule; the detail beside it.
                    div()
                        .ml(Space::Md)
                        .pl(Space::Md)
                        .py(Space::Xs)
                        .border_l_1()
                        .border_color(border)
                        .child(detail)
                }))
            }))
        .refine_style(&style)
    }
}

impl Styled for TraceLine {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for TraceLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TraceLine")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("status", &self.status)
            .finish_non_exhaustive()
    }
}

/// What an agent did in a turn, line by line. While it runs, its lines show under a shimmering
/// summary ("Working · 12s"); once over, it folds into its summary ("Worked for 1m 12s · 9
/// steps"), and a click shows the lines again.
///
/// Follows [shadcn-svelte's trace](https://www.shadcn-svelte.com/docs/components/trace).
#[derive(IntoElement)]
pub struct Trace {
    id: ElementId,
    summary: SharedString,
    running: bool,
    default_open: bool,
    lines: Vec<TraceLine>,
    trailing: Vec<AnyElement>,
}

impl Trace {
    /// A trace summed up as `summary` ("Worked for 1m 12s · 9 steps").
    pub fn new(id: impl Into<ElementId>, summary: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            summary: summary.into(),
            running: false,
            default_open: false,
            lines: Vec::new(),
            trailing: Vec::new(),
        }
    }

    /// Adds a line; repeat for several.
    #[must_use]
    pub fn line(mut self, line: TraceLine) -> Self {
        self.lines.push(line);
        self
    }

    /// Whether the turn still runs: its summary shimmers and its lines show.
    #[must_use]
    pub fn running(mut self, running: bool) -> Self {
        self.running = running;
        self
    }

    /// Shows its lines when first drawn; a click folds them.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Something after its summary, on the same line, folded or not (how many images it holds), beside its button
    /// and not in it; repeat for several.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }
}

/// `row`, giving way to what trails it on its line.
fn with_trailing(row: impl IntoElement, trailing: Vec<AnyElement>) -> AnyElement {
    if trailing.is_empty() {
        return row.into_any_element();
    }
    div()
        .flex()
        .items_center()
        .gap(Space::Xs)
        .child(div().min_w_0().child(row))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(Space::Xs)
                .children(trailing),
        )
        .into_any_element()
}

/// Whether a [`Trace`] is open, and whether it ran when last drawn: an ending turn folds.
struct Fold {
    open: bool,
    running: bool,
}

impl RenderOnce for Trace {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border, hover) = (theme.muted_foreground, theme.border, theme.list_hover);
        let (default, running) = (self.default_open, self.running);
        let fold = window.use_keyed_state((self.id.clone(), "open"), cx, move |_, _| Fold {
            open: default,
            running,
        });
        // A turn that just ended folds into its summary, as one drawn already over.
        if fold.read(cx).running != running {
            fold.update(cx, |fold, _| {
                if !running {
                    fold.open = default;
                }
                fold.running = running;
            });
        }
        // A running turn shows what it does, whatever the user folded before.
        let is_open = running || fold.read(cx).open;
        let summary = if self.running {
            ShimmerText::new(one_line(&self.summary))
                .id((self.id.clone(), "summary"))
                .truncate()
                .into_any_element()
        } else {
            Label::new(one_line(&self.summary))
                .id((self.id.clone(), "summary"))
                .text_color(muted)
                .truncate()
                .into_any_element()
        };
        let header_id = ElementId::from((self.id.clone(), "header"));
        let header = div()
            .id(header_id.clone())
            .test_support()
            // Running, it cannot be folded: a status, not a button.
            .role(if running { Role::Status } else { Role::Button })
            .aria_label(self.summary.clone())
            .when(!running, |header| header.aria_expanded(is_open))
            .h(cx.density().row_height(Row::OneLine))
            .flex()
            .items_center()
            .gap(Space::Sm)
            .px(Space::Xs)
            .rounded(Radius::Md.get(cx))
            .child(
                div()
                    .id((self.id.clone(), "summary-room"))
                    .test_support()
                    .min_w_0()
                    .flex_shrink(1.)
                    .child(summary),
            )
            .child(
                Icon::new(if is_open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                })
                .text_color(muted),
            );
        // Over, it is a disclosure: a click, a tab stop, Enter or Space folds or unfolds it.
        let header = if running {
            header
        } else {
            keyboard::toggling(
                header.cursor_pointer().hover(move |row| row.bg(hover)),
                &header_id,
                move |_, cx| {
                    fold.update(cx, |fold, cx| {
                        fold.open = !fold.open;
                        cx.notify();
                    });
                },
                window,
                cx,
            )
        };
        div()
            .id(self.id)
            .test_support()
            .role(Role::Group)
            .aria_label(self.summary)
            .flex()
            .flex_col()
            .gap(Space::Xxs)
            .child(with_trailing(header, self.trailing))
            .when(is_open, |trace| {
                trace.child(
                    div()
                        .ml(Space::Md)
                        .pl(Space::Xs)
                        .border_l_1()
                        .border_color(border)
                        .flex()
                        .flex_col()
                        .children(self.lines),
                )
            })
    }
}

impl std::fmt::Debug for Trace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Trace")
            .field("id", &self.id)
            .field("lines", &self.lines.len())
            .finish_non_exhaustive()
    }
}

/// Something that happened in a conversation, on a line of its own: the item moved, the
/// conversation was compacted, the agent is working. With [`Marker::on_click`], a button: "Scroll
/// up for earlier messages".
///
/// Follows [shadcn-svelte's marker](https://www.shadcn-svelte.com/docs/components/marker), on
/// gpui-kit's.
#[derive(IntoElement)]
pub struct Marker {
    style: StyleRefinement,
    id: ElementId,
    text: SharedString,
    icon: Option<IconName>,
    leading: Option<AnyElement>,
    time: Option<SharedString>,
    divider: bool,
    working: bool,
    on_click: Option<ClickHandler>,
}

impl Marker {
    /// An event saying `text`, after `icon`.
    pub fn new(id: impl Into<ElementId>, icon: IconName, text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            text: text.into(),
            icon: Some(icon),
            leading: None,
            time: None,
            divider: false,
            working: false,
            on_click: None,
        }
    }

    /// A line across the conversation with `text` in its middle: a day, "Conversation compacted".
    pub fn divider(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            text: text.into(),
            icon: None,
            leading: None,
            time: None,
            divider: true,
            working: false,
            on_click: None,
        }
    }

    /// What the agent is doing now ("Working · 12s"): a spinner and shimmering text, announced
    /// as a status.
    pub fn working(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            text: text.into(),
            icon: None,
            leading: None,
            time: None,
            divider: false,
            working: true,
            on_click: None,
        }
    }

    /// Something before the text instead of the icon: an avatar.
    #[must_use]
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// When it happened, after the text ("20m"): a [`RelativeTime`](crate::RelativeTime)'s words.
    #[must_use]
    pub fn time(mut self, time: impl Into<SharedString>) -> Self {
        self.time = Some(time.into());
        self
    }

    /// What a click does: the marker is a button, a tab stop that Enter or Space presses.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Marker {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let (muted, hover) = (cx.theme().muted_foreground, cx.theme().list_hover);
        let wrapper: ElementId = (self.id.clone(), "marker").into();
        let stop = self
            .on_click
            .is_some()
            .then(|| keyboard::tab_stop(&wrapper, window, cx));
        let ring = stop.as_ref().is_some_and(|(_, ring)| *ring);
        let marker = KitMarker::new()
            .id(self.id.clone())
            .role(if self.working { Role::Status } else { Role::Note })
            .when(self.divider, |marker| {
                marker
                    .with_variant(MarkerVariant::Separator)
                    .alignment(MarkerAlignment::Center)
            })
            .when(self.working, |marker| {
                marker.loading(true).with_loading_style(MarkerLoadingStyle::Spinner)
            })
            .children(self.leading)
            .when_some(self.icon, |marker, icon| {
                marker.icon(MarkerIcon::new().child(Icon::new(icon).text_color(muted)))
            })
            .content(MarkerContent::new().text(self.text.clone()))
            .when_some(self.time, |marker, time| {
                marker.child(Label::secondary(time).id((self.id.clone(), "time")))
            });
        let role = if self.on_click.is_some() {
            Role::Button
        } else {
            Role::Group
        };
        let clickable = self.on_click.is_some();
        let element = div()
            .id(wrapper)
            .test_support()
            .role(role)
            .aria_label(self.text)
            .when_some(self.on_click.zip(stop), |marker, (handler, (focus, _))| {
                // Padded for its hover and ring, its icon still in line with the other markers'.
                marker
                    .track_focus(&focus)
                    .px(Space::Xs)
                    .ml(Space::Xs.negative())
                    .rounded(Radius::Md.get(cx))
                    .cursor_pointer()
                    .hover(move |marker| marker.bg(hover))
                    .on_click(move |event, window, cx| handler(event, window, cx))
            })
            .when(ring, |marker| marker.focus_ring_style(window, cx))
            .child(marker);
        // A button is as wide as what it says, whatever holds it (a block, as a conversation's
        // row): a flex row around it, which it does not grow into.
        if clickable {
            div().flex().child(element).refine_style(&style).into_any_element()
        } else {
            element.refine_style(&style).into_any_element()
        }
    }
}

impl Styled for Marker {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Marker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Marker")
            .field("id", &self.id)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

/// The id of the `n`-th part of the element `id`.
fn child_id(id: &ElementId, n: usize) -> ElementId {
    ElementId::Name(format!("{id}-{n}").into())
}

/// The keys that pick a choice, in order.
const KEYS: [&str; 8] = ["a", "b", "c", "d", "e", "f", "g", "h"];

type ChoiceHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A question an agent asks: a few choices with a key each (A, B, C), or words of the user's
/// own; several questions go one at a time.
///
/// Follows [shadcn-svelte's questionnaire](https://www.shadcn-svelte.com/docs/components/questionnaire).
#[derive(IntoElement)]
pub struct Questionnaire {
    style: StyleRefinement,
    id: ElementId,
    question: SharedString,
    progress: Option<SharedString>,
    description: Option<SharedString>,
    choices: Vec<(SharedString, Option<SharedString>)>,
    selected: Option<usize>,
    other: Option<(Entity<InputState>, SharedString)>,
    next: Option<(SharedString, ClickHandler)>,
    on_choose: Option<ChoiceHandler>,
}

impl Questionnaire {
    /// Asks `question`.
    pub fn new(id: impl Into<ElementId>, question: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            question: question.into(),
            progress: None,
            description: None,
            choices: Vec::new(),
            selected: None,
            other: None,
            next: None,
            on_choose: None,
        }
    }

    /// Where it is among several ("Question 1 of 3").
    #[must_use]
    pub fn progress(mut self, progress: impl Into<SharedString>) -> Self {
        self.progress = Some(progress.into());
        self
    }

    /// A sentence under the question.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Adds a choice, with a sentence under it; its key is its place (A, B, C…).
    #[must_use]
    pub fn choice(mut self, label: impl Into<SharedString>, description: Option<impl Into<SharedString>>) -> Self {
        self.choices.push((label.into(), description.map(Into::into)));
        self
    }

    /// The chosen choice.
    #[must_use]
    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.selected = index;
        self
    }

    /// A field for an answer of the user's own, showing `placeholder` when empty.
    #[must_use]
    pub fn other(mut self, state: &Entity<InputState>, placeholder: impl Into<SharedString>) -> Self {
        self.other = Some((state.clone(), placeholder.into()));
        self
    }

    /// The button that goes on ("Next", "Send"), and what it does.
    #[must_use]
    pub fn next(
        mut self,
        label: impl Into<SharedString>,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.next = Some((label.into(), Rc::new(on_click)));
        self
    }

    /// What choosing does, given the choice's index.
    #[must_use]
    pub fn on_choose(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_choose = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for Questionnaire {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let id = self.id.clone();
        let choices = self
            .choices
            .into_iter()
            .enumerate()
            .map(|(index, (label, description))| {
                let on_choose = self.on_choose.clone();
                ChoiceCard::new(child_id(&id, index), label)
                    .when_some(description, ChoiceCard::description)
                    .selected(self.selected == Some(index))
                    .key(KEYS[index % KEYS.len()])
                    .when_some(on_choose, |card, handler| {
                        card.on_click(move |window, cx| handler(&index, window, cx))
                    })
            });
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Form)
            .aria_label(self.question.clone())
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .children(
                self.progress
                    .map(|progress| Label::secondary(progress).id((id.clone(), "progress"))),
            )
            .child(
                Label::new(self.question)
                    .id((id.clone(), "question"))
                    .typography(Typography::Lg)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .children(
                self.description
                    .map(|description| Label::secondary(description).id((id.clone(), "description"))),
            )
            .children(choices)
            .children(
                self.other
                    .map(|(state, label)| Input::new((id.clone(), "other"), &state, label)),
            )
            .children(self.next.map(|(label, handler)| {
                div().flex().justify_end().child(
                    Button::new((id.clone(), "next"), label)
                        .variant(ButtonVariant::Primary)
                        .size(ControlSize::Md)
                        .on_click(move |event, window, cx| handler(event, window, cx)),
                )
            })))
        .refine_style(&style)
    }
}

impl Styled for Questionnaire {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Questionnaire {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Questionnaire")
            .field("id", &self.id)
            .field("question", &self.question)
            .finish_non_exhaustive()
    }
}

/// A title as one line: gpui splits text on every line break, even in a cut line, so a command with
/// several lines (a heredoc) would stand taller than its row. Its runs of white space, line breaks
/// included, become one space; the whole text stays in the line's accessible name and its detail.
fn one_line(text: &str) -> SharedString {
    text.split_whitespace().collect::<Vec<_>>().join(" ").into()
}
