//! The title bar's field that finds commands and things to open, its results hanging under it.

use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Entity, Keystroke, StyleRefinement, Window};

use crate::{Kbd, SearchList, SearchListLabels, SearchListSection, SearchListState};

gpui_kit::actions!(
    command_palette,
    [
        /// Puts the focus in the command palette's field, its results open: the app binds its
        /// keys (Ctrl+K and Ctrl+Shift+P, Cmd on macOS) and calls [`SearchListState::focus`].
        FocusCommandPalette
    ]
);

/// The field that finds what to run or open, in the middle of the title bar
/// ([`TitleBar::center`](crate::TitleBar::center)), always in sight: its results hang under it
/// while it has the focus, over the window, nothing dimmed. They come in sections (Commands,
/// Items, a forge's answer), each result on two lines, what matched in bold.
///
/// A [`SearchList`] hanging from its field, the keys that reach it shown at the field's end while
/// it is closed, Escape's while it is open. Its owner binds the keys to [`FocusCommandPalette`],
/// finds the results ([`SearchListEvent::Query`](crate::SearchListEvent::Query)) and runs or
/// opens the one chosen ([`SearchListEvent::Confirm`](crate::SearchListEvent::Confirm)).
///
/// Escape empties the field, then leaves: the focus goes back where it was before it came in, by
/// the keys or a click on the field ([`SearchListEvent::Dismiss`](crate::SearchListEvent::Dismiss)
/// needs nothing from its owner). When a result opens something (an item in a tab), its owner
/// closes it with [`SearchListState::dismiss_to`], the focus handed to what opened. Its results
/// are no lower than the window: in a low window, at a large text size, the list scrolls and the
/// count under it stays in sight.
#[derive(IntoElement)]
pub struct CommandPalette {
    id: ElementId,
    state: Entity<SearchListState>,
    list: SearchList,
    shortcut: Option<Keystroke>,
}

impl std::fmt::Debug for CommandPalette {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandPalette")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl CommandPalette {
    /// The palette of `state`.
    pub fn new(id: impl Into<ElementId>, state: &Entity<SearchListState>, labels: SearchListLabels) -> Self {
        let id = id.into();
        Self {
            list: SearchList::new(id.clone(), state, labels).hanging(),
            id,
            state: state.clone(),
            shortcut: None,
        }
    }

    /// Adds a section of results; repeat for several, in order.
    #[must_use]
    pub fn section(mut self, section: SearchListSection) -> Self {
        self.list = self.list.section(section);
        self
    }

    /// What shows above the results when nothing matches: an [`Empty`](crate::Empty).
    #[must_use]
    pub fn empty<E: IntoElement>(mut self, empty: impl Fn(&mut Window, &mut App) -> E + 'static) -> Self {
        self.list = self.list.empty(empty);
        self
    }

    /// How many results there are, in words, under them and said as it changes: "10 results".
    #[must_use]
    pub fn status(mut self, status: impl Into<gpui_kit::SharedString>) -> Self {
        self.list = self.list.status(status);
        self
    }

    /// How many two-line rows show before the results scroll: 10 unless told.
    #[must_use]
    pub fn max_rows(mut self, rows: u16) -> Self {
        self.list = self.list.max_rows(rows);
        self
    }

    /// The keys that put the focus in it, shown in the field while it is closed.
    #[must_use]
    pub fn shortcut(mut self, keystroke: Keystroke) -> Self {
        self.shortcut = Some(keystroke);
        self
    }
}

impl RenderOnce for CommandPalette {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let keys = if self.state.read(cx).is_open() {
            Keystroke::parse("escape")
                .ok()
                .map(|keys| Kbd::new((id.clone(), "escape"), keys))
        } else {
            self.shortcut.map(|keys| Kbd::new((id.clone(), "shortcut"), keys))
        };
        self.list.when_some(keys, SearchList::trailing)
    }
}

impl Styled for CommandPalette {
    fn style(&mut self) -> &mut StyleRefinement {
        self.list.style()
    }
}
