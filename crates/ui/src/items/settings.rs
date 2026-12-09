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
/// of the agent's values whose button says the option and its current value ("Mode: Plan"), or
/// a toggle for one that is on or off.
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
                // The option's name, then its value ("Mode: Plan"): beside a switch ("Fast mode"),
                // a value alone does not say what it sets.
                let label = match all.iter().find(|choice| choice.value == current) {
                    Some(choice) => format!("{}: {}", self.option.name, choice.name),
                    None => self.option.name.clone(),
                };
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

type OptionHandler = Rc<dyn Fn(&str, &ConfigValue, &mut Window, &mut App)>;

/// A session's config options in one menu, opened from one button of the composer's toolbar:
/// each option with values a titled section, its current value checked; then, after a line, each
/// one that is on or off as a switch. The button says the first option's value, then those
/// switched on ("Auto · Ultracode"), so the toolbar keeps its room whatever the agent offers.
///
/// The model keeps a [`ConfigPicker`] of its own, before it.
#[derive(IntoElement)]
pub struct ConfigMenu {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    options: Vec<ConfigOption>,
    on_set: OptionHandler,
}

impl ConfigMenu {
    /// `options`, in the agent's order; `label` names the button for assistive technology
    /// ("Session settings"); `on_set` sets an option, given its id, to a value.
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        options: Vec<ConfigOption>,
        on_set: impl Fn(&str, &ConfigValue, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            options,
            on_set: Rc::new(on_set),
        }
    }

    /// What the button says: the first option's value, then the options switched on.
    fn summary(&self) -> String {
        let value = self.options.iter().find_map(|option| match &option.kind {
            ConfigKind::Select { current, options } => choices(options)
                .into_iter()
                .find(|choice| choice.value == *current)
                .map(|choice| choice.name.clone()),
            ConfigKind::Boolean { .. } => None,
        });
        let on = self.options.iter().filter_map(|option| match option.kind {
            ConfigKind::Boolean { current: true } => Some(option.name.clone()),
            _ => None,
        });
        value.into_iter().chain(on).collect::<Vec<_>>().join(" · ")
    }

    /// The menu: a section per option with values, lines between them, then a switch per option
    /// on or off.
    fn menu(options: &[ConfigOption], on_set: &OptionHandler) -> Menu {
        let selects = options.iter().filter_map(|option| match &option.kind {
            ConfigKind::Select {
                current,
                options: values,
            } => Some((option, current, values)),
            ConfigKind::Boolean { .. } => None,
        });
        let mut menu = selects.fold(Menu::new(), |menu, (option, current, values)| {
            let item = |choice: &ConfigChoice| {
                let (on_set, id, value) = (on_set.clone(), option.id.clone(), ConfigValue::Id(choice.value.clone()));
                MenuItem::new(choice.name.clone())
                    .checked(choice.value == *current)
                    .on_click(move |_, window, cx| on_set(&id, &value, window, cx))
            };
            let menu = if menu.is_empty() { menu } else { menu.separator() }.header(option.name.clone());
            match values {
                ConfigChoices::Flat(values) => values.iter().fold(menu, |menu, choice| menu.item(item(choice))),
                ConfigChoices::Grouped(groups) => groups.iter().enumerate().fold(menu, |menu, (index, group)| {
                    let menu = if index == 0 { menu } else { menu.separator() };
                    group.options.iter().fold(menu, |menu, choice| menu.item(item(choice)))
                }),
            }
        });
        let switches: Vec<_> = options
            .iter()
            .filter_map(|option| match option.kind {
                ConfigKind::Boolean { current } => Some((option, current)),
                ConfigKind::Select { .. } => None,
            })
            .collect();
        if !switches.is_empty() && !menu.is_empty() {
            menu = menu.separator();
        }
        switches.into_iter().fold(menu, |menu, (option, current)| {
            let (on_set, id) = (on_set.clone(), option.id.clone());
            menu.switch(option.name.clone(), current, move |on, window, cx| {
                on_set(&id, &ConfigValue::Boolean(*on), window, cx);
            })
        })
    }
}

impl ConfigMenu {
    /// Its menu, drawn open in place: for the stories.
    #[cfg(feature = "stories")]
    pub(crate) fn preview(self, window: &mut Window, cx: &mut App) -> gpui_kit::AnyElement {
        Self::menu(&self.options, &self.on_set).preview(window, cx)
    }
}

/// Every value of an option, groups flattened.
fn choices(options: &ConfigChoices) -> Vec<&ConfigChoice> {
    match options {
        ConfigChoices::Flat(choices) => choices.iter().collect(),
        ConfigChoices::Grouped(groups) => groups.iter().flat_map(|group| &group.options).collect(),
    }
}

impl RenderOnce for ConfigMenu {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let summary = self.summary();
        let text = if summary.is_empty() {
            self.label.clone()
        } else {
            summary.clone().into()
        };
        let name: SharedString = if summary.is_empty() {
            self.label.clone()
        } else {
            format!("{}: {summary}", self.label).into()
        };
        let (options, on_set) = (self.options, self.on_set);
        div().flex().refine_style(&style).child(DropdownMenu::new(
            Button::new(self.id, text)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .tooltip(name),
            move |_, _| Self::menu(&options, &on_set),
        ))
    }
}

impl Styled for ConfigMenu {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ConfigMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConfigMenu")
            .field("id", &self.id)
            .field("options", &self.options.len())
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
