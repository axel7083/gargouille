use gpui_kit::StyleRefinement;
use gpui_kit::component::link::Link as KitLink;
use gpui_kit::component::{ActiveTheme as _, StyledExt as _, ThemeStyled as _};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div};

use crate::keyboard;
use crate::tokens::{Radius, Typography, TypographyExt as _};

/// A link out of the app: a web page, documentation. Inside the app, use a [`Button`](crate::Button).
///
/// Follows [shadcn-svelte's link button](https://www.shadcn-svelte.com/docs/components/button#link).
#[derive(Debug, IntoElement)]
pub struct Link {
    style: StyleRefinement,
    id: ElementId,
    label: SharedString,
    href: SharedString,
}

impl Link {
    /// A link showing `label`, opening `href` in the browser.
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>, href: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            label: label.into(),
            href: href.into(),
        }
    }
}

impl RenderOnce for Link {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Link)
            .aria_label(self.label.clone())
            .child(KitLink::new((self.id, "link")).href(self.href).child(self.label)))
        .refine_style(&style)
    }
}

impl Styled for Link {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

type ClickHandler = std::rc::Rc<dyn Fn(&gpui_kit::ClickEvent, &mut Window, &mut App)>;
type MenuBuilder = std::rc::Rc<dyn Fn(&mut Window, &mut App) -> crate::Menu>;

/// Something named in a line of text that leads to it, inside the app: a person, a branch, an
/// item's reference. In the text's size, its weight a step up; underlined on hover and on
/// keyboard focus. A tab stop that Enter follows, with the menu of what it names on
/// right click: every name on screen can be clicked and right-clicked.
///
/// shadcn-svelte has none: the inline anchor of its
/// [typography](https://www.shadcn-svelte.com/docs/components/typography), inside the app.
#[derive(IntoElement)]
pub struct TextLink {
    style: StyleRefinement,
    id: ElementId,
    text: SharedString,
    label: Option<SharedString>,
    step: Typography,
    mono: bool,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
}

impl TextLink {
    /// `text`, leading to what it names.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            text: text.into(),
            label: None,
            step: Typography::Sm,
            mono: false,
            on_click: None,
            menu: None,
        }
    }

    /// The step of the text around it: [`Typography::Sm`] unless set.
    #[must_use]
    pub fn typography(mut self, step: Typography) -> Self {
        self.step = step;
        self
    }

    /// In the monospace font, for an identifier: a branch, a commit.
    #[must_use]
    pub fn mono(mut self, mono: bool) -> Self {
        self.mono = mono;
        self
    }

    /// Its accessible name, when the text alone does not say what it is ("Ada Lovelace, author").
    #[must_use]
    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What a click or Enter does: open what it names. Without it, the name is plain text, out of
    /// the tab order.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }

    /// The menu of a right click (and Shift+F10): what it names offers.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> crate::Menu + 'static) -> Self {
        self.menu = Some(std::rc::Rc::new(menu));
        self
    }
}

impl RenderOnce for TextLink {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let name = self.label.clone().unwrap_or_else(|| self.text.clone());
        let foreground = cx.theme().foreground;
        let on_click = self.on_click;
        let stop = on_click.as_ref().map(|_| keyboard::tab_stop(&self.id, window, cx));
        let ring = stop.as_ref().is_some_and(|(_, ring)| *ring);
        let key = on_click.clone();
        let link = div()
            .id(self.id.clone())
            .test_support()
            .role(if on_click.is_some() { Role::Link } else { Role::Label })
            .aria_label(name.clone())
            .flex_shrink_0()
            .typography(self.step)
            // An identifier keeps the size of the text around it, in the monospace font.
            .when(self.mono, |link| link.font_family(crate::theme::MONO_FAMILY))
            .when(!self.mono, |link| link.font_weight(FontWeight::MEDIUM))
            .text_color(foreground)
            .rounded(Radius::Sm.get(cx))
            .when_some(stop, |link, (focus, _)| {
                link.cursor_pointer().hover(|link| link.underline()).track_focus(&focus)
            })
            .when(ring, |link| link.underline().focus_ring_style(window, cx))
            .when_some(on_click, |link, handler| {
                link.on_click(move |event, window, cx| handler(event, window, cx))
            })
            .on_key_down(move |event, window, cx| {
                if keyboard::follows(event)
                    && let Some(handler) = &key
                {
                    cx.stop_propagation();
                    handler(&gpui_kit::ClickEvent::default(), window, cx);
                }
            })
            .child(self.text)
            .refine_style(&style);
        match self.menu {
            Some(menu) => crate::ContextMenu::new((self.id, "menu"), name, link, move |window, cx| menu(window, cx))
                .into_any_element(),
            None => link.into_any_element(),
        }
    }
}

impl Styled for TextLink {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for TextLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TextLink")
            .field("id", &self.id)
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}
