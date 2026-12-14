use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::ThemeStyled as _;
use gpui_kit::component::hover_card::HoverCard as KitHoverCard;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, ElementId, Window, div};

use crate::tokens::{Space, Width};

type ContentBuilder = Rc<dyn Fn(&mut Window, &mut App) -> AnyElement>;

/// What something is, shown while the pointer rests on it: an item's card over its reference, a
/// person's over their name. Every hover of the app is one, so they all open, look and close
/// alike. While a context menu is open, no card shows.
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
            // As gpui-kit draws it, under its trigger.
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
        let card = KitHoverCard::new(self.id)
            .trigger(self.trigger)
            .open_delay(OPEN_DELAY)
            .close_delay(CLOSE_DELAY);
        // While a context menu is open (its trigger's, often), the card draws nothing: the menu
        // is what the user asked for. Its state keeps following the pointer, so once the menu
        // closes it shows again only if the pointer still rests on its trigger.
        if super::a_menu_is_open(cx) {
            return card.appearance(false).into_any_element();
        }
        card.w(Width::HoverCard)
            .p(Space::Md)
            .content(move |_, window, cx| content(window, cx))
            .into_any_element()
    }
}

impl std::fmt::Debug for HoverCard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HoverCard")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}
