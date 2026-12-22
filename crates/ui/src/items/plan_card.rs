//! The plan of a session's agent above its composer: always in view while the session works.

use std::rc::Rc;

use gargouille_model::agent::{PlanEntry, PlanStatus};
use gpui_kit::component::{ActiveTheme as _, Icon, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, StyleRefinement, Window, div};

use super::subagents::{count_slot, count_width};
use super::work_card::{ToggleHandler, bar_width, card, line};
use crate::tokens::{Space, Typography};
use crate::{Collapsible, IconName, Plan, PlanBar};

/// The most lines of an unfolded plan in sight: a longer one scrolls, from the step it is on, so
/// that it never takes the conversation's room.
const LINES: u16 = 10;

/// What the agent of a session plans to do, on a card of its own just above its composer: one
/// line that folds, folded by default, with the step it is on while folded, how far it is as a [`PlanBar`] and
/// a count ("3/6"); open, its steps as a [`Plan`], a long one scrolled to the step it is on. Once
/// every step is done, its line says so in the words of [`done`](Self::done). Without steps, it
/// draws nothing.
///
/// Its header is a disclosure: a tab stop, Enter or Space folds it.
#[derive(IntoElement)]
pub struct PlanCard {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    progress: SharedString,
    entries: Vec<PlanEntry>,
    done: Option<SharedString>,
    open: bool,
    on_toggle: Option<ToggleHandler>,
}

impl PlanCard {
    /// The card, titled `title` ("Plan"), folded; `progress` names its bar: "3 of 6 steps done".
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>, progress: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            progress: progress.into(),
            entries: Vec::new(),
            done: None,
            open: false,
            on_toggle: None,
        }
    }

    /// Adds the steps of the agent's plan.
    #[must_use]
    pub fn entries(mut self, entries: &[PlanEntry]) -> Self {
        self.entries.extend_from_slice(entries);
        self
    }

    /// What its line says once every step is done, in place of the bar: "6 steps done".
    #[must_use]
    pub fn done(mut self, label: impl Into<SharedString>) -> Self {
        self.done = Some(label.into());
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

    /// The step it is on: the first in progress, else the first to do; none once all are done.
    fn current(&self) -> Option<SharedString> {
        let first = |is: PlanStatus| self.entries.iter().find(|entry| entry.status == is);
        first(PlanStatus::InProgress)
            .or_else(|| first(PlanStatus::Pending))
            .map(|entry| entry.content.clone().into())
    }
}

impl RenderOnce for PlanCard {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.entries.is_empty() {
            return gpui_kit::Empty.into_any_element();
        }
        let style = std::mem::take(&mut self.style);
        let id = self.id.clone();
        let current = self.current();
        let (bar_width, measure) = bar_width(&id, window, cx);
        let strip = Collapsible::new((id.clone(), "strip"), self.title.clone())
            .columns()
            .open(self.open);
        let strip = match (current, self.done) {
            (None, Some(done)) => strip
                .description(done)
                .status(Icon::new(IconName::CircleCheck).text_color(cx.theme().success)),
            (current, _) => {
                let steps = self.entries.iter().map(|entry| entry.status);
                let done = steps.clone().filter(|step| *step == PlanStatus::Completed).count();
                let count = SharedString::from(format!("{done}/{}", self.entries.len()));
                let width = count_width(&id, [count.clone()], window, cx);
                strip.when_some(current, Collapsible::folded_description).end(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(Space::Sm)
                        .child(PlanBar::new((id.clone(), "bar"), self.progress, steps).w(bar_width))
                        .child(count_slot(Some(count), (id.clone(), "count").into(), width)),
                )
            }
        };
        let strip = strip.content(
            line().pb(Space::Xs).child(
                Plan::new((id, "steps"), self.title.clone())
                    .steps_only()
                    .entries(&self.entries)
                    .scrolls()
                    .flex_1()
                    .min_w_0()
                    .max_h(Typography::Md.lines(LINES)),
            ),
        );
        let strip = match self.on_toggle {
            Some(handler) => strip.on_toggle(move |open, window, cx| handler(open, window, cx)),
            None => strip,
        };
        card(self.id, cx)
            .role(Role::Group)
            .aria_label(self.title)
            .child(measure)
            .child(strip)
            .refine_style(&style)
            .into_any_element()
    }
}

impl Styled for PlanCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for PlanCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlanCard")
            .field("id", &self.id)
            .field("entries", &self.entries)
            .field("open", &self.open)
            .finish_non_exhaustive()
    }
}
