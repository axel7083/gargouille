use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::input::{
    IndentInline, InlineTokenContext, Input as KitInput, InputState, MoveDown, MoveUp, OutdentInline,
    Textarea as KitTextarea, TextareaState,
};
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ClipboardItem, ElementId, Entity, Role, SharedString, Window, div};

use crate::SecretLabels;
use crate::tokens::{ActiveDensity as _, ControlSize, TypographyExt as _};

/// One line of text the user types: a name, a URL, a search.
///
/// Follows [shadcn-svelte's input](https://www.shadcn-svelte.com/docs/components/input) and
/// [input group](https://www.shadcn-svelte.com/docs/components/input-group) (an icon before, an
/// element after). Its text, placeholder and events live in an [`InputState`].
#[expect(
    clippy::struct_excessive_bools,
    reason = "a builder's independent switches, one method each"
)]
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
    invalid: bool,
    readonly: bool,
    secret: Option<SecretLabels>,
    size: Option<ControlSize>,
    role: Option<Role>,
    on_up: Option<StepHandler>,
    on_down: Option<StepHandler>,
}

type StepHandler = Box<dyn Fn(&mut Window, &mut App)>;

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
            invalid: false,
            readonly: false,
            secret: None,
            size: None,
            role: None,
            on_up: None,
            on_down: None,
        }
    }

    /// What it is to assistive technology, when more than a text field: a
    /// [`ComboBox`](Role::ComboBox) whose list hangs under it.
    #[must_use]
    pub fn role(mut self, role: Role) -> Self {
        self.role = Some(role);
        self
    }

    /// What Up does, instead of moving the caret: going through what the field finds, shown beside
    /// it. The focus stays in it.
    #[must_use]
    pub fn on_up(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_up = Some(Box::new(handler));
        self
    }

    /// What Down does, as [`on_up`](Self::on_up).
    #[must_use]
    pub fn on_down(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_down = Some(Box::new(handler));
        self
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

    /// Whether its value can be read, focused, selected and copied but not changed: a value that
    /// is given. Unlike [`Input::disabled`], it keeps its look and its tab stop.
    #[must_use]
    pub fn readonly(mut self, readonly: bool) -> Self {
        self.readonly = readonly;
        self
    }

    /// Its value is a secret: masked until the user shows it with its button, which says
    /// `labels` (`{id}` then `reveal`), and masked again when hidden, whatever its state said
    /// before. It owns the mask, so a secret field never draws its value unasked.
    #[must_use]
    pub fn secret(mut self, labels: SecretLabels) -> Self {
        self.secret = Some(labels);
        self
    }

    /// Whether its value is wrong: its border in the danger colour (the focus ring still shows
    /// over it). What is wrong is said beside it, by its [`Field`](crate::Field)'s error.
    #[must_use]
    pub fn invalid(mut self, invalid: bool) -> Self {
        self.invalid = invalid;
        self
    }
}

impl RenderOnce for Input {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let reveal = self
            .secret
            .take()
            .map(|labels| secret_button(&self.id, &self.state, &labels, window, cx));
        let mut input = KitInput::new(&self.state)
            .id(self.id)
            .aria_label(self.label)
            .with_size(size.content())
            .cleanable(self.cleanable)
            .disabled(self.disabled)
            .readonly(self.readonly)
            .appearance(!self.bare)
            .h(size.height())
            .typography(size.typography());
        if let Some(role) = self.role {
            input = input.role(role);
        }
        if let Some(icon) = self.leading_icon {
            input = input.prefix(Icon::new(icon));
        }
        match (self.trailing, reveal) {
            (Some(trailing), Some(reveal)) => {
                input = input.suffix(div().flex().items_center().child(trailing).child(reveal));
            }
            (Some(trailing), None) => input = input.suffix(trailing),
            (None, Some(reveal)) => input = input.suffix(reveal),
            (None, None) => {}
        }
        if self.invalid && !self.bare {
            input = input.border_color(cx.theme().danger);
        }
        if self.on_up.is_none() && self.on_down.is_none() {
            return input.refine_style(&style).into_any_element();
        }
        // Around the field, to have the keys before it, which would move its caret: the box goes
        // where the field would, and the field fills it, drawn as it would be.
        let place = take_place(&mut style);
        let tall = place.size.height.is_some();
        div()
            .flex()
            .flex_col()
            .when_some(self.on_up, |field, up| {
                field.capture_action(move |_: &MoveUp, window, cx| {
                    cx.stop_propagation();
                    up(window, cx);
                })
            })
            .when_some(self.on_down, |field, down| {
                field.capture_action(move |_: &MoveDown, window, cx| {
                    cx.stop_propagation();
                    down(window, cx);
                })
            })
            .child(input.refine_style(&style).w_full().when(tall, Styled::h_full))
            .refine_style(&place)
            .into_any_element()
    }
}

/// Takes off `style` what says where a box goes and how large it is, for a box around it; the
/// height only when it is given.
fn take_place(style: &mut StyleRefinement) -> StyleRefinement {
    use std::mem::take;
    StyleRefinement {
        position: style.position.take(),
        inset: take(&mut style.inset),
        margin: take(&mut style.margin),
        size: take(&mut style.size),
        min_size: take(&mut style.min_size),
        max_size: take(&mut style.max_size),
        flex_basis: style.flex_basis.take(),
        flex_grow: style.flex_grow.take(),
        flex_shrink: style.flex_shrink.take(),
        align_self: style.align_self.take(),
        ..StyleRefinement::default()
    }
}

/// The show and hide button of the secret field `id`, which keeps whether it shows and masks
/// `state` accordingly.
fn secret_button(
    id: &ElementId,
    state: &Entity<InputState>,
    labels: &SecretLabels,
    window: &mut Window,
    cx: &mut App,
) -> crate::Button {
    let shown = window.use_keyed_state((id.clone(), "shown"), cx, |_, _| false);
    let visible = *shown.read(cx);
    if state.read(cx).presentation().is_masked() == visible {
        state.update(cx, |state, cx| state.set_masked(!visible, window, cx));
    }
    let state = state.clone();
    crate::Button::icon(
        (id.clone(), "reveal"),
        if visible { IconName::EyeOff } else { IconName::Eye },
        if visible {
            labels.hide.clone()
        } else {
            labels.show.clone()
        },
    )
    .variant(crate::ButtonVariant::Ghost)
    .size(ControlSize::Sm)
    .on_click(move |_, window, cx| {
        shown.update(cx, |shown, cx| {
            *shown = !*shown;
            cx.notify();
        });
        state.update(cx, |state, cx| state.set_masked(visible, window, cx));
    })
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
    paste: Option<PasteHandler>,
    prose: bool,
}

type TokenRenderer = Rc<dyn Fn(&InlineTokenContext, &mut Window, &mut App) -> AnyElement>;
type PasteHandler = Rc<dyn Fn(&ClipboardItem, &mut Window, &mut App) -> bool>;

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
            paste: None,
            prose: false,
        }
    }

    /// What a paste brings, before it is written: `handler` returns whether it took it (an image,
    /// a copied file, kept beside the text); otherwise the text is written as always.
    #[must_use]
    pub fn on_paste(mut self, handler: impl Fn(&ClipboardItem, &mut Window, &mut App) -> bool + 'static) -> Self {
        self.paste = Some(Rc::new(handler));
        self
    }

    /// Prose, not code (an answer, a summary): Tab and Shift+Tab move the focus on and back, as
    /// in any form, instead of indenting the text.
    #[must_use]
    pub fn prose(mut self, prose: bool) -> Self {
        self.prose = prose;
        self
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
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let textarea = KitTextarea::new(&self.state)
            .accessibility_id(self.id.to_string())
            .aria_label(self.label)
            .disabled(self.disabled)
            .appearance(!self.bare)
            .with_size(size.content())
            .typography(size.typography());
        let textarea = match self.token {
            Some(render) => textarea.token(move |token, window, cx| render(token, window, cx)),
            None => textarea,
        };
        let textarea = match self.paste {
            Some(paste) => textarea.on_paste(move |clipboard, window, cx| paste(clipboard, window, cx)),
            None => textarea,
        };
        if !self.prose {
            return textarea.refine_style(&style).into_any_element();
        }
        // The field's Tab indents; prose leaves it to the form, before the field sees it.
        div()
            .capture_action(|_: &IndentInline, window, cx| {
                cx.stop_propagation();
                window.focus_next(cx);
            })
            .capture_action(|_: &OutdentInline, window, cx| {
                cx.stop_propagation();
                window.focus_prev(cx);
            })
            .child(textarea.size_full())
            .refine_style(&style)
            .into_any_element()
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
