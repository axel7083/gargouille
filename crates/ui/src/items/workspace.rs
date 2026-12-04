use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button as KitButton, ButtonVariants as _};
use gpui_kit::component::menu::DropdownMenu as _;
use gpui_kit::component::{ActiveTheme as _, Icon};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FontWeight, SharedString, Window, div};

use crate::tokens::{ActiveDensity as _, Row, Space, Typography, TypographyExt as _};
use crate::{Avatar, Label, Menu};

type MenuBuilder = Rc<dyn Fn(&mut Window, &mut App) -> Menu>;

/// Which workspace the window shows (personal, work…), and the menu to change it: the first
/// thing in the window, since everything else belongs to a workspace.
#[derive(IntoElement)]
pub struct WorkspaceSwitcher {
    id: ElementId,
    name: SharedString,
    detail: Option<SharedString>,
    menu: MenuBuilder,
}

impl WorkspaceSwitcher {
    /// Shows the workspace `name`; a click opens the menu `menu` builds (the workspaces, checked
    /// on the current one, then "Add a workspace").
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        menu: impl Fn(&mut Window, &mut App) -> Menu + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            detail: None,
            menu: Rc::new(menu),
        }
    }

    /// A line under the name: "3 connections".
    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

impl RenderOnce for WorkspaceSwitcher {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let height = cx.density().row_height(Row::TwoLines);
        let muted = cx.theme().muted_foreground;
        let menu = self.menu;
        KitButton::new(self.id.clone())
            .ghost()
            .accessibility_label(self.name.clone())
            .w_full()
            .h(height)
            .px(Space::Xs)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(Avatar::new((self.id.clone(), "avatar"), self.name.clone()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .items_start()
                            .child(
                                Label::new(self.name)
                                    .id((self.id.clone(), "name"))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .truncate(),
                            )
                            .children(self.detail.map(|detail| {
                                Label::new(detail)
                                    .id((self.id, "detail"))
                                    .typography(Typography::Sm)
                                    .muted(true)
                            })),
                    )
                    .child(Icon::new(IconName::ChevronsUpDown).text_color(muted)),
            )
            .dropdown_menu(move |popup, window, cx| menu(window, cx).fill(popup, window, cx))
    }
}

impl std::fmt::Debug for WorkspaceSwitcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkspaceSwitcher")
            .field("id", &self.id)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}
