use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Entity, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, Input, InputState, Kbd, Label};

/// How a step of an agent's turn went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepState {
    /// Done.
    Done,
    /// Running now.
    Running,
    /// Failed.
    Failed,
}

/// One step of an agent's turn: it thought, ran a command, read sources.
pub struct TraceStep {
    label: SharedString,
    state: StepState,
    icon: Option<IconName>,
    detail: Option<AnyElement>,
}

impl TraceStep {
    /// A step saying `label` ("Ran git diff --stat"), in `state`.
    pub fn new(label: impl Into<SharedString>, state: StepState) -> Self {
        Self {
            label: label.into(),
            state,
            icon: None,
            detail: None,
        }
    }

    /// Its icon, instead of its state's: a globe for sources read, a brain for a thought.
    #[must_use]
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// What it gave, shown under it: a command's output.
    #[must_use]
    pub fn detail(mut self, detail: impl IntoElement) -> Self {
        self.detail = Some(detail.into_any_element());
        self
    }
}

/// What an agent did in a turn, step by step; once the turn is over, folded into one line
/// ("Worked for 1m 12s · 9 steps").
///
/// Follows [shadcn-svelte's trace](https://www.shadcn-svelte.com/docs/components/trace).
#[derive(IntoElement)]
pub struct Trace {
    id: ElementId,
    summary: SharedString,
    open: bool,
    steps: Vec<TraceStep>,
}

impl Trace {
    /// A trace summed up as `summary` ("Worked for 1m 12s · 9 steps").
    pub fn new(id: impl Into<ElementId>, summary: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            summary: summary.into(),
            open: false,
            steps: Vec::new(),
        }
    }

    /// Adds a step; repeat for several.
    #[must_use]
    pub fn step(mut self, step: TraceStep) -> Self {
        self.steps.push(step);
        self
    }

    /// Whether its steps show, or only its summary.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

impl RenderOnce for Trace {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, danger, border) = (theme.muted_foreground, theme.danger, theme.border);
        let inline = cx.surfaces().inline;
        let radius = Radius::Lg.get(cx);
        let id = self.id.clone();
        let line = |icon: IconName, color, text: SharedString, chevron: IconName, key: usize| {
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(Icon::new(icon).text_color(color))
                .child(Label::new(text).id(child_id(&id, key)).text_color(color))
                .child(Icon::new(chevron).text_color(muted))
        };
        let steps = self.steps.into_iter().enumerate().map(|(index, step)| {
            let (icon, color) = match step.state {
                StepState::Done => (IconName::CircleCheck, muted),
                StepState::Running => (IconName::LoaderCircle, muted),
                StepState::Failed => (IconName::CircleAlert, danger),
            };
            let open = step.detail.is_some();
            div()
                .flex()
                .flex_col()
                .gap(Space::Xs)
                .child(line(
                    step.icon.unwrap_or(icon),
                    color,
                    step.label,
                    if open {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    },
                    index + 1,
                ))
                .children(step.detail.map(|detail| {
                    div().pl(Space::Sm).child(
                        div().pl(Space::Md).border_l_1().border_color(border).child(
                            div()
                                .p(Space::Md)
                                .rounded(radius)
                                .bg(inline)
                                .typography(Typography::Mono)
                                .child(detail),
                        ),
                    )
                }))
        });
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.summary.clone())
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .map(|trace| {
                if self.open {
                    trace.children(steps)
                } else {
                    trace.child(line(
                        IconName::CircleCheck,
                        muted,
                        self.summary,
                        IconName::ChevronRight,
                        0,
                    ))
                }
            })
    }
}

impl std::fmt::Debug for Trace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Trace")
            .field("id", &self.id)
            .field("steps", &self.steps.len())
            .finish_non_exhaustive()
    }
}

/// Something that happened in a conversation, on a line of its own: the item moved, the
/// conversation was compacted, the agent switched branch.
///
/// Follows [shadcn-svelte's marker](https://www.shadcn-svelte.com/docs/components/marker).
#[derive(IntoElement)]
pub struct Marker {
    id: ElementId,
    text: SharedString,
    icon: Option<IconName>,
    leading: Option<AnyElement>,
    divider: bool,
}

impl Marker {
    /// An event saying `text`, after `icon`.
    pub fn new(id: impl Into<ElementId>, icon: IconName, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            icon: Some(icon),
            leading: None,
            divider: false,
        }
    }

    /// A line across the conversation with `text` in its middle: a day, "Conversation compacted".
    pub fn divider(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
            icon: None,
            leading: None,
            divider: true,
        }
    }

    /// Something before the text instead of the icon: an avatar.
    #[must_use]
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }
}

impl RenderOnce for Marker {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, border) = (theme.muted_foreground, theme.border);
        let text = Label::secondary(self.text.clone()).id((self.id.clone(), "text"));
        let marker = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Note)
            .aria_label(self.text)
            .flex()
            .items_center()
            .gap(Space::Sm);
        if self.divider {
            marker
                .child(div().flex_1().h(Space::Xxs).border_b_1().border_color(border))
                .child(text)
                .child(div().flex_1().h(Space::Xxs).border_b_1().border_color(border))
        } else {
            marker
                .children(self.leading)
                .children(self.icon.map(|icon| Icon::new(icon).text_color(muted)))
                .child(text)
        }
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
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (border, accent, active, muted) = (theme.border, theme.primary, theme.list_active, theme.muted_foreground);
        let radius = Radius::Lg.get(cx);
        let id = self.id.clone();
        let choices = self
            .choices
            .into_iter()
            .enumerate()
            .map(|(index, (label, description))| {
                let selected = self.selected == Some(index);
                let on_choose = self.on_choose.clone();
                div()
                    .id(child_id(&id, index))
                    .test_support()
                    .role(Role::RadioButton)
                    .aria_label(label.clone())
                    .aria_selected(selected)
                    .flex()
                    .items_start()
                    .gap(Space::Md)
                    .p(Space::Md)
                    .rounded(radius)
                    .border_1()
                    .border_color(if selected { accent } else { border })
                    .when(selected, |choice| choice.bg(active))
                    .when_some(on_choose, |choice, handler| {
                        choice.on_click(move |_, window, cx| handler(&index, window, cx))
                    })
                    .child(
                        div()
                            .mt(Space::Xxs)
                            .size(Space::Lg)
                            .flex_shrink_0()
                            .rounded_full()
                            .border_1()
                            .border_color(if selected { accent } else { muted })
                            .when(selected, |dot| dot.border_4()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                Label::new(label)
                                    .id(child_id(&id, index + 100))
                                    .font_weight(FontWeight::MEDIUM),
                            )
                            .children(
                                description
                                    .map(|description| Label::secondary(description).id(child_id(&id, index + 200))),
                            ),
                    )
                    .child(Kbd::new(
                        child_id(&id, index + 300),
                        gpui_kit::Keystroke::parse(KEYS[index % KEYS.len()]).unwrap_or_default(),
                    ))
            });
        div()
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
            }))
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

impl std::fmt::Debug for TraceStep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TraceStep")
            .field("label", &self.label)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}
