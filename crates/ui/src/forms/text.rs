use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{
    InlineTokenContext, Input as KitInput, InputState, Textarea as KitTextarea, TextareaState,
};
use gpui_kit::component::{Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Entity, Focusable as _, SharedString, TestSupportExt as _, Window, div};

use crate::tokens::{self, ActiveDensity as _, ControlSize, TypographyExt as _};

/// How strong the ring around a focused text field is, light and dark: soft, so that its border,
/// in the same colour, reads as the edge (shadcn's `ring-ring/50` on a neutral ring; ours is the
/// accent, stronger). Dark needs more to show on its darker surfaces.
const RING_OPACITY: (f32, f32) = (0.25, 0.4);

/// A text field with its edge, drawn here rather than by gpui-kit so that every field shows the
/// same focus: a border that takes the ring's colour, and a soft ring outside it, never a second
/// border on top of the first. The ring takes no room: its container leaves it
/// [`Space::Xs`](crate::tokens::Space::Xs) to show in. The field fills what holds it, which
/// takes the caller's style.
fn framed<E: Styled + IntoElement>(
    id: &ElementId,
    field: E,
    focused: bool,
    style: &StyleRefinement,
    window: &Window,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let ring = tokens::focus_ring().to_pixels(window.rem_size());
    let field = field
        .w_full()
        .border_1()
        .border_color(if focused { theme.ring } else { theme.input });
    let part = |name: &'static str| ElementId::NamedChild(std::sync::Arc::new(id.clone()), name.into());
    div()
        .id(part("frame"))
        .test_support()
        .relative()
        .flex()
        .flex_col()
        .child(field)
        .when(focused, |frame| {
            // Outside the border, concentric with its corners.
            frame.child(
                div()
                    .id(ElementId::NamedChild(
                        std::sync::Arc::new(id.clone()),
                        "focus-ring".into(),
                    ))
                    .test_support()
                    .absolute()
                    .top(-ring)
                    .left(-ring)
                    .right(-ring)
                    .bottom(-ring)
                    .border(ring)
                    .border_color(theme.ring.opacity(if theme.is_dark() {
                        RING_OPACITY.1
                    } else {
                        RING_OPACITY.0
                    }))
                    .rounded(theme.radius + ring),
            )
        })
        .refine_style(style)
        .into_any_element()
}

/// One line of text the user types: a name, a URL, a search.
///
/// Follows [shadcn-svelte's input](https://www.shadcn-svelte.com/docs/components/input) and
/// [input group](https://www.shadcn-svelte.com/docs/components/input-group) (an icon before, an
/// element after). Its text, placeholder and events live in an [`InputState`].
#[derive(IntoElement)]
pub struct Input {
    style: StyleRefinement,
    state: Entity<InputState>,
    id: ElementId,
    label: SharedString,
    leading_icon: Option<IconName>,
    trailing: Option<AnyElement>,
    cleanable: bool,
    disabled: bool,
    bare: bool,
    size: Option<ControlSize>,
}

impl Input {
    /// An input showing `state`; `label` is its accessible name (a [`Field`](crate::Field) shows
    /// it).
    pub fn new(id: impl Into<ElementId>, state: &Entity<InputState>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            state: state.clone(),
            id: id.into(),
            label: label.into(),
            leading_icon: None,
            trailing: None,
            cleanable: false,
            disabled: false,
            bare: false,
            size: None,
        }
    }

    /// An icon before the text: a search glass.
    #[must_use]
    pub fn leading_icon(mut self, icon: IconName) -> Self {
        self.leading_icon = Some(icon);
        self
    }

    /// Something after the text: a unit, a button.
    #[must_use]
    pub fn trailing(mut self, element: impl IntoElement) -> Self {
        self.trailing = Some(element.into_any_element());
        self
    }

    /// A button that clears the text.
    #[must_use]
    pub fn cleanable(mut self, cleanable: bool) -> Self {
        self.cleanable = cleanable;
        self
    }

    /// Whether it can be typed into.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Without its own border and background: inside something that draws them, a composer.
    #[must_use]
    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }
}

impl RenderOnce for Input {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let focused = !self.disabled && self.state.read(cx).focus_handle(cx).is_focused(window);
        let id = self.id.clone();
        let mut input = KitInput::new(&self.state)
            .id(self.id)
            .aria_label(self.label)
            .with_size(size.content())
            .cleanable(self.cleanable)
            .disabled(self.disabled)
            .appearance(!self.bare)
            // Its edge is drawn here: one focus for every text field.
            .bordered(false)
            .h(size.height())
            .typography(size.typography());
        if let Some(icon) = self.leading_icon {
            input = input.prefix(Icon::new(icon));
        }
        if let Some(trailing) = self.trailing {
            input = input.suffix(trailing);
        }
        if self.bare {
            input.refine_style(&style).into_any_element()
        } else {
            framed(&id, input, focused, &style, window, cx)
        }
    }
}

impl Styled for Input {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// Several lines of text the user types: a comment, a description.
///
/// Follows [shadcn-svelte's textarea](https://www.shadcn-svelte.com/docs/components/textarea).
#[derive(IntoElement)]
pub struct Textarea {
    style: StyleRefinement,
    state: Entity<TextareaState>,
    id: ElementId,
    label: SharedString,
    disabled: bool,
    bare: bool,
    size: Option<ControlSize>,
    token: Option<TokenRenderer>,
}

type TokenRenderer = Rc<dyn Fn(&InlineTokenContext, &mut Window, &mut App) -> AnyElement>;

impl Textarea {
    /// A text area showing `state`; `label` is its accessible name.
    pub fn new(id: impl Into<ElementId>, state: &Entity<TextareaState>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            state: state.clone(),
            id: id.into(),
            label: label.into(),
            disabled: false,
            bare: false,
            size: None,
            token: None,
        }
    }

    /// Without its border and background: inside something that draws them, a composer.
    #[must_use]
    pub fn bare(mut self, bare: bool) -> Self {
        self.bare = bare;
        self
    }

    /// Its size, instead of the density's: its text and padding.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// How a token of its state (an item, a person written inline) is drawn: one unit the caret
    /// steps over.
    #[must_use]
    pub fn token<E: IntoElement>(
        mut self,
        render: impl Fn(&InlineTokenContext, &mut Window, &mut App) -> E + 'static,
    ) -> Self {
        self.token = Some(Rc::new(move |token, window, cx| {
            render(token, window, cx).into_any_element()
        }));
        self
    }

    /// Whether it can be typed into.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Textarea {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let focused = !self.disabled && self.state.read(cx).focus_handle(cx).is_focused(window);
        let id = self.id.clone();
        let textarea = KitTextarea::new(&self.state)
            .accessibility_id(self.id.to_string())
            .aria_label(self.label)
            .disabled(self.disabled)
            .appearance(!self.bare)
            // Its edge is drawn here: one focus for every text field.
            .bordered(false)
            .with_size(size.content())
            .typography(size.typography());
        let textarea = match self.token {
            Some(render) => textarea.token(move |token, window, cx| render(token, window, cx)),
            None => textarea,
        };
        if self.bare {
            textarea.refine_style(&style).into_any_element()
        } else {
            framed(&id, textarea, focused, &style, window, cx)
        }
    }
}

impl Styled for Textarea {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Input")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Textarea {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Textarea")
            .field("id", &self.id)
            .field("label", &self.label)
            .finish_non_exhaustive()
    }
}
