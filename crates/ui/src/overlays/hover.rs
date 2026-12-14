use std::rc::Rc;
use std::time::Duration;

use gpui_kit::base::Popup;
use gpui_kit::component::ThemeStyled as _;
use gpui_kit::prelude::*;
use gpui_kit::{Anchor, AnyElement, App, Context, ElementId, Subscription, Task, Window, div};

use super::OpenMenus;
use crate::tokens::{Space, Width};

type ContentBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What something is, shown while the pointer rests on it: an item's card over its reference, a
/// person's over their name. Every hover of the app is one, so they all open, look and close
/// alike. While a menu of its window is open, no card shows: one opening closes it.
///
/// Follows [shadcn-svelte's hover card](https://www.shadcn-svelte.com/docs/components/hover-card).
#[derive(IntoElement)]
pub struct HoverCard {
    id: ElementId,
    trigger: AnyElement,
    content: ContentBuilder,
    open: bool,
}

impl HoverCard {
    /// `trigger`, showing what `content` draws while the pointer rests on it.
    pub fn new(
        id: impl Into<ElementId>,
        trigger: impl IntoElement,
        content: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            trigger: trigger.into_any_element(),
            content: Rc::new(content),
            open: false,
        }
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
                .into_any_element();
        }
        let card = window.use_keyed_state(self.id.clone(), cx, CardState::new);
        let trigger = div().id("trigger").child(self.trigger).on_hover(window.listener_for(
            &card,
            |card, hovered, window, cx| {
                card.on_trigger(*hovered, window, cx);
            },
        ));
        let popup = Popup::new(self.id, trigger)
            .anchor(Anchor::TopCenter)
            .offset(Space::Xs.rems().to_pixels(window.rem_size()));
        if !card.read(cx).open {
            return popup.into_any_element();
        }
        popup
            .content(
                div()
                    .id("content")
                    .flex()
                    .flex_col()
                    .tab_group()
                    .w(Width::HoverCard)
                    .p(Space::Md)
                    .popover_style(cx)
                    .overflow_hidden()
                    .on_hover(window.listener_for(&card, |card, hovered, window, cx| {
                        card.on_card(*hovered, window, cx);
                    }))
                    .child(content(window, cx)),
            )
            .into_any_element()
    }
}

/// A live card, kept across frames: whether it is open, the delay running to open or close it,
/// where the pointer is, and whether a menu of its window is open.
///
/// gpui-kit's own hover card keeps its state private, so nothing outside it can close it: this
/// closes as a menu opens and opens again only after its whole delay (tracked in
/// [#915](https://github.com/axel7083/gargouille/issues/915)).
struct CardState {
    open: bool,
    delay: Option<Task<()>>,
    pointer: Pointer,
    menu: bool,
    _menus: Subscription,
}

/// Whether the pointer is on a card's trigger, on the card itself.
#[derive(Default, Clone, Copy)]
struct Pointer {
    on_trigger: bool,
    on_card: bool,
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

    /// The pointer came onto or left its trigger or the card: it opens once the pointer rests on
    /// either, closes once it rests on neither, each after its delay; nothing while a menu is
    /// open.
    fn pointer_moved(&mut self, cx: &mut Context<Self>) {
        if self.menu {
            return;
        }
        let wanted = self.pointer.on_trigger || self.pointer.on_card;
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

impl std::fmt::Debug for HoverCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HoverCard")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
