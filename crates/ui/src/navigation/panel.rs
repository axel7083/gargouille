use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::StyledExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use crate::actions::Shortcut;
use crate::tokens::{ControlSize, Space, Typography, TypographyExt as _};
use crate::{Button, ButtonVariant, ISLAND_GROUP, Label};

/// The inset of a side panel's header, and of what sits under it ([`SidePanel::notice`](crate::SidePanel::notice)):
/// one leading edge for the panel's title and its notice.
pub(crate) const INSET: Space = Space::Md;

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The head of a panel: its title and count, its status, then its actions and a button to
/// collapse it. The status always shows: work running in the panel (a [`Spinner`](crate::Spinner)
/// while briefs are written) is seen without hovering it. The actions show only while the pointer
/// is over the panel or the focus is in it, as in the tool windows of an IDE: a panel at rest is
/// its title, its count, its status and its content, nothing else. Hidden, they are still tab
/// stops: Tab reaches them, and they show as it does.
#[derive(IntoElement)]
pub struct PanelHeader {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    count: Option<usize>,
    status: Option<AnyElement>,
    actions: Vec<AnyElement>,
    collapse: Option<(SharedString, ClickHandler)>,
    collapse_keys: Option<Shortcut>,
    show_actions: bool,
}

impl PanelHeader {
    /// The head of the panel `title`.
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            count: None,
            status: None,
            actions: Vec::new(),
            collapse: None,
            collapse_keys: None,
            show_actions: false,
        }
    }

    /// How many things the panel holds.
    #[must_use]
    pub fn count(mut self, count: usize) -> Self {
        self.count = Some(count);
        self
    }

    /// Something right after the count, always shown, unlike the actions, at its own width: a
    /// [`Spinner`](crate::Spinner) named for the work that runs ("Writing briefs · 12 of 34").
    /// Its name is read by assistive technology only: the owner says the same where it can be
    /// read (the status bar).
    #[must_use]
    pub fn status(mut self, status: impl IntoElement) -> Self {
        self.status = Some(status.into_any_element());
        self
    }

    /// Adds an action, shown on hover: a ghost icon [`Button`]; repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// A button that collapses the panel, named `label`, shown on hover after the actions.
    #[must_use]
    pub fn on_collapse(
        mut self,
        label: impl Into<SharedString>,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.collapse = Some((label.into(), Rc::new(handler)));
        self
    }

    /// The keys that collapse the panel too, shown in the collapse button's tooltip: those bound
    /// to `action` in `context` ([`Button::shortcut`]). Without [`PanelHeader::on_collapse`]
    /// there is no button to show them.
    #[must_use]
    pub fn collapse_shortcut(mut self, action: &dyn gpui_kit::Action, context: Option<&str>) -> Self {
        self.collapse_keys = Some(Shortcut::new(action, context));
        self
    }

    /// Shows the actions without hover or focus in them: the panel holds the focus (a
    /// [`SidePanel`](crate::SidePanel) does this), or a story draws them.
    #[must_use]
    pub fn show_actions(mut self, show: bool) -> Self {
        self.show_actions = show;
        self
    }
}

impl RenderOnce for PanelHeader {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        // The actions' own focus, around them: one of them focused, they show.
        let within = window.use_keyed_state((self.id.clone(), "actions"), cx, |_, cx| cx.focus_handle());
        let within = within.read(cx).clone();

        let keys = self.collapse_keys;
        let collapse = self.collapse.map(|(label, handler)| {
            Button::icon((self.id.clone(), "collapse"), IconName::Minus, label)
                .variant(ButtonVariant::Ghost)
                .size(ControlSize::Sm)
                .with_shortcut(keys)
                .on_click(move |event, window, cx| handler(event, window, cx))
        });
        let show = self.show_actions || within.contains_focused(window, cx);
        // Its title gives way to its count, status and actions, which keep their room (#883).
        let title = |id: ElementId| Label::new(self.title.clone()).id(id).font_weight(FontWeight::SEMIBOLD);
        let natural = title((self.id.clone(), "title-natural").into());
        let title = crate::display::CutText::new((self.id.clone(), "title"), self.title.clone()).wrap(
            title((self.id.clone(), "title").into()),
            move |_, _| natural.into_any_element(),
            window,
            cx,
        );
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Toolbar)
            .aria_label(self.title.clone())
            .flex_shrink_0()
            .h(ControlSize::Lg.height())
            .flex()
            .items_center()
            .gap(Space::Xs)
            .px(INSET)
            .child(title)
            .children(self.count.map(|count| {
                Label::new(count.to_string())
                    .id((self.id.clone(), "count"))
                    .typography(Typography::Sm)
                    .muted(true)
                    .flex_shrink_0()
            }))
            .children(self.status.map(|status| {
                div()
                    .id((self.id.clone(), "status"))
                    .test_support()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .child(status)
            }))
            .child(div().flex_1())
            .child(
                div()
                    .id((self.id.clone(), "actions"))
                    .test_support()
                    .track_focus(&within)
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(Space::Xxs)
                    .map(|actions| crate::keyboard::quiet_until_hovered(actions, ISLAND_GROUP, show))
                    .children(self.actions)
                    .children(collapse),
            ))
        .refine_style(&style)
    }
}

impl Styled for PanelHeader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for PanelHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PanelHeader")
            .field("id", &self.id)
            .field("title", &self.title)
            .finish_non_exhaustive()
    }
}
