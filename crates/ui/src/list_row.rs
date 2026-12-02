use std::rc::Rc;

use gpui_kit::component::label::Label;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, Role, SharedString, StyleRefinement, TestSupportExt as _, Window, div,
};

use crate::MetaLabel;
use crate::tokens::{ActiveDensity as _, Row, Space, Typography, TypographyExt as _};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// One row of a list: a leading icon, a title on one line, a meta line under it, trailing
/// elements (badges). Always the density's [`Row::TwoLines`] height, so virtual lists can draw
/// only what is visible.
///
/// ```ignore
/// ListRow::new(("inbox-row", ix)).leading(ItemIcon::new(kind, state)).title("Add a cache")
///     .meta("acme/widget · review requested").selected(true).on_click(|_, _, _| {})
/// ```
#[derive(IntoElement)]
pub struct ListRow {
    id: ElementId,
    title: SharedString,
    meta: Option<SharedString>,
    leading: Option<AnyElement>,
    trailing: Vec<AnyElement>,
    selected: bool,
    muted: bool,
    on_click: Option<ClickHandler>,
    style: StyleRefinement,
}

impl ListRow {
    /// A row with the given element id.
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            title: SharedString::default(),
            meta: None,
            leading: None,
            trailing: Vec::new(),
            selected: false,
            muted: false,
            on_click: None,
            style: StyleRefinement::default(),
        }
    }

    /// Its title, also its accessible name.
    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = title.into();
        self
    }

    /// The line under the title.
    #[must_use]
    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = Some(meta.into());
        self
    }

    /// What comes before the title: an icon.
    #[must_use]
    pub fn leading(mut self, element: impl IntoElement) -> Self {
        self.leading = Some(element.into_any_element());
        self
    }

    /// Something after the title, at the end of the row; repeat for several.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing.push(element.into_any_element());
        self
    }

    /// Whether it is the selected row.
    #[must_use]
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Dims the title: something already handled (done).
    #[must_use]
    pub fn muted(mut self, muted: bool) -> Self {
        self.muted = muted;
        self
    }

    /// What a click does.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl Styled for ListRow {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl RenderOnce for ListRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let height = cx.density().row_height(Row::TwoLines);
        let theme = cx.theme();
        let title_color = if self.muted {
            theme.muted_foreground
        } else {
            theme.foreground
        };
        let on_click = self.on_click;
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::ListItem)
            .aria_label(self.title.clone())
            .aria_selected(self.selected)
            .h(height)
            .w_full()
            .flex()
            .items_center()
            .gap(Space::Md)
            .px(Space::Md)
            .border_b_1()
            .border_color(theme.border)
            .when(self.selected, |row| row.bg(theme.list_active))
            .when(!self.selected, |row| row.hover(|row| row.bg(theme.list_hover)))
            .when_some(on_click, |row, handler| {
                row.cursor_pointer()
                    .on_click(move |event, window, cx| handler(event, window, cx))
            })
            .children(self.leading)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        Label::new(self.title)
                            .typography(Typography::Md)
                            .text_color(title_color)
                            .truncate(),
                    )
                    .children(self.meta.map(|meta| MetaLabel::new(meta).id((self.id, "meta")))),
            )
            .children(self.trailing)
            .refine_style(&self.style)
    }
}

impl std::fmt::Debug for ListRow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ListRow")
            .field("id", &self.id)
            .field("title", &self.title)
            .field("selected", &self.selected)
            .finish_non_exhaustive()
    }
}
