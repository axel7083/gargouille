use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div};

use crate::theme::ActiveSurfaces as _;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, Collapsible, Label, LineStatus, Spinner};

type Handler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// What folding or unfolding does, given the new state.
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// One piece of a session's background work: a shell command left running, a sub-task. Its
/// state, its name, a detail (how long, its last line), and what can be done with it: stop it,
/// open its output.
#[derive(IntoElement)]
pub struct BackgroundTask {
    id: ElementId,
    name: SharedString,
    status: LineStatus,
    detail: Option<SharedString>,
    output: Option<(SharedString, Handler)>,
    stop: Option<(SharedString, Handler)>,
    stopping: Option<SharedString>,
}

impl BackgroundTask {
    /// A task named `name`, in `status`.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, status: LineStatus) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            status,
            detail: None,
            output: None,
            stop: None,
            stopping: None,
        }
    }

    /// A detail after the name, quieter: "2m 10s", its last line of output.
    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// A button that opens its output, named `label` ("Output").
    #[must_use]
    pub fn on_output(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.output = Some((label.into(), Rc::new(handler)));
        self
    }

    /// A button that stops it, named `label` ("Stop"), shown while it runs.
    #[must_use]
    pub fn on_stop(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.stop = Some((label.into(), Rc::new(handler)));
        self
    }

    /// Asked to stop, not stopped yet: Stop spins, reads `label` ("Stopping…") and is disabled,
    /// so a second click does nothing; the row is described by `label` too, for assistive
    /// technology. Shown while it runs, as Stop is.
    #[must_use]
    pub fn stopping(mut self, label: impl Into<SharedString>) -> Self {
        self.stopping = Some(label.into());
        self
    }

    fn running(&self) -> bool {
        self.status == LineStatus::Running
    }
}

impl RenderOnce for BackgroundTask {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.theme();
        let (muted, danger) = (theme.muted_foreground, theme.danger);
        let running = self.running();
        let status = match self.status {
            LineStatus::Running => Spinner::new((self.id.clone(), "spinner"), self.name.clone())
                .size(ControlSize::Sm)
                .into_any_element(),
            status => {
                let (icon, color) = match status {
                    LineStatus::Failed => (IconName::CircleX, danger),
                    LineStatus::Cancelled => (IconName::CircleSlash, muted),
                    LineStatus::Paused => (IconName::CirclePause, theme.warning),
                    LineStatus::Pending => (IconName::CircleDashed, muted),
                    LineStatus::Done | LineStatus::Running => (IconName::CircleCheck, muted),
                };
                Icon::new(icon).text_color(color).into_any_element()
            }
        };
        let action = |id: &ElementId, name: &'static str, label: SharedString, handler: Handler| {
            Button::new((id.clone(), name), label)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |event, window, cx| handler(event, window, cx))
        };
        let id = self.id.clone();
        // There is no busy state to give assistive technology: the row says it in words.
        let busy = self.stopping.clone().filter(|_| running);
        div()
            .id(self.id)
            .test_support()
            .role(Role::ListItem)
            .aria_label(self.name.clone())
            .when_some(busy, |row, stopping| row.aria_description(stopping))
            .flex()
            .items_center()
            .gap(Space::Sm)
            .min_h(ControlSize::Md.height())
            .child(div().flex_shrink_0().child(status))
            .child(
                Label::new(self.name)
                    .id((id.clone(), "name"))
                    .typography(Typography::Sm)
                    .truncate(),
            )
            .children(self.detail.map(|detail| {
                Label::secondary(detail)
                    .id((id.clone(), "detail"))
                    .typography(Typography::Sm)
                    .truncate()
            }))
            .child(div().flex_1())
            .children(
                self.output
                    .map(|(label, handler)| action(&id, "output", label, handler)),
            )
            .children(match self.stopping {
                // A stop in flight: the owner's words, a spinner, and nothing to click.
                Some(label) => running.then(|| {
                    Button::new((id.clone(), "stop"), label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm)
                        .loading(true)
                        .disabled(true)
                }),
                None => self
                    .stop
                    .filter(|_| running)
                    .map(|(label, handler)| action(&id, "stop", label, handler)),
            })
    }
}

/// A session's background work, on a card of its own just above its composer: one line that
/// folds ("Background · 3 running", a spinner while anything runs), one row a task when open.
/// Folded by default, so the conversation keeps its room. Place it right above the
/// [`Composer`](crate::Composer), a small gap between them; it takes the composer's width.
///
/// The header is a disclosure: a tab stop, Enter or Space folds it; each task's actions are
/// buttons.
#[derive(IntoElement)]
pub struct BackgroundTasks {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    summary: Option<SharedString>,
    open: bool,
    on_toggle: Option<ToggleHandler>,
    tasks: Vec<BackgroundTask>,
}

impl BackgroundTasks {
    /// The card, titled `title` ("Background"), folded.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            summary: None,
            open: false,
            on_toggle: None,
            tasks: Vec::new(),
        }
    }

    /// Where the work stands, after the title: "3 running", "2 running · 1 failed". It also
    /// names the spinner.
    #[must_use]
    pub fn summary(mut self, summary: impl Into<SharedString>) -> Self {
        self.summary = Some(summary.into());
        self
    }

    /// Whether it is open: with [`on_toggle`](Self::on_toggle), its owner's state; without, how
    /// it starts, then it keeps its own.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }

    /// What folding or unfolding does, given the new state.
    #[must_use]
    pub fn on_toggle(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Adds a task.
    #[must_use]
    pub fn task(mut self, task: BackgroundTask) -> Self {
        self.tasks.push(task);
        self
    }
}

impl RenderOnce for BackgroundTasks {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        let border = cx.theme().border;
        let surface = cx.surfaces().inline;
        let radius = Radius::Lg.get(cx);
        let id = self.id.clone();
        let running = self.tasks.iter().any(BackgroundTask::running);
        let spinner_label = self.summary.clone().unwrap_or_else(|| self.title.clone());
        let strip = Collapsible::new((id.clone(), "strip"), self.title.clone())
            .open(self.open)
            .when_some(self.summary, Collapsible::description)
            .when(running, |strip| {
                strip.status(Spinner::new((id.clone(), "spinner"), spinner_label).size(ControlSize::Sm))
            })
            .content(
                div()
                    .id((id.clone(), "tasks"))
                    .test_support()
                    .role(Role::List)
                    .aria_label(self.title)
                    .flex()
                    .flex_col()
                    .px(Space::Sm)
                    .children(self.tasks),
            );
        let strip = match self.on_toggle {
            Some(handler) => strip.on_toggle(move |open, window, cx| handler(open, window, cx)),
            None => strip,
        };
        (div()
            .id(self.id)
            .test_support()
            // As far from every edge: the header's hover band sits in the card, inset as evenly
            // as the kit's other collapsible headers in their list.
            .p(Space::Xs)
            .rounded(radius)
            .border_1()
            .border_color(border)
            .bg(surface)
            .child(strip))
        .refine_style(&style)
    }
}

impl Styled for BackgroundTasks {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for BackgroundTasks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackgroundTasks")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for BackgroundTask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BackgroundTask")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
