//! A session's settings in the composer's toolbar: its config options, how full its context is.

use std::rc::Rc;

use gargouille_model::agent::{ConfigChoice, ConfigChoices, ConfigKind, ConfigOption, ConfigValue};
use gpui_kit::StyleRefinement;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{ControlSize, Space};
use crate::{Button, ButtonVariant, DropdownMenu, Label, Menu, MenuItem, Progress, Toggle};

type ConfigHandler = Rc<dyn Fn(&ConfigValue, &mut Window, &mut App)>;

/// One of a session's config options (model, mode, effort…), in the composer's toolbar: a menu
/// of the agent's values showing the current one, or a toggle for one that is on or off.
#[derive(IntoElement)]
pub struct ConfigPicker {
    style: StyleRefinement,
    id: ElementId,
    option: ConfigOption,
    on_set: ConfigHandler,
}

impl ConfigPicker {
    /// `option`, as the agent offers it; `on_set` sets a value.
    pub fn new(
        id: impl Into<ElementId>,
        option: ConfigOption,
        on_set: impl Fn(&ConfigValue, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            option,
            on_set: Rc::new(on_set),
        }
    }
}

impl RenderOnce for ConfigPicker {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let on_set = self.on_set;
        div().flex().refine_style(&style).child(match self.option.kind {
            ConfigKind::Boolean { current } => Toggle::new(self.id, self.option.name)
                .checked(current)
                .size(ControlSize::Sm)
                .on_click(move |checked, window, cx| on_set(&ConfigValue::Boolean(*checked), window, cx))
                .into_any_element(),
            ConfigKind::Select { current, options } => {
                let all: Vec<&ConfigChoice> = match &options {
                    ConfigChoices::Flat(choices) => choices.iter().collect(),
                    ConfigChoices::Grouped(groups) => groups.iter().flat_map(|group| &group.options).collect(),
                };
                let label = all
                    .iter()
                    .find(|choice| choice.value == current)
                    .map_or_else(|| self.option.name.clone(), |choice| choice.name.clone());
                DropdownMenu::new(
                    Button::new(self.id, label)
                        .variant(ButtonVariant::Ghost)
                        .size(ControlSize::Sm),
                    move |_, _| {
                        let item = |choice: &ConfigChoice| {
                            let on_set = on_set.clone();
                            let value = ConfigValue::Id(choice.value.clone());
                            MenuItem::new(choice.name.clone())
                                .checked(choice.value == current)
                                .on_click(move |_, window, cx| on_set(&value, window, cx))
                        };
                        match &options {
                            ConfigChoices::Flat(choices) => {
                                choices.iter().fold(Menu::new(), |menu, choice| menu.item(item(choice)))
                            }
                            ConfigChoices::Grouped(groups) => groups.iter().fold(Menu::new(), |menu, group| {
                                group
                                    .options
                                    .iter()
                                    .fold(menu.header(group.name.clone()), |menu, choice| menu.item(item(choice)))
                            }),
                        }
                    },
                )
                .into_any_element()
            }
        })
    }
}

impl Styled for ConfigPicker {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ConfigPicker {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigPicker")
            .field("id", &self.id)
            .field("option", &self.option.id)
            .finish_non_exhaustive()
    }
}

/// How full a session's context is: a small bar and its share, and what the session cost.
#[derive(Debug, IntoElement)]
pub struct ContextUsage {
    style: StyleRefinement,
    id: ElementId,
    used: u64,
    size: u64,
    label: SharedString,
    cost: Option<SharedString>,
    warn_at: u8,
}

impl ContextUsage {
    /// `used` tokens of `size`; `label` says it in words ("62% of the context used").
    pub fn new(id: impl Into<ElementId>, used: u64, size: u64, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            used,
            size,
            label: label.into(),
            cost: None,
            warn_at: WARN_AT,
        }
    }

    /// From which share of the context, in percent, it shows in the warning colour; 80 by
    /// default, 101 never.
    #[must_use]
    pub fn warn_at(mut self, percent: u8) -> Self {
        self.warn_at = percent;
        self
    }

    /// What the session cost so far, written for the user ("$0.42").
    #[must_use]
    pub fn cost(mut self, cost: impl Into<SharedString>) -> Self {
        self.cost = Some(cost.into());
        self
    }
}

/// From which share of the context, in percent, a [`ContextUsage`] warns by default: an agent
/// compacts or stops near the end.
const WARN_AT: u8 = 80;

/// The share of `size` that `used` is, in percent, kept between 0 and 100.
fn share(used: u64, size: u64) -> u8 {
    if size == 0 {
        return 0;
    }
    u8::try_from((used.min(size) * 100) / size).unwrap_or(100)
}

impl RenderOnce for ContextUsage {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let share = share(self.used, self.size);
        let warning = share >= self.warn_at;
        let warning_color = cx.theme().warning;
        let text = match &self.cost {
            Some(cost) => format!("{share}% · {cost}"),
            None => format!("{share}%"),
        };
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Status)
            .aria_label(self.label.clone())
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(
                div().w(Space::Xl).child(
                    Progress::new((self.id.clone(), "bar"), self.label)
                        .value(f32::from(share))
                        .warning(warning),
                ),
            )
            .child(
                Label::secondary(text)
                    .id((self.id, "text"))
                    .when(warning, |text| text.text_color(warning_color)),
            ))
        .refine_style(&style)
    }
}

impl Styled for ContextUsage {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_share_of_the_context_stays_in_bounds() {
        assert_eq!(share(62, 100), 62);
        assert_eq!(share(150, 100), 100);
        assert_eq!(share(1, 0), 0);
    }
}
