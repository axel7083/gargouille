use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, ISLAND_GROUP, Label};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The head of a panel: its title and count, then its actions and a button to collapse it.
/// The actions show only while the pointer is over the panel, as in the tool windows of an IDE: a
/// panel at rest is its title and its content, nothing else.
#[derive(IntoElement)]
pub struct PanelHeader {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    count: Option<usize>,
    actions: Vec<AnyElement>,
    collapse: Option<(SharedString, ClickHandler)>,
    show_actions: bool,
}

impl PanelHeader {
    /// The head of the panel `title`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            count: None,
            actions: Vec::new(),
            collapse: None,
            show_actions: false,
        }
    }

    /// How many things the panel holds.
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    /// Adds an action, shown on hover: a ghost icon [`Button`]; repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// A button that collapses the panel, named `label`, shown on hover after the actions.
    #[must_use]
    pub fn on_collapse(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.collapse = Some((label.into(), Rc::new(handler)));
        self
    }

    /// Shows the actions without hover: the panel has the keyboard focus, or a story draws them.
    #[must_use]
    pub fn show_actions(mut self, show: bool) -> Self {
        self.show_actions = show;
        self
    }
}

impl RenderOnce for PanelHeader {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let collapse = self.collapse.map(|(label, handler)| {
            Button::icon((self.id.clone(), "collapse"), IconName::Minus, label)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .on_click(move |event, window, cx| handler(event, window, cx))
        });
        let show = self.show_actions;
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.title.clone())
            .flex_shrink_0()
            .h(ControlSize::Lg.height())
            .flex()
            .items_center()
            .gap(Space::Xs)
            .px(Space::Md)
            .child(
                Label::new(self.title)
                    .id((self.id.clone(), "title"))
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .children(self.count.map(|count| {
                Label::new(count.to_string())
                    .id((self.id, "count"))
                    .typography(Typography::Sm)
                    .muted(true)
            }))
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(Space::Xxs)
                    .when(!show, |actions| {
                        actions.invisible().group_hover(ISLAND_GROUP, |style| style.visible())
                    })
                    .children(self.actions)
                    .children(collapse),
            ))
        .refine_style(&style)
    }
}

impl Styled for PanelHeader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for PanelHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PanelHeader")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
