//! A few views of one thing, one shown: a segmented control.

use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FocusHandle, KeyDownEvent, Role, SharedString, TestSupportExt as _, Window, div};

use crate::Label;
use crate::keyboard;
use crate::tokens::{ActiveDensity as _, ControlSize, Radius, Space, TypographyExt as _};

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;

/// A few views of one thing side by side, joined, the shown one raised: a segmented control
/// ("Conversation | Changes", "List | Board").
///
/// Follows [shadcn-svelte's tabs](https://www.shadcn-svelte.com/docs/components/tabs), its list
/// alone: what each view shows is the caller's. For assistive technology and tests, a tab list
/// named by its label, each view a tab `{id}-{index}`, the shown one selected. From the
/// keyboard, the WAI-ARIA [tabs](https://www.w3.org/WAI/ARIA/apg/patterns/tabs/) with the choice
/// following the focus: the shown view is the switch's one tab stop; Left, Right, Home and End
/// show the previous, next, first or last view and focus it.
///
/// ```ignore
/// ViewSwitch::new("session-view", text("session.view"))
///     .view(text("session.conversation"))
///     .view(text("session.changes"))
///     .selected(0)
///     .on_select(|index, _, _| {})
/// ```
#[derive(IntoElement)]
pub struct ViewSwitch {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    views: Vec<(SharedString, Option<IconName>)>,
    selected: usize,
    size: Option<ControlSize>,
    on_select: Option<SelectHandler>,
}

impl ViewSwitch {
    /// A switch without views; `label` says what they are views of ("Session view").
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            views: Vec::new(),
            selected: 0,
            size: None,
            on_select: None,
        }
    }

    /// Adds a view named `label`; repeat for several.
    #[must_use]
    pub fn view(mut self, label: impl Into<SharedString>) -> Self {
        self.views.push((label.into(), None));
        self
    }

    /// Adds a view named `label`, `icon` before its name; repeat for several.
    #[must_use]
    pub fn view_with_icon(mut self, label: impl Into<SharedString>, icon: IconName) -> Self {
        self.views.push((label.into(), Some(icon)));
        self
    }

    /// The view shown, by its index; past the last, the last.
    #[must_use]
    pub fn selected(mut self, index: usize) -> Self {
        self.selected = index;
        self
    }

    /// Its size, instead of the density's.
    #[must_use]
    pub fn size(mut self, size: ControlSize) -> Self {
        self.size = Some(size);
        self
    }

    /// What choosing a view does, given its index: with the pointer or the keyboard.
    #[must_use]
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

/// The id of view `index` of the switch `id`.
fn view_id(id: &ElementId, index: usize) -> ElementId {
    ElementId::Name(format!("{id}-{index}").into())
}

impl RenderOnce for ViewSwitch {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let size = self.size.unwrap_or_else(|| cx.density().size());
        let theme = cx.theme();
        let (fg, muted, raised, edge, track) = (
            theme.tab_active_foreground,
            theme.muted_foreground,
            theme.tokens.background,
            theme.input,
            theme.tokens.tab_bar_segmented,
        );
        let count = self.views.len();
        // Each view's focus, kept with it; only the shown one is a tab stop.
        let stops: Vec<(FocusHandle, bool)> = (0..count)
            .map(|index| keyboard::tab_stop(&view_id(&self.id, index), window, cx))
            .collect();
        let handles: Rc<Vec<FocusHandle>> = Rc::new(stops.iter().map(|(focus, _)| focus.clone()).collect());
        let chosen = self.selected.min(count.saturating_sub(1));
        let on_select = self.on_select;
        let id = self.id.clone();
        let views = self
            .views
            .into_iter()
            .zip(stops)
            .enumerate()
            .map(|(index, ((label, icon), (focus, ring)))| {
                let selected = index == chosen;
                let color = if selected { fg } else { muted };
                let keys = (on_select.clone(), handles.clone());
                div()
                    .id(view_id(&id, index))
                    .test_support()
                    .role(Role::Tab)
                    .aria_label(label.clone())
                    .aria_selected(selected)
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(count)
                    .h_full()
                    .flex()
                    .items_center()
                    .gap(Space::Xs)
                    .px(size.padding_x())
                    .rounded(Radius::Md.get(cx))
                    .text_color(color)
                    // Raised, and outlined so it shows on a dark track too (shadcn-svelte's
                    // dark tabs). The others keep a clear border: the same size.
                    .border_1()
                    .border_color(if selected { edge } else { gpui_kit::transparent_black() })
                    .when(selected, |view| view.bg(raised).shadow_xs())
                    .when(!selected, |view| view.hover(move |view| view.text_color(fg)))
                    .when_some(on_select.clone(), |view, handler| {
                        view.on_click(move |_, window, cx| handler(&index, window, cx))
                    })
                    .track_focus(&focus.tab_stop(selected))
                    .on_key_down(view_keys(index, keys))
                    .when(ring, |view| view.focus_ring_style(window, cx))
                    .children(icon.map(|icon| Icon::new(icon).text_color(color)))
                    .child(
                        Label::new(label)
                            .id(ElementId::Name(format!("{id}-{index}-label").into()))
                            .typography(size.typography())
                            .text_color(color),
                    )
            });
        div()
            .id(self.id)
            .test_support()
            .role(Role::TabList)
            .aria_label(self.label)
            .flex()
            .flex_shrink_0()
            .items_center()
            .h(size.height())
            .p(Space::Xxs)
            .gap(Space::Xxs)
            .rounded(Radius::Lg.get(cx))
            .bg(track)
            .children(views)
            .refine_style(&style)
    }
}

/// The keys of view `index`: the arrows show and focus another (`keys`: what choosing does, the
/// views' focus).
fn view_keys(
    index: usize,
    keys: (Option<SelectHandler>, Rc<Vec<FocusHandle>>),
) -> impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static {
    move |event, window, cx| {
        let (on_select, handles) = &keys;
        let Some(to) = keyboard::moves_across(event).map(|to| to.from(index, handles.len())) else {
            return;
        };
        cx.stop_propagation();
        if to == index {
            return;
        }
        if let Some(handler) = on_select {
            handler(&to, window, cx);
        }
        window.focus(&handles[to], cx);
    }
}

impl Styled for ViewSwitch {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ViewSwitch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewSwitch")
            .field("id", &self.id)
            .field("label", &self.label)
            .field("views", &self.views.len())
            .finish_non_exhaustive()
    }
}
