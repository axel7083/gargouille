use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::Selectable;
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::Button as KitButton;
use gpui_kit::component::button::ButtonVariants as _;
use gpui_kit::component::dialog::{
    AlertDialog as KitAlertDialog, Confirm, Dialog as KitDialog, DialogFooter, DialogId,
};
use gpui_kit::component::notification::Notification as KitNotification;
use gpui_kit::component::popover::Popover as KitPopover;
use gpui_kit::component::sheet::Sheet as KitSheet;
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Bounds, ClickEvent, ElementId, FocusHandle, FontWeight, Pixels, Role, SharedString,
    StyleRefinement, TestSupportExt as _, Window, div,
};

use super::placement;
use crate::tokens::{ActiveDensity as _, Space, Typography, TypographyExt as _, Width};
use crate::{AlertVariant, Button, Label};

type ContentBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;
type DismissableContent = Rc<dyn Fn(&PopoverDismiss, &mut Window, &mut App) -> AnyElement>;
/// What an action does; `true` closes the dialog after.
type ActionHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App) -> bool>;
type ConfirmHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// The title of a dialog or sheet.
fn title(title: SharedString) -> impl IntoElement {
    Label::new(title)
        .typography(Typography::Lg)
        .font_weight(FontWeight::SEMIBOLD)
}

/// The sentence under a title. Outside gpui-kit's title, which makes all it holds semibold.
fn description(description: Option<SharedString>) -> Option<impl IntoElement> {
    description.map(|description| Label::new(description).typography(Typography::Sm).muted(true))
}

/// Where an anchored [`Popover`] opens, from its anchor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PopoverSide {
    /// Under it, its start edges aligned: the default.
    #[default]
    Below,
    /// Over it, its start edges aligned: a list over a field at the bottom of a window.
    Above,
    /// Under it, its end edges aligned: what a button at the end of a toolbar opens, so that
    /// it stays in the window.
    BelowEnd,
}

type DismissHandler = Rc<dyn Fn(&mut Window, &mut App)>;
type OpenChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

/// Closes the [`Popover`] whose content holds it: a choice taken in it closes it, as a click
/// outside does.
#[derive(Clone)]
pub struct PopoverDismiss(gpui_kit::WeakEntity<gpui_kit::component::popover::PopoverState>);

impl PopoverDismiss {
    /// Closes the popover, the focus back where it was.
    pub fn dismiss(&self, window: &mut Window, cx: &mut App) {
        if let Some(state) = self.0.upgrade() {
            state.update(cx, |state, cx| state.dismiss(window, cx));
        }
    }
}

impl std::fmt::Debug for PopoverDismiss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PopoverDismiss").finish_non_exhaustive()
    }
}

/// Content floating by something: a small form, details, a list of choices.
///
/// Opened by clicking its [`Button`] ([`Popover::new`]); or anchored to a place and opened by its
/// owner ([`Popover::anchored`]), as a list of suggestions over the field being typed in, which
/// keeps the focus.
///
/// Follows [shadcn-svelte's popover](https://www.shadcn-svelte.com/docs/components/popover)
/// (`Popover.Anchor` for the anchored form).
#[derive(IntoElement)]
pub struct Popover {
    id: ElementId,
    trigger: Option<Button>,
    caret: bool,
    label: Option<SharedString>,
    content: DismissableContent,
    default_open: bool,
    open: Option<bool>,
    side: PopoverSide,
    within: Option<Bounds<Pixels>>,
    keep_focus: Option<FocusHandle>,
    on_dismiss: Option<DismissHandler>,
    on_open_change: Option<OpenChangeHandler>,
}

impl Popover {
    /// `trigger` opens what `content` draws. As it opens, `content` runs once more to be
    /// measured (its side is chosen from its size): that copy is never shown, and laid out apart
    /// from the window's elements.
    pub fn new(
        id: impl Into<ElementId>,
        trigger: Button,
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            trigger: Some(trigger),
            ..Self::anchored(id, content)
        }
    }

    /// `trigger` opens what `content` draws, given what closes it: a list whose choice, once
    /// taken, closes it. As it opens, `content` runs once more to be measured, given a dismiss
    /// that closes nothing: keep the one given last, as the copy shown runs after it.
    pub fn dismissable(
        id: impl Into<ElementId>,
        trigger: Button,
        content: impl Fn(&PopoverDismiss, &mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            content: Rc::new(content),
            ..Self::new(id, trigger, |_, _| div().into_any_element())
        }
    }

    /// What `content` draws, attached where this element is laid out: an anchor of no size, put by
    /// its owner along the edge it opens from, and open while [`Popover::open`] says so.
    pub fn anchored(id: impl Into<ElementId>, content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        Self {
            id: id.into(),
            trigger: None,
            caret: false,
            label: None,
            content: Rc::new(move |_: &PopoverDismiss, window: &mut Window, cx: &mut App| content(window, cx)),
            default_open: false,
            open: None,
            side: PopoverSide::Below,
            within: None,
            keep_focus: None,
            on_dismiss: None,
            on_open_change: None,
        }
    }

    /// Names what it holds for assistive technology ("Where it runs"): what is open, as its
    /// button's name says what it opens.
    #[must_use]
    pub(crate) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A caret after its button's label, as a menu's button has: what it opens comes under it.
    #[must_use]
    pub(crate) fn caret(mut self) -> Self {
        self.caret = true;
        self
    }

    /// Opens it when first drawn; its button opens and closes it after.
    #[must_use]
    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    /// Whether it is open, decided by its owner.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = Some(open);
        self
    }

    /// Where it opens from its anchor or button.
    #[must_use]
    pub fn side(mut self, side: PopoverSide) -> Self {
        self.side = side;
        self
    }

    /// Keeps it inside `room` (in the window), no wider: the field or island its anchor is in,
    /// rather than the whole window.
    #[must_use]
    pub fn within(mut self, room: Bounds<Pixels>) -> Self {
        self.within = Some(room);
        self
    }

    /// Leaves the focus on `focus` while it is open, as a field being typed in.
    #[must_use]
    pub fn keep_focus(mut self, focus: &FocusHandle) -> Self {
        self.keep_focus = Some(focus.clone());
        self
    }

    /// What a click outside it or Escape in it does to a popover its owner opens: close it.
    #[must_use]
    pub fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    /// What its button, a click outside it or Escape in it asks of a popover its owner opens:
    /// open it (`true`) or close it (`false`).
    #[must_use]
    pub fn on_open_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_open_change = Some(Rc::new(handler));
        self
    }
}

/// A [`Popover`]'s button, which says whether what it opens is open, to assistive technology
/// too (`aria-expanded`), not in its look alone.
#[derive(IntoElement)]
struct Expanding(KitButton);

impl Selectable for Expanding {
    fn selected(self, selected: bool) -> Self {
        Self(self.0.selected(selected))
    }

    fn is_selected(&self) -> bool {
        self.0.is_selected()
    }

    fn open(self, open: bool) -> Self {
        Self(self.0.open(open).aria_expanded(open))
    }

    fn is_open(&self) -> bool {
        self.0.is_open()
    }
}

impl RenderOnce for Expanding {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        self.0
    }
}

/// The anchor of an anchored [`Popover`]: no size, no interaction.
#[derive(IntoElement)]
struct PopoverAnchor(bool);

impl Selectable for PopoverAnchor {
    fn selected(self, selected: bool) -> Self {
        Self(selected)
    }

    fn is_selected(&self) -> bool {
        self.0
    }
}

impl RenderOnce for PopoverAnchor {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        div().w_full()
    }
}

impl RenderOnce for Popover {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (content, label) = (self.content, self.label);
        // A popover opened from its button goes on the other side of it where it doesn't fit on
        // its own (#802); one its owner anchors is placed by its owner, in its room.
        let opening = self
            .trigger
            .is_some()
            .then(|| placement::opening(&self.id, self.default_open || self.open == Some(true), window, cx));
        let placed = match &opening {
            Some(opening) => {
                if let Some(open) = self.open {
                    placement::set_open(opening, open, cx);
                }
                let measured = content.clone();
                placement::placed(
                    opening,
                    self.side == PopoverSide::Above,
                    self.within.unwrap_or_else(|| placement::room(window)),
                    move |window, cx| {
                        // What it would draw, closed by nothing: measured, never shown.
                        let dismiss = PopoverDismiss(gpui_kit::WeakEntity::new_invalid());
                        surface(measured(&dismiss, window, cx), None, cx)
                    },
                    self.within.map(|room| room.size.width),
                    window,
                    cx,
                )
            }
            None => placement::Placed::default(),
        };
        let (flipped, cap) = (placed.flipped, placed.room);
        let popover = KitPopover::new(self.id)
            .anchor(match (self.side, flipped) {
                (PopoverSide::Below, false) | (PopoverSide::Above, true) => Anchor::TopLeft,
                (PopoverSide::Above, false) | (PopoverSide::Below, true) => Anchor::BottomLeft,
                (PopoverSide::BelowEnd, false) => Anchor::TopRight,
                (PopoverSide::BelowEnd, true) => Anchor::BottomRight,
            })
            .appearance(false)
            .default_open(self.default_open)
            .when_some(self.within, |popover, room| {
                popover.boundary(room).max_w(room.size.width)
            })
            .when_some(self.open, KitPopover::open)
            .when_some(self.keep_focus, |popover, focus| popover.track_focus(&focus))
            .when(
                opening.is_some() || self.on_dismiss.is_some() || self.on_open_change.is_some(),
                |popover| {
                    let (dismiss, change, opening) = (self.on_dismiss, self.on_open_change, opening.clone());
                    popover.on_open_change(move |open, window, cx| {
                        if let Some(opening) = &opening {
                            placement::set_open(opening, *open, cx);
                        }
                        if let Some(change) = &change {
                            change(open, window, cx);
                        }
                        if let (false, Some(dismiss)) = (*open, &dismiss) {
                            dismiss(window, cx);
                        }
                    })
                },
            )
            .content(move |_, window, cx| {
                let dismiss = PopoverDismiss(cx.entity().downgrade());
                let content = content(&dismiss, window, cx);
                // The kit's dialog takes no name: what is in it is a group of that name.
                let content = match &label {
                    Some(label) => div()
                        .id("named")
                        .test_support()
                        .role(Role::Group)
                        .aria_label(label.clone())
                        .child(content)
                        .into_any_element(),
                    None => content,
                };
                surface(content, cap, cx)
            });
        match (self.trigger, opening) {
            (Some(trigger), Some(opening)) => {
                let size = trigger.size_or(cx.density().size());
                popover
                    .trigger(placement::Tracked::new(
                        Expanding(trigger.into_kit(size).dropdown_caret(self.caret)),
                        opening,
                    ))
                    .into_any_element()
            }
            _ => popover
                .trigger(PopoverAnchor(false))
                .trigger_style(StyleRefinement::default().w_full())
                .into_any_element(),
        }
    }
}

/// A popover's surface around what it holds: drawn here rather than by gpui-kit, so that it is
/// measured as it opens ([`placement`]), its padding a token. No taller than `cap`, the room on
/// its side: what it holds scrolls, inside its padding.
fn surface(content: AnyElement, cap: Option<Pixels>, cx: &App) -> AnyElement {
    let surface = div()
        .id("surface")
        .test_support()
        .flex()
        .flex_col()
        .popover_style(cx)
        .p(Space::Md);
    match cap {
        Some(cap) => surface
            .max_h(cap)
            .child(div().id("scroll").min_h_0().overflow_y_scroll().child(content))
            .into_any_element(),
        None => surface.child(content).into_any_element(),
    }
}

impl std::fmt::Debug for Popover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Popover").field("id", &self.id).finish_non_exhaustive()
    }
}

/// A window over the window, for a task that needs it alone: a form, a choice.
///
/// Follows [shadcn-svelte's dialog](https://www.shadcn-svelte.com/docs/components/dialog). Opened
/// with [`open_dialog`]; Escape and the close button close it.
///
/// Enter or Space on a focused button presses that button. Enter elsewhere in the dialog (a
/// form's field) runs the primary action, as pressing its button does; with no primary action,
/// it does nothing. Closing gives the focus back to what had it when the dialog opened.
#[derive(Clone)]
pub struct Dialog {
    title: SharedString,
    description: Option<SharedString>,
    body: Option<ContentBuilder>,
    actions: Vec<(SharedString, bool, ActionHandler)>,
    width: Width,
}

impl Dialog {
    /// A dialog titled `title`.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            body: None,
            actions: Vec::new(),
            width: Width::Dialog,
        }
    }

    /// A sentence under the title.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What it holds: a [`Form`](crate::Form), a list.
    #[must_use]
    pub fn body(mut self, body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.body = Some(Rc::new(body));
        self
    }

    /// Adds an action at the end; `primary` for the one it is for, added last, which Enter in a
    /// field runs too. It closes the dialog after `on_click`.
    #[must_use]
    pub fn action(
        mut self,
        label: impl Into<SharedString>,
        primary: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.actions.push((
            label.into(),
            primary,
            Rc::new(move |event, window, cx| {
                on_click(event, window, cx);
                true
            }),
        ));
        self
    }

    /// Adds an action that closes the dialog only when `on_click` returns `true`: a form that
    /// checks its fields first and stays open to show what is wrong.
    #[must_use]
    pub fn checked_action(
        mut self,
        label: impl Into<SharedString>,
        primary: bool,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.actions.push((label.into(), primary, Rc::new(on_click)));
        self
    }

    /// Its width, instead of [`Width::Dialog`].
    #[must_use]
    pub fn width(mut self, width: Width) -> Self {
        self.width = width;
        self
    }

    fn into_kit(self, dialog: KitDialog, window: &mut Window, cx: &mut App) -> KitDialog {
        let width = self.width.rems().to_pixels(window.rem_size());
        // An action ends the dialog's task, as shadcn-svelte's dialog close does, unless it says
        // the task is not done.
        let run = |handler: &ActionHandler| {
            let handler = Rc::clone(handler);
            move |event: &ClickEvent, window: &mut Window, cx: &mut App| {
                if handler(event, window, cx) {
                    window.close_dialog(cx);
                }
            }
        };
        let confirm = self
            .actions
            .iter()
            .rfind(|(_, primary, _)| *primary)
            .map(|(_, _, handler)| run(handler));
        let actions = self
            .actions
            .iter()
            .enumerate()
            .map(|(index, (label, primary, handler))| {
                Button::new(("dialog-action", index), label.clone())
                    .variant(if *primary {
                        crate::ButtonVariant::Primary
                    } else {
                        crate::ButtonVariant::Outline
                    })
                    .on_click(run(handler))
            })
            .collect::<Vec<_>>();
        dialog
            // Enter no button took. Never closed by the kit: only the action says when it is done.
            .on_ok(move |event, window, cx| {
                if let Some(confirm) = &confirm {
                    confirm(event, window, cx);
                }
                false
            })
            // MOCKUP: over the settings' modal, in its middle: at the kit's tenth of the window it
            // hangs over the modal's top edge.
            .when(
                std::env::var("MOCKUP_SETTINGS").is_ok_and(|variant| variant.starts_with('c') || variant == "e"),
                KitDialog::centered,
            )
            .w(width)
            .title(title(self.title))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::Md)
                    .children(description(self.description))
                    .children(self.body.map(|body| body(window, cx))),
            )
            .when(!actions.is_empty(), |dialog| {
                dialog.footer(div().flex().justify_end().gap(Space::Sm).children(actions))
            })
    }
}

impl Dialog {
    /// Drawn open in place, over a dimmed backdrop: for the stories.
    #[cfg(feature = "stories")]
    pub(crate) fn preview(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let dialog = KitDialog::new(cx);
        self.into_kit(dialog, window, cx).into_any_element()
    }
}

impl std::fmt::Debug for Dialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dialog")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// Opens the dialog `build` makes; it may run again while the dialog is open.
pub fn open_dialog(window: &mut Window, cx: &mut App, build: impl Fn(&mut Window, &mut App) -> Dialog + 'static) {
    window.open_dialog(cx, move |dialog, window, cx| {
        build(window, cx).into_kit(dialog, window, cx)
    });
}

/// MOCKUP: a large dialog that lays itself out (a list and a page beside it), on the window's
/// canvas: as wide as a [`Width::Sidebar`] list and a [`Width::Page`] page, never more than the
/// share of the window the image preview takes, so the window stays in sight around it. One size
/// whatever it shows. Escape and a click outside close it. `focus` takes the focus.
pub fn open_panes_dialog(window: &mut Window, cx: &mut App, view: gpui_kit::AnyView, focus: &FocusHandle) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let rem = window.rem_size();
        let most = window.viewport_size().map(|side| side * 0.85);
        let width = (Width::Sidebar.rems() + Width::Page.rems() + Space::Xs.rems()).to_pixels(rem);
        let (width, height) = (
            width.min(most.width),
            Width::Sidebar.times(3.75).to_pixels(rem).min(most.height),
        );
        let view = view.clone();
        dialog
            .w(width)
            .max_w(width)
            .h(height)
            .centered()
            .close_button(false)
            .p_0()
            .overflow_hidden()
            .rounded(crate::tokens::Radius::Xl.get(cx))
            .bg(crate::theme::ActiveSurfaces::surfaces(cx).canvas)
            .on_ok(|_, _, _| false)
            .content(move |content, _, _| content.p_0().size_full().child(view.clone()))
    });
    window.focus(focus, cx);
}

/// MOCKUP: a settings window as a dialog: flat, its own title bar, as wide and high as such windows
/// are, or as the window lets it with some of it in sight around. `focus` takes the focus.
pub fn open_settings_dialog(window: &mut Window, cx: &mut App, view: gpui_kit::AnyView, focus: &FocusHandle) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let rem = window.rem_size();
        // Clear of the title bar above.
        let around = Space::Sm.times(5.).to_pixels(rem) * 2.;
        let width = Width::Sidebar.times(5.).to_pixels(rem);
        let height = Width::Sidebar.times(4.).to_pixels(rem);
        let most = window.viewport_size().map(|side| side - around);
        let (width, height) = (width.min(most.width), height.min(most.height));
        let view = view.clone();
        dialog
            .w(width)
            .max_w(width)
            .h(height)
            .centered()
            .close_button(false)
            .p_0()
            .overflow_hidden()
            .rounded(crate::tokens::Radius::Xl.get(cx))
            .on_ok(|_, _, _| false)
            .content(move |content, _, _| content.p_0().size_full().child(view.clone()))
    });
    window.focus(focus, cx);
}

/// Closes the dialog on top.
pub fn close_dialog(window: &mut Window, cx: &mut App) {
    window.close_dialog(cx);
}

/// Closes the open sheet.
pub fn close_sheet(window: &mut Window, cx: &mut App) {
    window.close_sheet(cx);
}

/// Makes Enter on the focused dialog control `element` press it (`press`), rather than confirm
/// the dialog: gpui-kit binds Enter to `Confirm` across a dialog, and a binding runs before
/// gpui's Enter on the focused control
/// ([#788](https://github.com/gargouille-dev/gargouille/issues/788)). Handling `Confirm` on the
/// control itself, deeper on the focus path than the dialog, wins. Space still reaches its click.
pub(super) fn enter_presses<E: InteractiveElement>(element: E, press: ConfirmHandler) -> E {
    element.on_action(move |_: &Confirm, window, cx| press(window, cx))
}

/// A question that must be answered before going on: "Delete this connection?".
///
/// Follows [shadcn-svelte's alert dialog](https://www.shadcn-svelte.com/docs/components/alert-dialog):
/// a title, the consequence, Cancel and a verb.
///
/// Enter or Space on a focused button presses that button: Cancel cancels. Enter elsewhere in
/// the dialog confirms. As it closes, the focus goes back to what had it when it opened (the
/// WAI-ARIA dialog pattern), at once, its ring shown when a key closed it: after Cancel, Escape
/// or a confirm. A confirm that removes what opened it (a row's Delete) names where the focus
/// goes instead ([`after_confirm_focus`](Self::after_confirm_focus)); a confirm handler that
/// moves the focus itself keeps it where it put it.
#[derive(Clone)]
pub struct AlertDialog {
    title: SharedString,
    description: SharedString,
    confirm: SharedString,
    cancel: SharedString,
    destructive: bool,
    on_confirm: Option<ConfirmHandler>,
    after_confirm_focus: Option<FocusHandle>,
}

impl AlertDialog {
    /// Asks `title`, explaining `description`; `confirm` is the verb, `cancel` leaves.
    pub fn new(
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        confirm: impl Into<SharedString>,
        cancel: impl Into<SharedString>,
    ) -> Self {
        Self {
            title: title.into(),
            description: description.into(),
            confirm: confirm.into(),
            cancel: cancel.into(),
            destructive: false,
            on_confirm: None,
            after_confirm_focus: None,
        }
    }

    /// The verb destroys something: drawn as a destructive button.
    #[must_use]
    pub fn destructive(mut self) -> Self {
        self.destructive = true;
        self
    }

    /// What confirming does.
    #[must_use]
    pub fn on_confirm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(handler));
        self
    }

    /// Gives the focus to `focus` after a confirm, instead of back to what opened the dialog:
    /// for a confirm that removes it (a row's Delete, the row gone), the place the keyboard goes
    /// on from (the next row, the list). Unless the confirm handler moved the focus itself.
    #[must_use]
    pub fn after_confirm_focus(mut self, focus: &FocusHandle) -> Self {
        self.after_confirm_focus = Some(focus.clone());
        self
    }

    /// The kit's alert, its footer its own: gpui-kit's binds Enter to confirm anywhere in the
    /// dialog, even on a focused Cancel, and a confirm closes it after a fixed delay, the focus
    /// on nothing until then ([#788](https://github.com/gargouille-dev/gargouille/issues/788): drop
    /// this when the kit no longer does). Here each button takes Enter for itself, and both close at once,
    /// the focus handed back ([`AlertDialog`]). `open` holds the dialog's id while it is open
    /// and not answered: taken by the first answer, so a press while it leaves does nothing.
    fn into_kit(self, dialog: KitAlertDialog, open: &Rc<Cell<Option<DialogId>>>) -> KitAlertDialog {
        use gpui_kit::component::button::ButtonVariant as KitVariant;
        let on_confirm = self.on_confirm;
        let after_confirm_focus = self.after_confirm_focus;
        let confirm: ConfirmHandler = Rc::new({
            let open = open.clone();
            move |window, cx| {
                let Some(id) = open.take() else {
                    return;
                };
                let before = window.focused(cx);
                if let Some(handler) = &on_confirm {
                    handler(window, cx);
                }
                let after = window.focused(cx);
                // Closing gives the focus back to what had it when the dialog opened.
                window.close_dialog_by_id(id, cx);
                if after != before {
                    if let Some(after) = after {
                        window.focus(&after, cx);
                    }
                } else if let Some(focus) = &after_confirm_focus {
                    window.focus(focus, cx);
                }
            }
        });
        let cancel: ConfirmHandler = Rc::new({
            let open = open.clone();
            move |window, cx| {
                if let Some(id) = open.take() {
                    window.close_dialog_by_id(id, cx);
                }
            }
        });
        let button = |id: &'static str, label: SharedString, variant: KitVariant, press: &ConfirmHandler| {
            let on_click = press.clone();
            enter_presses(
                KitButton::new(id)
                    .label(label)
                    .with_variant(variant)
                    .on_click(move |_, window, cx| on_click(window, cx)),
                press.clone(),
            )
        };
        let footer = DialogFooter::new()
            .child(button("cancel", self.cancel, KitVariant::default(), &cancel))
            .child(button(
                "ok",
                self.confirm,
                if self.destructive {
                    KitVariant::Danger
                } else {
                    KitVariant::Primary
                },
                &confirm,
            ));
        dialog
            .title(
                Label::new(self.title)
                    .typography(Typography::Lg)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .when_some(description(Some(self.description)), KitAlertDialog::description)
            .footer(footer)
            // Enter on the dialog, not on a button: confirms, closed here rather than by the kit.
            .on_ok(move |_, window, cx| {
                confirm(window, cx);
                false
            })
            // Escape or a press on the backdrop: the kit closes it, the focus back at once.
            .on_cancel({
                let open = open.clone();
                move |_, _, _| {
                    open.take();
                    true
                }
            })
    }
}

impl AlertDialog {
    /// Drawn open in place: for the stories.
    #[cfg(feature = "stories")]
    pub(crate) fn preview(self, cx: &mut App) -> AnyElement {
        self.into_kit(KitAlertDialog::new(cx), &Rc::default())
            .into_any_element()
    }
}

impl std::fmt::Debug for AlertDialog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AlertDialog")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// Opens the question `build` makes. As it closes, the focus goes back to what had it when it
/// opened ([`AlertDialog`]).
pub fn open_alert_dialog(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(&mut Window, &mut App) -> AlertDialog + 'static,
) {
    let id = Rc::new(Cell::new(None));
    let opened = window.open_alert_dialog(cx, {
        let id = id.clone();
        move |dialog, window, cx| build(window, cx).into_kit(dialog, &id)
    });
    id.set(Some(opened));
}

/// A panel sliding over the side of the window: an item's details without leaving the list.
///
/// Follows [shadcn-svelte's sheet](https://www.shadcn-svelte.com/docs/components/sheet).
#[derive(Clone)]
pub struct Sheet {
    title: SharedString,
    description: Option<SharedString>,
    body: Option<ContentBuilder>,
}

impl Sheet {
    /// A sheet titled `title`.
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            body: None,
        }
    }

    /// A sentence under the title.
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// What it holds.
    #[must_use]
    pub fn body(mut self, body: impl Fn(&mut Window, &mut App) -> AnyElement + 'static) -> Self {
        self.body = Some(Rc::new(body));
        self
    }

    fn into_kit(self, sheet: KitSheet, window: &mut Window, cx: &mut App) -> KitSheet {
        sheet.size(Width::Sheet).title(title(self.title)).child(
            div()
                .flex()
                .flex_col()
                .gap(Space::Md)
                .children(description(self.description))
                .children(self.body.map(|body| body(window, cx))),
        )
    }
}

impl Sheet {
    /// Drawn open in place: for the stories.
    #[cfg(feature = "stories")]
    pub(crate) fn preview(self, window: &mut Window, cx: &mut App) -> AnyElement {
        let sheet = KitSheet::new(window, cx);
        self.into_kit(sheet, window, cx).into_any_element()
    }
}

impl std::fmt::Debug for Sheet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sheet")
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}

/// Opens the sheet `build` makes, on the right side.
pub fn open_sheet(window: &mut Window, cx: &mut App, build: impl Fn(&mut Window, &mut App) -> Sheet + 'static) {
    window.open_sheet(cx, move |sheet, window, cx| {
        build(window, cx).into_kit(sheet, window, cx)
    });
}

/// A message that comes and goes, in a corner: "Marked as done".
///
/// Follows [shadcn-svelte's sonner](https://www.shadcn-svelte.com/docs/components/sonner); gpui-kit
/// calls it a notification. Shown with [`push_notification`]. A message that must stay is an
/// [`Alert`](crate::Alert).
#[derive(Debug, Clone)]
pub struct Notification {
    variant: AlertVariant,
    title: Option<SharedString>,
    message: SharedString,
}

impl Notification {
    /// A notification saying `message`.
    pub fn new(variant: AlertVariant, message: impl Into<SharedString>) -> Self {
        Self {
            variant,
            title: None,
            message: message.into(),
        }
    }

    /// A title above the message.
    #[must_use]
    pub fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    fn into_kit(self) -> KitNotification {
        let notification = match self.variant {
            AlertVariant::Info => KitNotification::info(self.message),
            AlertVariant::Success => KitNotification::success(self.message),
            AlertVariant::Warning => KitNotification::warning(self.message),
            AlertVariant::Destructive => KitNotification::error(self.message),
        };
        match self.title {
            Some(title) => notification.title(title),
            None => notification,
        }
    }
}

impl Notification {
    /// Drawn in place: for the stories.
    #[cfg(feature = "stories")]
    pub(crate) fn preview(self, cx: &mut App) -> AnyElement {
        cx.new(|_| self.into_kit()).into_any_element()
    }
}

/// Shows `notification` in the window's corner.
pub fn push_notification(window: &mut Window, cx: &mut App, notification: Notification) {
    window.push_notification(notification.into_kit(), cx);
}
