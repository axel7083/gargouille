//! What is attached to a message before it is sent: an image, a file.

use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::{ActiveTheme as _, Icon, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FocusHandle, ImageSource, MouseButton, ObjectFit, Role, SharedString,
    StyleRefinement, TestSupportExt as _, Window, div, img,
};

use crate::Label;
use crate::display::ChipRemove;
use crate::keyboard;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _, Width};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// What an attachment shows before its name.
enum Preview {
    /// The image itself, small.
    Image(ImageSource),
    /// A file's icon.
    File,
}

/// Something attached to a message before it is sent, in a [`Composer`](crate::Composer): an
/// image as its thumbnail, a file as its icon, with its name and what it is ("PNG · 240 KB"), or
/// what keeps it from being sent ("This agent doesn't take images"). A remove button, a tab
/// stop.
///
/// Follows the attachments of [shadcn-svelte's AI elements](https://www.shadcn-svelte.com/docs/components)'
/// prompt input.
#[derive(IntoElement)]
pub struct AttachmentChip {
    style: StyleRefinement,
    id: ElementId,
    name: SharedString,
    preview: Preview,
    detail: Option<SharedString>,
    problem: Option<SharedString>,
    open: Option<(SharedString, ClickHandler)>,
    remove: Option<(SharedString, ClickHandler)>,
    remove_focus: Option<FocusHandle>,
}

impl AttachmentChip {
    /// An image named `name` ("screenshot.png"), its thumbnail drawn from `source`.
    pub fn image(id: impl Into<ElementId>, name: impl Into<SharedString>, source: impl Into<ImageSource>) -> Self {
        Self::new(id.into(), name.into(), Preview::Image(source.into()))
    }

    /// A file named `name` ("release.yaml").
    pub fn file(id: impl Into<ElementId>, name: impl Into<SharedString>) -> Self {
        Self::new(id.into(), name.into(), Preview::File)
    }

    fn new(id: ElementId, name: SharedString, preview: Preview) -> Self {
        Self {
            style: StyleRefinement::default(),
            id,
            name,
            preview,
            detail: None,
            problem: None,
            open: None,
            remove: None,
            remove_focus: None,
        }
    }

    /// Its id.
    pub(crate) fn id(&self) -> &ElementId {
        &self.id
    }

    /// Its ×'s focus, given by the [`Composer`](crate::Composer) it is in, which moves the focus
    /// when it goes.
    pub(crate) fn remove_focus(mut self, focus: FocusHandle) -> Self {
        self.remove_focus = Some(focus);
        self
    }

    /// What it is, under its name: its kind and size ("PNG · 240 KB").
    #[must_use]
    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// What keeps it from being sent, in place of its detail ("This agent doesn't take
    /// images"): said before sending, never dropped silently.
    #[must_use]
    pub fn problem(mut self, problem: impl Into<SharedString>) -> Self {
        self.problem = Some(problem.into());
        self
    }

    /// Makes an image's thumbnail a button named `label` ("Preview screenshot.png"), and what it
    /// does: a click, Enter or Space shows the image larger. A click leaves the focus where it was
    /// (the composer's field). Nothing on a file.
    #[must_use]
    pub fn on_open(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.open = Some((label.into(), Rc::new(handler)));
        self
    }

    /// A × that removes it, named `label` ("Remove screenshot.png"), its tooltip too, and what it
    /// does: Enter, Space, Backspace or Delete on it removes it too. In a
    /// [`Composer`](crate::Composer), the focus then goes to the previous chip's × (else the
    /// next one's, else the field), so the keyboard keeps its place.
    #[must_use]
    pub fn on_remove(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.remove = Some((label.into(), Rc::new(handler)));
        self
    }
}

/// What the chip `id` shows before its name: an image small, a button when it opens (`open`, its
/// label and what it does), or a file's icon.
fn thumbnail(
    id: &ElementId,
    preview: Preview,
    open: Option<(SharedString, ClickHandler)>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme();
    let shown = div()
        .size(ControlSize::Lg.height())
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(Radius::Sm.get(cx))
        .overflow_hidden()
        .bg(theme.muted);
    let source = match preview {
        Preview::Image(source) => source,
        Preview::File => {
            return shown
                .child(Icon::new(IconName::File).text_color(theme.muted_foreground))
                .into_any_element();
        }
    };
    let shown = shown.child(img(source).size_full().object_fit(ObjectFit::Cover));
    let Some((label, handler)) = open else {
        return shown.into_any_element();
    };
    let id = ElementId::from((id.clone(), "open"));
    let (focus, ring) = keyboard::tab_stop(&id, window, cx);
    shown
        .id(id)
        .test_support()
        .role(Role::Button)
        .aria_label(label)
        .cursor_pointer()
        .track_focus(&focus)
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(move |event, window, cx| handler(event, window, cx))
        .when(ring, |shown| shown.focus_ring_style(window, cx))
        .into_any_element()
}

impl RenderOnce for AttachmentChip {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let theme = cx.theme();
        let (background, border, muted, warning) =
            (theme.background, theme.border, theme.muted_foreground, theme.warning);
        let id = self.id.clone();
        let preview = thumbnail(&id, self.preview, self.open, window, cx);
        // What keeps it from being sent shows on its edge too, not only in words.
        let edge = if self.problem.is_some() { warning } else { border };
        let second = match (self.problem, self.detail) {
            (Some(problem), _) => Some(
                div()
                    .flex()
                    .items_start()
                    .gap(Space::Xxs)
                    .text_color(warning)
                    .child(Icon::new(IconName::CircleAlert).size(Typography::Xs.line_height()))
                    .child(
                        // Said whole, on as many lines as it takes: never cut short.
                        Label::new(problem)
                            .id((id.clone(), "problem"))
                            .typography(Typography::Xs)
                            .text_color(warning)
                            .min_w_0(),
                    )
                    .into_any_element(),
            ),
            (None, Some(detail)) => Some(
                Label::secondary(detail)
                    .id((id.clone(), "detail"))
                    .typography(Typography::Xs)
                    .truncate()
                    .into_any_element(),
            ),
            (None, None) => None,
        };
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.name.clone())
            .flex()
            .items_center()
            .gap(Space::Sm)
            .p(Space::Xs)
            .pr(Space::Sm)
            .rounded(Radius::Md.get(cx))
            .bg(background)
            .border_1()
            .border_color(edge)
            .child(preview)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .max_w(Width::Field)
                    .child(
                        Label::new(self.name)
                            .id((id.clone(), "name"))
                            .typography(Typography::Sm)
                            .truncate(),
                    )
                    .children(second),
            )
            .children(self.remove.map(|(label, handler)| {
                let remove = ChipRemove::new((id, "remove"), label, handler);
                let remove = match &self.remove_focus {
                    Some(focus) => remove.track_focus(focus),
                    None => remove,
                };
                // The × a line of the chip's text tall, in its quiet colour.
                div().typography(Typography::Sm).text_color(muted).child(remove)
            })))
        .refine_style(&style)
    }
}

impl Styled for AttachmentChip {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for AttachmentChip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AttachmentChip")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("problem", &self.problem)
            .finish_non_exhaustive()
    }
}
