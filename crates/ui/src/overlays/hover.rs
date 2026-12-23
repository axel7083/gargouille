use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::Popup;
use gpui_kit::component::{StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    Anchor, AnyElement, App, Context, ElementId, Pixels, StyleRefinement, Subscription, Task, TestSupportExt as _,
    Window, div,
};

use super::{Escape, OpenMenus, placement};
use crate::tokens::{Space, Width};

type ContentBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What something is, shown while the pointer rests on it: an item's card over its reference, a
/// person's over their name. Every hover of the app is one, so they all open, look and close
/// alike. It shows to the keyboard too where its owner says the keys are. While a menu of its window is open, no card shows: one opening closes it.
///
/// Follows [shadcn-svelte's hover card](https://www.shadcn-svelte.com/docs/components/hover-card).
#[derive(IntoElement)]
pub struct HoverCard {
    style: StyleRefinement,
    id: ElementId,
    trigger: AnyElement,
    content: ContentBuilder,
    open: bool,
    keyboard: Option<(bool, Escape)>,
}

impl HoverCard {
    /// `trigger`, showing what `content` draws while the pointer rests on it: under it, or over it
    /// where it doesn't fit under and has more room there, no taller than that room. `content`
    /// is also drawn once as the card opens, to measure it.
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl IntoElement,
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            trigger: trigger.into_any_element(),
            content: Rc::new(content),
            open: false,
            keyboard: None,
        }
    }

    /// Whether the keyboard is on what holds it (a list's row), and the [`Escape`] of what holds
    /// the keys, which hides it: it opens for the keys resting there as for the pointer.
    pub(crate) fn keyboard(mut self, on: bool, escape: Escape) -> Self {
        self.keyboard = Some((on, escape));
        self
    }

    /// Shows the card whatever the pointer does: for a story of it.
    #[must_use]
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

/// How long the pointer rests before a card opens: long enough that crossing a text opens none.
const OPEN_DELAY: Duration = Duration::from_millis(500);

/// How long a card stays once the pointer leaves, so the pointer can reach it.
const CLOSE_DELAY: Duration = Duration::from_millis(200);

impl RenderOnce for HoverCard {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let content = self.content;
        if self.open {
            // As a live card draws it, under its trigger.
            return div()
                .id(self.id)
                .relative()
                // Its trigger keeps its own width.
                .flex()
                .child(self.trigger)
                .child(
                    div()
                        .absolute()
                        .top_full()
                        .mt(Space::Xs)
                        .w(Width::HoverCard)
                        .p(Space::Md)
                        .popover_style(cx)
                        .child(content(window, cx)),
                )
                .refine_style(&self.style)
                .into_any_element();
        }
        let card = window.use_keyed_state(self.id.clone(), cx, CardState::new);
        if let Some((on, escape)) = self.keyboard {
            card.update(cx, |card, cx| card.on_keys(on, &escape, cx));
        }
        let trigger = div().id("trigger").child(self.trigger).on_hover(window.listener_for(
            &card,
            |card, hovered, window, cx| {
                card.on_trigger(*hovered, window, cx);
            },
        ));
        // It opens on the side it has room on, as a popover does (#802), and stays there.
        let opening = placement::opening(&self.id, false, window, cx);
        let open = card.read(cx).open;
        placement::set_open(&opening, open, cx);
        let measured = content.clone();
        let placed = placement::placed(
            &opening,
            false,
            placement::room(window),
            move |window, cx| surface(measured(window, cx), None, cx).into_any_element(),
            None,
            window,
            cx,
        );
        let popup = Popup::new(self.id, placement::Tracked::new(trigger, opening))
            .anchor(if placed.flipped {
                Anchor::BottomCenter
            } else {
                Anchor::TopCenter
            })
            .offset(Space::Xs.rems().to_pixels(window.rem_size()))
            .refine_style(&self.style);
        if !open {
            return popup.into_any_element();
        }
        popup
            .content(
                surface(content(window, cx), placed.room, cx).on_hover(window.listener_for(
                    &card,
                    |card, hovered, window, cx| {
                        card.on_card(*hovered, window, cx);
                    },
                )),
            )
            .into_any_element()
    }
}

/// A card's surface around `content`, no taller than `cap`, the room on its side.
fn surface(
    content: AnyElement,
    cap: Option<Pixels>,
    cx: &App,
) -> impl StatefulInteractiveElement + IntoElement + use<> {
    div()
        .id("content")
        .test_support()
        .flex()
        .flex_col()
        .tab_group()
        .w(Width::HoverCard)
        .when_some(cap, Styled::max_h)
        .p(Space::Md)
        .popover_style(cx)
        .overflow_hidden()
        .child(content)
}

/// A live card, kept across frames: whether it is open, the delay running to open or close it,
/// where the pointer is, and whether a menu of its window is open.
///
/// gpui-kit's own hover card keeps its state private, so nothing outside it can close it: this
/// closes as a menu opens and opens again only after its whole delay (tracked in
/// [#915](https://github.com/gargouille-dev/gargouille/issues/915)).
struct CardState {
    open: bool,
    delay: Option<Task<()>>,
    pointer: Pointer,
    menu: bool,
    _menus: Subscription,
}

/// Whether the pointer is on a card's trigger, on the card itself; whether the keys are on what
/// holds it.
#[derive(Default, Clone, Copy)]
struct Pointer {
    on_trigger: bool,
    on_card: bool,
    keys: bool,
}

impl CardState {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            open: false,
            delay: None,
            pointer: Pointer::default(),
            menu: super::a_menu_is_open(window, cx),
            _menus: cx.observe_global_in::<OpenMenus>(window, Self::on_menus),
        }
    }

    /// The menus open changed (in any window): a menu opening in its window closes the card and
    /// stops its delay; once the last one closes, the card follows the pointer again. A menu
    /// closed by a key brings no card back by itself: after a key, gpui hovers nothing until the
    /// pointer moves.
    fn on_menus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let menu = super::a_menu_is_open(window, cx);
        if menu == self.menu {
            return;
        }
        self.menu = menu;
        if menu {
            self.delay = None;
            self.pointer.on_card = false;
            self.set_open(false, cx);
        } else {
            self.pointer_moved(cx);
        }
    }

    fn on_trigger(&mut self, hovered: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.pointer.on_trigger = hovered;
        self.pointer_moved(cx);
    }

    fn on_card(&mut self, hovered: bool, _: &mut Window, cx: &mut Context<Self>) {
        self.pointer.on_card = hovered;
        self.pointer_moved(cx);
    }

    /// As it draws: the keys are `on` what holds it, or not. Escape closes it at once, whoever
    /// opened it, until the keys move.
    fn on_keys(&mut self, on: bool, escape: &Escape, cx: &mut Context<Self>) {
        if on && escape.dismissed() {
            self.pointer = Pointer::default();
            self.delay = None;
            self.open = false;
            return;
        }
        if on != self.pointer.keys {
            self.pointer.keys = on;
            self.pointer_moved(cx);
        }
        if on && self.open {
            escape.shows();
        }
    }

    /// The pointer came onto or left its trigger or the card, or the keys what holds it: it opens
    /// once either rests there, closes once it rests on neither, each after its delay; nothing while a menu is
    /// open.
    fn pointer_moved(&mut self, cx: &mut Context<Self>) {
        if self.menu {
            return;
        }
        let wanted = self.pointer.on_trigger || self.pointer.on_card || self.pointer.keys;
        if wanted == self.open {
            self.delay = None;
        } else if wanted {
            self.after(OPEN_DELAY, true, cx);
        } else {
            self.after(CLOSE_DELAY, false, cx);
        }
    }

    /// Opens or closes it after `delay`, in place of the delay running.
    fn after(&mut self, delay: Duration, open: bool, cx: &mut Context<Self>) {
        self.delay = Some(cx.spawn(async move |card, cx| {
            cx.background_executor().timer(delay).await;
            card.update(cx, |card, cx| {
                card.delay = None;
                card.set_open(open, cx);
            })
            .ok();
        }));
    }

    fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if self.open != open {
            self.open = open;
            cx.notify();
        }
    }
}

/// The place its trigger takes: `min_w_0` for one that gives way to the room left on its line.
impl Styled for HoverCard {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for HoverCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HoverCard")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
