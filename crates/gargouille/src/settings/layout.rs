//! How a settings page is laid out: sections one under the other at reading width, each a quiet
//! label and a rule over its rows on one muted surface. Two of these the catalogue lacks; each is
//! one helper here, built from `gargouille-ui` components, until the catalogue has it.

use gargouille_ui::tokens::{Radius, Space, Width};
use gargouille_ui::{Item, ItemGroup, ItemVariant, Label, Separator};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, ElementId, Role, SharedString, TestSupportExt as _, div};

/// A column, filling its parent.
pub(super) fn column() -> Div {
    div().flex().flex_col().min_h_0().min_w_0()
}

/// A page of settings `id`, named `label`: its sections one under the other, at reading width,
/// scrolling when they are taller than the window.
pub(super) fn page(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    sections: impl IntoIterator<Item = AnyElement>,
) -> impl IntoElement {
    column().flex_1().h_full().child(
        column()
            .id(id)
            .test_support()
            .role(Role::Region)
            .aria_label(label)
            .size_full()
            .overflow_y_scroll()
            .child(
                column()
                    .w_full()
                    .max_w(Width::Reading)
                    .px(Space::Xl)
                    .py(Space::Lg)
                    .gap(Space::Xl)
                    .children(sections),
            ),
    )
}

/// A titled part of a form: its name and a rule, then its body.
///
/// Stands in for the catalogue's form section (shadcn's field set legend), which it lacks:
/// [#271](https://github.com/axel7083/gargouille/issues/271). Swap it for that component once it
/// exists.
pub(super) fn form_section(id: &str, title: impl Into<SharedString>, body: impl IntoElement) -> AnyElement {
    column()
        .gap(Space::Sm)
        .child(
            div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(Label::secondary(title).id(ElementId::Name(format!("{id}-title").into())))
                .child(
                    Separator::horizontal()
                        .id(ElementId::Name(format!("{id}-rule").into()))
                        .flex_1(),
                ),
        )
        .child(body)
        .into_any_element()
}

/// Fields side by side, sharing the row's width.
///
/// Stands in for the catalogue's multi-field row, which it lacks:
/// [#272](https://github.com/axel7083/gargouille/issues/272). Swap it for that component once it
/// exists.
pub(super) fn field_row(fields: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    div()
        .flex()
        .gap(Space::Md)
        .children(fields.into_iter().map(|field| div().flex_1().min_w_0().child(field)))
        .into_any_element()
}

/// Rows on one muted surface, as an IDE groups the rows of a settings page: an [`ItemGroup`] in
/// a muted [`Item`], the catalogue having no surface of its own for it.
pub(super) fn surface(id: &str, label: impl Into<SharedString>, rows: ItemGroup, cx: &App) -> AnyElement {
    Item::new(ElementId::Name(format!("{id}-surface").into()))
        .variant(ItemVariant::Muted)
        .label(label)
        .header(rows)
        .p(Space::Xxs)
        .gap_0()
        .rounded(Radius::Lg.get(cx))
        .into_any_element()
}
