//! Parts the list editors share.

use gpui_kit::prelude::*;
use gpui_kit::{App, ClickEvent, ElementId, FocusHandle, SharedString, Window, div};

use crate::tokens::ControlSize;
use crate::{Button, ButtonVariant, IconName};

/// A small ghost button with an icon alone, named `label` (its tooltip too).
pub(crate) fn tool(id: ElementId, icon: IconName, label: SharedString) -> Button {
    Button::icon(id, icon, label)
        .variant(ButtonVariant::Ghost)
        .size(ControlSize::Sm)
}

/// A list editor's add button, `{list}-add`, under its rows, its focus tracked by `focus` so that
/// the list can give it the focus once its last row is removed.
pub(crate) fn add_button<H: Fn(&ClickEvent, &mut Window, &mut App) + 'static>(
    list: &ElementId,
    label: SharedString,
    focus: &FocusHandle,
    handler: H,
) -> impl IntoElement + use<H> {
    div().flex().child(
        Button::new(ElementId::Name(format!("{list}-add").into()), label)
            .leading_icon(IconName::Plus)
            .variant(ButtonVariant::Ghost)
            .size(ControlSize::Sm)
            .track_focus(focus)
            .on_click(handler),
    )
}

/// The focus handle of a list editor's add button, kept with the list.
pub(crate) fn add_focus(list: &ElementId, window: &mut Window, cx: &mut App) -> FocusHandle {
    window
        .use_keyed_state((list.clone(), "add-focus"), cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone()
}

/// The id of a part of a list editor's row: `{list}-{key}-{part}`, or the row's own with no part.
/// `key` is the row's own (its state's entity), so a part keeps its row, and its focus, as rows move.
pub(crate) fn row_id(list: &ElementId, key: gpui_kit::EntityId, part: Option<&str>) -> ElementId {
    match part {
        Some(part) => ElementId::Name(format!("{list}-{key}-{part}").into()),
        None => ElementId::Name(format!("{list}-{key}").into()),
    }
}
