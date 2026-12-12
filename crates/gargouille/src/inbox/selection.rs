//! Several items chosen at once in a list, the inbox's or a view's
//! ([`GroupedList::multi_select`](gargouille_ui::GroupedList::multi_select)): what to do with
//! them all, from the bar floating over the list's foot while two or more are chosen, or from the
//! menu of one of them. Start a session with them ([`StartWith`]), move them to one of the inbox's
//! groups (only those the inbox holds: a view's list is no place for them), mark them done.

use std::rc::Rc;
use std::sync::Arc;

use gargouille_engine::Engine;
use gargouille_model::ItemKey;
use gargouille_ui::tokens::ControlSize;
use gargouille_ui::{Button, ButtonVariant, DropdownMenu, IconName, Menu, MenuItem, SelectionBar};
use gpui_kit::{App, SharedString, Window};

use super::{Group, move_to, moves, run};
use crate::text;

/// The user asked to start one session with these items, chosen together, in their list's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartWith(pub Vec<ItemKey>);

/// An item chosen: where the inbox holds it (`None`: it does not, an item of a view's list only),
/// and whether it is marked done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ChosenItem {
    pub(crate) key: ItemKey,
    pub(crate) group: Option<Group>,
    pub(crate) done: bool,
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// What can be done with the items chosen in a list, from its bar or a chosen row's menu.
#[derive(Clone)]
pub(crate) struct Selection {
    engine: Arc<Engine>,
    items: Rc<[ChosenItem]>,
    /// The inbox is sorted by the agent: its groups are named so.
    agent: bool,
    /// What ends the selection: clearing it, once its items moved or were marked done.
    clear: Handler,
    /// What starting a session with them does.
    start: Handler,
}

impl std::fmt::Debug for Selection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Selection")
            .field("items", &self.items)
            .finish_non_exhaustive()
    }
}

/// Where Move to… moves items, and the icon each move shows in a row's menu.
const MOVES: [(Group, IconName); 2] = [(Group::NeedsMe, IconName::Bell), (Group::Later, IconName::Clock)];

impl Selection {
    /// `items`, chosen; the inbox's groups named as it is sorted (by the agent: `agent`). `clear`
    /// clears the selection, `start` starts a session with them ([`StartWith`]).
    pub(crate) fn new(
        engine: Arc<Engine>,
        items: Vec<ChosenItem>,
        agent: bool,
        clear: impl Fn(&mut Window, &mut App) + 'static,
        start: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            engine,
            items: items.into(),
            agent,
            clear: Rc::new(clear),
            start: Rc::new(start),
        }
    }

    /// How many are chosen.
    fn count(&self) -> usize {
        self.items.len()
    }

    /// Whether moving them to `to` changes one of them: one the inbox holds is elsewhere.
    fn moves_any(&self, to: Group) -> bool {
        self.items
            .iter()
            .any(|item| item.group.is_some_and(|group| moves(group, to, item.done)))
    }

    /// Whether one of them is not done yet.
    fn any_not_done(&self) -> bool {
        self.items.iter().any(|item| !item.done)
    }

    /// Moves those the inbox holds to `to`, out of done, through the engine; the selection ends.
    fn move_all(&self, to: Group, window: &mut Window, cx: &mut App) {
        for item in self.items.iter() {
            if item.group.is_some_and(|group| moves(group, to, item.done)) {
                run(move_to(&self.engine, item.key.clone(), to, item.done), window, cx);
            }
        }
        (self.clear)(window, cx);
    }

    /// Marks done those not done yet; the selection ends.
    fn mark_done(&self, window: &mut Window, cx: &mut App) {
        for item in self.items.iter().filter(|item| !item.done) {
            run(move_to(&self.engine, item.key.clone(), Group::Done, false), window, cx);
        }
        (self.clear)(window, cx);
    }

    /// What a row shortcut does to them all: moves them to `to`, or (Done) marks them done.
    pub(crate) fn apply(&self, to: Group, window: &mut Window, cx: &mut App) {
        match to {
            Group::Done => self.mark_done(window, cx),
            Group::NeedsMe | Group::Later | Group::Dismissed => self.move_all(to, window, cx),
        }
    }

    /// "Start a session with 3 items".
    fn start_label(&self) -> SharedString {
        rust_i18n::t!("selection.start", count = self.count())
            .into_owned()
            .into()
    }

    /// The bar over the list's foot, its ids under `id`: how many are chosen, the × clearing them;
    /// Move to… (the inbox's groups), Done, and Start a session with them, the primary, last.
    pub(crate) fn bar(&self, id: &str) -> SelectionBar {
        let count: SharedString = rust_i18n::t!("selection.count", count = self.count())
            .into_owned()
            .into();
        let clear = Rc::clone(&self.clear);
        let moving = self.clone();
        let move_menu = move |_: &mut Window, _: &mut App| {
            MOVES.iter().fold(Menu::new(), |menu, &(to, icon)| {
                let selection = moving.clone();
                menu.item(
                    MenuItem::new(text(to.label_key(selection.agent)))
                        .icon(icon)
                        .disabled(!selection.moves_any(to))
                        .on_click(move |_, window, cx| selection.move_all(to, window, cx)),
                )
            })
        };
        let (done, start) = (self.clone(), Rc::clone(&self.start));
        SelectionBar::new(SharedString::from(id.to_owned()), count)
            .on_clear(text("selection.clear"), move |_, window, cx| clear(window, cx))
            .action(DropdownMenu::new(
                Button::new(SharedString::from(format!("{id}-move")), text("selection.move")).size(ControlSize::Md),
                move_menu,
            ))
            .action(
                Button::new(SharedString::from(format!("{id}-done")), text("selection.done"))
                    .leading_icon(IconName::CircleCheck)
                    .size(ControlSize::Md)
                    .disabled(!self.any_not_done())
                    .on_click(move |_, window, cx| done.mark_done(window, cx)),
            )
            .primary(
                Button::new(SharedString::from(format!("{id}-start")), self.start_label())
                    .leading_icon(IconName::MessageSquarePlus)
                    .variant(ButtonVariant::Primary)
                    .size(ControlSize::Md)
                    .on_click(move |_, window, cx| start(window, cx)),
            )
    }

    /// The menu of a chosen row: what the bar offers, for them all.
    pub(crate) fn menu(&self) -> Menu {
        let start = Rc::clone(&self.start);
        let mut menu = Menu::new()
            .item(
                MenuItem::new(self.start_label())
                    .icon(IconName::MessageSquarePlus)
                    .on_click(move |_, window, cx| start(window, cx)),
            )
            .separator();
        for (to, icon) in MOVES {
            if self.moves_any(to) {
                let selection = self.clone();
                menu = menu.item(
                    MenuItem::new(to.move_label(self.agent))
                        .icon(icon)
                        .on_click(move |_, window, cx| selection.move_all(to, window, cx)),
                );
            }
        }
        let done = self.clone();
        menu.item(
            MenuItem::new(text("inbox.done"))
                .icon(IconName::Check)
                .disabled(!self.any_not_done())
                .on_click(move |_, window, cx| done.mark_done(window, cx)),
        )
    }
}
