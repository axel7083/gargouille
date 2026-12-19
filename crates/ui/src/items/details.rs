//! The parts of an item's details (#114): its header, the items linked to it, its merge box and
//! its reviewers. Each is generic: every word comes from the caller, sources are data.

use std::rc::Rc;

use gpui_kit::StyleRefinement;
use gpui_kit::assets::IconName;
use gpui_kit::component::{ActiveTheme as _, Icon, Sizable as _, StyledExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Role, SharedString, TestSupportExt as _, Window, div,
};

use super::facts::check_icon;
use super::{CheckState, ItemMark, LinkedItem};
use crate::overlays::MenuBuilder;
use crate::tokens::{ControlSize, Radius, Space, Typography, TypographyExt as _};
use crate::{Avatar, Collapsible, Cut, Item, ItemGroup, ItemSize, Label, Menu, TextLink};

type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// The head of an item's details: its mark and reference, then its title, who opened it and
/// when, its labels, and what to do with it. Its state is its mark's colour, said by the mark's
/// name and tooltip ([`ItemMark::label`]): no word beside it.
///
/// Its reference is a [`TextLink`]: a click opens the item, a right click its menu. The tools
/// at the end of the first line (open in the browser, more) are the caller's ghost buttons.
/// Under a list that shows the item already, it can leave its reference out
/// ([`ItemHeader::without_reference`]): its title comes first.
#[derive(IntoElement)]
pub struct ItemHeader {
    style: StyleRefinement,
    id: ElementId,
    mark: ItemMark,
    reference: SharedString,
    title: SharedString,
    byline: Option<AnyElement>,
    author: Option<(SharedString, Option<std::sync::Arc<std::path::Path>>)>,
    labels: Vec<AnyElement>,
    tools: Vec<AnyElement>,
    actions: Vec<AnyElement>,
    on_reference: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
    reference_shown: bool,
}

impl ItemHeader {
    /// The head of the item `reference` ("acme/infra!88"), titled `title`.
    pub fn new(
        id: impl Into<ElementId>,
        mark: ItemMark,
        reference: impl Into<SharedString>,
        title: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            mark,
            reference: reference.into(),
            title: title.into(),
            byline: None,
            author: None,
            labels: Vec::new(),
            tools: Vec::new(),
            actions: Vec::new(),
            on_reference: None,
            menu: None,
            reference_shown: true,
        }
    }

    /// Who opened it, what it wants and when, under the title: text and [`TextLink`]s for the
    /// names in it.
    #[must_use]
    pub fn byline(mut self, byline: impl IntoElement) -> Self {
        self.byline = Some(byline.into_any_element());
        self
    }

    /// Who opened it, `name`, and their `picture` (a file on this computer, see
    /// [`Avatar::src`]): their small avatar at the start of the [byline](ItemHeader::byline),
    /// their initials until the picture is loaded. Only for the eye: the byline names them.
    /// Without a byline, nothing shows.
    #[must_use]
    pub fn author(mut self, name: impl Into<SharedString>, picture: Option<std::sync::Arc<std::path::Path>>) -> Self {
        self.author = Some((name.into(), picture));
        self
    }

    /// Adds a label: a [`LabelTag`](crate::LabelTag); repeat for several.
    #[must_use]
    pub fn label_tag(mut self, label: impl IntoElement) -> Self {
        self.labels.push(label.into_any_element());
        self
    }

    /// Adds a tool at the end of the first line: a ghost icon [`Button`](crate::Button), a
    /// [`DropdownMenu`](crate::DropdownMenu); repeat for several.
    #[must_use]
    pub fn tool(mut self, tool: impl IntoElement) -> Self {
        self.tools.push(tool.into_any_element());
        self
    }

    /// Adds an action under it: a [`Button`](crate::Button), the agent's suggestion first;
    /// repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// Leaves its mark and reference line out, where a list right above shows the item chosen:
    /// its title comes first, its tools at the end of the title's first line. Its
    /// accessible name still says the reference, after the title.
    #[must_use]
    pub fn without_reference(mut self) -> Self {
        self.reference_shown = false;
        self
    }

    /// What a click on its reference does: open the item. No effect
    /// [`without_reference`](Self::without_reference): there is no reference to click.
    #[must_use]
    pub fn on_reference(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_reference = Some(Rc::new(handler));
        self
    }

    /// The item's menu, on a right click of its reference and its title.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(menu));
        self
    }
}

impl RenderOnce for ItemHeader {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let id = self.id.clone();
        let title = Label::new(self.title.clone())
            .id((id.clone(), "title"))
            .typography(Typography::Lg)
            .font_weight(FontWeight::SEMIBOLD)
            .line_clamp(3);
        let title = match self.menu.clone() {
            Some(menu) => crate::ContextMenu::new(
                (id.clone(), "title-menu"),
                self.title.clone(),
                title,
                move |window, cx| menu(window, cx),
            )
            .into_any_element(),
            None => title.into_any_element(),
        };
        // What follows the reference, or the title, keeps its room: the text gives way (#883).
        let tools = div()
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(Space::Xxs)
            .children(self.tools);
        let (name, head): (SharedString, _) = if self.reference_shown {
            // Built only where it shows: its click and its menu, the item's.
            // Cut in its middle past the room its tools leave, so its owner and number show.
            let mut reference = TextLink::new((id.clone(), "reference"), self.reference.clone()).cut(Cut::Middle);
            if let Some(handler) = self.on_reference {
                reference = reference.on_click(move |event, window, cx| handler(event, window, cx));
            }
            if let Some(menu) = self.menu {
                reference = reference.context_menu(move |window, cx| menu(window, cx));
            }
            let line = div()
                .flex()
                .items_center()
                .gap(Space::Sm)
                .min_h(ControlSize::Sm.height())
                .child(div().flex_shrink_0().flex().child(self.mark))
                .child(reference)
                .child(div().flex_1())
                .child(tools);
            (
                self.title,
                div().flex().flex_col().gap(Space::Xs).child(line).child(title),
            )
        } else {
            // The title first; the tools at the end of its first line, centred on it.
            let kept = div()
                .flex_shrink_0()
                .h(Typography::Lg.line_height())
                .flex()
                .items_center()
                .gap(Space::Sm)
                .child(tools);
            (
                // As every item of the kit says itself: its reference first, then its title; its
                // mark not drawn, its state after them.
                match self.mark.name() {
                    Some(state) => format!("{}, {}, {state}", self.reference, self.title).into(),
                    None => format!("{}, {}", self.reference, self.title).into(),
                },
                div()
                    .flex()
                    .items_start()
                    .gap(Space::Sm)
                    .child(div().flex_1().min_w_0().child(title))
                    .child(kept),
            )
        };
        (div()
            .id(id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(name)
            .flex()
            .flex_col()
            .gap(Space::Xs)
            .child(head)
            .children(self.byline.map(|byline| byline_row(&id, self.author, byline)))
            .when(!self.labels.is_empty(), |header| {
                header.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(Space::Xs)
                        .pt(Space::Xxs)
                        .children(self.labels),
                )
            })
            .when(!self.actions.is_empty(), |header| {
                header.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(Space::Sm)
                        .pt(Space::Xs)
                        .children(self.actions),
                )
            }))
        .refine_style(&style)
    }
}

/// The byline of the header `id`, after its `author`'s small avatar (as small as a reviewer's),
/// on the byline's first line when it wraps.
fn byline_row(
    id: &ElementId,
    author: Option<(SharedString, Option<std::sync::Arc<std::path::Path>>)>,
    byline: AnyElement,
) -> gpui_kit::Div {
    let avatar = author.map(|(name, picture)| {
        let avatar = Avatar::new((id.clone(), "author-avatar"), name)
            .size(ControlSize::Sm)
            .decorative();
        match picture {
            Some(file) => avatar.src(file),
            None => avatar,
        }
    });
    div()
        .flex()
        .items_start()
        .gap(Space::Sm)
        .typography(Typography::Sm)
        .children(avatar.map(|avatar| {
            div()
                .flex_shrink_0()
                .h(Typography::Sm.line_height())
                .flex()
                .items_center()
                .child(avatar)
        }))
        .child(div().flex_1().min_w_0().child(byline))
}

impl Styled for ItemHeader {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for ItemHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ItemHeader")
            .field("id", &self.id)
            .field("reference", &self.reference)
            .finish_non_exhaustive()
    }
}

/// The items linked to one: a list, never behind a "+N". Open ones first, in an
/// [`ItemGroup`] (one tab stop, the arrows moving among them); the merged or closed ones folded
/// under them, with their count. A section that folds, its count and actions (link an item) in
/// its title.
#[derive(IntoElement)]
pub struct LinkedItems {
    style: StyleRefinement,
    id: ElementId,
    title: SharedString,
    items: Vec<LinkedItem>,
    suggested: Option<(SharedString, Vec<LinkedItem>)>,
    done: Option<(SharedString, Vec<LinkedItem>)>,
    empty: Option<SharedString>,
    actions: Vec<AnyElement>,
}

impl LinkedItems {
    /// An empty list titled `title` ("Linked").
    pub fn new(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            title: title.into(),
            items: Vec::new(),
            suggested: None,
            done: None,
            empty: None,
            actions: Vec::new(),
        }
    }

    /// Adds an item still going on; repeat for several.
    #[must_use]
    pub fn item(mut self, item: LinkedItem) -> Self {
        self.items.push(item);
        self
    }

    /// Items found and not linked yet ([`LinkedItem::suggestion`]), under `title` ("Suggested"),
    /// last (after the linked ones and those over): nothing above moves when a suggestion comes
    /// or goes.
    #[must_use]
    pub fn suggested(mut self, title: impl Into<SharedString>, items: impl IntoIterator<Item = LinkedItem>) -> Self {
        self.suggested = Some((title.into(), items.into_iter().collect()));
        self
    }

    /// The items over (merged, closed, done), folded under `title` ("Merged or closed").
    #[must_use]
    pub fn done(mut self, title: impl Into<SharedString>, items: impl IntoIterator<Item = LinkedItem>) -> Self {
        self.done = Some((title.into(), items.into_iter().collect()));
        self
    }

    /// What it says with nothing linked ("Nothing linked yet").
    #[must_use]
    pub fn empty(mut self, text: impl Into<SharedString>) -> Self {
        self.empty = Some(text.into());
        self
    }

    /// Adds an action in its title: a ghost icon [`Button`](crate::Button) linking an item;
    /// repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for LinkedItems {
    fn render(mut self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let id = self.id.clone();
        let done_count = self.done.as_ref().map_or(0, |(_, items)| items.len());
        let count = self.items.len() + done_count;
        let open = (!self.items.is_empty())
            .then(|| ItemGroup::new((id.clone(), "open"), self.title.clone()).items(self.items));
        let suggested = self
            .suggested
            .filter(|(_, items)| !items.is_empty())
            .map(|(title, items)| {
                div()
                    .flex()
                    .flex_col()
                    .gap(Space::Xxs)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(Space::Xs)
                            .px(Space::Xs)
                            .pt(Space::Xs)
                            .child(
                                crate::Icon::new(IconName::Sparkles)
                                    .size(crate::IconSize::Sm)
                                    .tone(crate::IconTone::Muted),
                            )
                            .child(Label::secondary(title.clone()).id((id.clone(), "suggested-title"))),
                    )
                    .child(ItemGroup::new((id.clone(), "suggested"), title).items(items))
            });
        let done = self.done.filter(|(_, items)| !items.is_empty()).map(|(title, items)| {
            Collapsible::new((id.clone(), "done"), title.clone())
                .count(items.len())
                .content(ItemGroup::new((id.clone(), "done-items"), title).items(items))
        });
        let empty = (count == 0)
            .then_some(self.empty)
            .flatten()
            .map(|text| Label::secondary(text).id((id.clone(), "empty")).px(Space::Xs));
        let mut section = Collapsible::new(id.clone(), self.title).open(true).content(
            div()
                .flex()
                .flex_col()
                .gap(Space::Xxs)
                .children(open)
                .children(done)
                .children(empty)
                // Last: what is linked, over, or the sentence saying nothing is, never moves as
                // suggestions come and go.
                .children(suggested),
        );
        if !self.actions.is_empty() {
            section = section.trailing(div().flex().items_center().gap(Space::Xxs).children(self.actions));
        }
        if count > 0 {
            section = section.count(count);
        }
        *section.style() = style;
        section
    }
}

impl Styled for LinkedItems {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for LinkedItems {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkedItems")
            .field("id", &self.id)
            .field("items", &self.items.len())
            .finish_non_exhaustive()
    }
}

/// Whether a change can merge, what it waits on, and how to merge it: its state in a line,
/// each requirement (checks, approvals, conflicts) with its own state, then the actions.
///
/// GitHub's merge box and GitLab's merge widget, in one shape. A requirement's state is a
/// [`CheckState`], drawn as a check's.
#[derive(IntoElement)]
pub struct MergeBox {
    style: StyleRefinement,
    id: ElementId,
    state: CheckState,
    title: SharedString,
    description: Option<SharedString>,
    requirements: Vec<(CheckState, SharedString, Option<AnyElement>)>,
    actions: Vec<AnyElement>,
}

impl MergeBox {
    /// The box of a change whose merge is in `state`, saying `title` ("Blocked", "Ready to
    /// merge").
    pub fn new(id: impl Into<ElementId>, state: CheckState, title: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            state,
            title: title.into(),
            description: None,
            requirements: Vec::new(),
            actions: Vec::new(),
        }
    }

    /// Why, under the title: "1 approval needed; yours was reset".
    #[must_use]
    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Adds a requirement in `state`: "Checks passed", "No conflicts with 1.3.x"; repeat for
    /// several.
    #[must_use]
    pub fn requirement(mut self, state: CheckState, text: impl Into<SharedString>) -> Self {
        self.requirements.push((state, text.into(), None));
        self
    }

    /// Adds a requirement with something at its end: a link to what blocks it.
    #[must_use]
    pub fn requirement_with(
        mut self,
        state: CheckState,
        text: impl Into<SharedString>,
        trailing: impl IntoElement,
    ) -> Self {
        self.requirements
            .push((state, text.into(), Some(trailing.into_any_element())));
        self
    }

    /// Adds an action: merge (the primary one), merge when ready; repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }
}

impl RenderOnce for MergeBox {
    fn render(mut self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let border = cx.theme().border;
        let (icon, color) = check_icon(self.state, cx);
        let id = self.id.clone();
        let requirements = self
            .requirements
            .into_iter()
            .enumerate()
            .map(|(index, (state, text, trailing))| {
                let (icon, color) = check_icon(state, cx);
                div()
                    .id((id.clone(), SharedString::from(format!("requirement-{index}"))))
                    .test_support()
                    .role(Role::ListItem)
                    .aria_label(text.clone())
                    .min_h(ControlSize::Sm.height())
                    .flex()
                    .items_center()
                    .gap(Space::Sm)
                    .child(Icon::new(icon).small().text_color(color))
                    .child(
                        Label::new(text)
                            .id((id.clone(), SharedString::from(format!("requirement-{index}-text"))))
                            .typography(Typography::Sm)
                            .flex_1()
                            .truncate(),
                    )
                    .children(trailing)
            })
            .collect::<Vec<_>>();
        (div()
            .id(id.clone())
            .test_support()
            .role(Role::Group)
            .aria_label(self.title.clone())
            .flex()
            .flex_col()
            .gap(Space::Sm)
            .p(Space::Md)
            .rounded(Radius::Lg.get(cx))
            .border_1()
            .border_color(border)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(Space::Sm)
                    .child(div().pt(Space::Xxs).child(Icon::new(icon).text_color(color)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                Label::new(self.title)
                                    .id((id.clone(), "title"))
                                    .font_weight(FontWeight::SEMIBOLD),
                            )
                            .children(
                                self.description
                                    .map(|description| Label::secondary(description).id((id.clone(), "description"))),
                            ),
                    ),
            )
            .when(!requirements.is_empty(), |merge| {
                merge.child(
                    div()
                        .id((id.clone(), "requirements"))
                        .test_support()
                        .role(Role::List)
                        .flex()
                        .flex_col()
                        .pt(Space::Xs)
                        .border_t_1()
                        .border_color(border)
                        .children(requirements),
                )
            })
            .when(!self.actions.is_empty(), |merge| {
                merge.child(div().flex().flex_wrap().gap(Space::Sm).children(self.actions))
            }))
        .refine_style(&style)
    }
}

impl Styled for MergeBox {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for MergeBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MergeBox")
            .field("id", &self.id)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// Where a reviewer stands on a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReviewState {
    /// Approved.
    Approved,
    /// Asked for changes.
    ChangesRequested,
    /// Commented without a verdict.
    Commented,
    /// Asked to review, has not yet.
    Pending,
    /// Their review no longer counts: dismissed, or reset by a push.
    Dismissed,
}

impl ReviewState {
    /// Its icon and colour: the one place a review's state becomes a picture.
    fn icon(self, cx: &App) -> (IconName, gpui_kit::Hsla) {
        let theme = cx.theme();
        match self {
            Self::Approved => (IconName::CircleCheck, theme.success),
            Self::ChangesRequested => (IconName::FileDiff, theme.danger),
            Self::Commented => (IconName::MessageCircle, theme.muted_foreground),
            Self::Pending => (IconName::CircleDot, theme.warning),
            Self::Dismissed => (IconName::CircleDashed, theme.muted_foreground),
        }
    }
}

/// A reviewer of a change: their avatar and name, where they stand, in a word and an icon; at
/// its end, what can be done (approve again, request again). An [`Item`] of size
/// [`ItemSize::Xs`]: in an [`ItemGroup`], reviewers are one tab stop.
#[derive(IntoElement)]
pub struct Reviewer {
    style: StyleRefinement,
    id: ElementId,
    name: SharedString,
    state: ReviewState,
    state_label: SharedString,
    avatar: Option<std::sync::Arc<std::path::Path>>,
    note: Option<SharedString>,
    actions: Vec<AnyElement>,
    on_click: Option<ClickHandler>,
    menu: Option<MenuBuilder>,
}

impl Reviewer {
    /// `name`, whose review is in `state`, said `state_label` ("approved").
    pub fn new(
        id: impl Into<ElementId>,
        name: impl Into<SharedString>,
        state: ReviewState,
        state_label: impl Into<SharedString>,
    ) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            name: name.into(),
            state,
            state_label: state_label.into(),
            avatar: None,
            note: None,
            actions: Vec::new(),
            on_click: None,
            menu: None,
        }
    }

    /// Their picture, a file on this computer: see [`Avatar::src`].
    #[must_use]
    pub fn avatar(mut self, file: impl Into<std::sync::Arc<std::path::Path>>) -> Self {
        self.avatar = Some(file.into());
        self
    }

    /// A note after the name, quieter: "code owner", "you".
    #[must_use]
    pub fn note(mut self, note: impl Into<SharedString>) -> Self {
        self.note = Some(note.into());
        self
    }

    /// Adds an action at its end: approve again, request a review again; repeat for several.
    #[must_use]
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.actions.push(action.into_any_element());
        self
    }

    /// What a click does: show the person.
    #[must_use]
    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }

    /// The person's menu, on a right click.
    #[must_use]
    pub fn context_menu(mut self, menu: impl Fn(&mut Window, &mut App) -> Menu + 'static) -> Self {
        self.menu = Some(Rc::new(menu));
        self
    }
}

/// The state of a review, as its icon and word.
#[derive(IntoElement)]
struct ReviewMark {
    id: ElementId,
    state: ReviewState,
    label: SharedString,
}

impl RenderOnce for ReviewMark {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (icon, color) = self.state.icon(cx);
        div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Status)
            .aria_label(self.label.clone())
            .flex()
            .items_center()
            .gap(Space::Xs)
            .child(Label::secondary(self.label).id((self.id, "label")))
            .child(Icon::new(icon).small().text_color(color))
    }
}

/// A reviewer's row title: the name, which gives way (#883), its note, then its state, kept
/// whole. Cut, its row says it whole in its tooltip ([`Item::title_tip`]).
#[derive(Clone, IntoElement)]
struct ReviewerTitle {
    id: ElementId,
    name: SharedString,
    note: Option<SharedString>,
    state: ReviewState,
    state_label: SharedString,
}

impl RenderOnce for ReviewerTitle {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let id = self.id;
        let name = Label::new(self.name)
            .id((id.clone(), "name"))
            .typography(Typography::Sm)
            .font_weight(FontWeight::MEDIUM)
            .min_w_0()
            .truncate();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(Space::Sm)
            .child(name)
            .children(
                self.note
                    .map(|note| Label::secondary(note).id((id.clone(), "note")).truncate()),
            )
            .child(div().flex_1())
            .child(div().flex_shrink_0().child(ReviewMark {
                id: (id, "state").into(),
                state: self.state,
                label: self.state_label,
            }))
    }
}

impl From<Reviewer> for Item {
    fn from(mut reviewer: Reviewer) -> Self {
        let style = std::mem::take(&mut reviewer.style);
        let id = reviewer.id.clone();
        let avatar = Avatar::new((id.clone(), "avatar"), reviewer.name.clone()).size(ControlSize::Sm);
        let avatar = match reviewer.avatar {
            Some(src) => avatar.src(src),
            None => avatar,
        };
        let name: SharedString = format!("{}, {}", reviewer.name, reviewer.state_label).into();
        // Cut, the row says the name whole in its tooltip (said in its name too), on hover and
        // while the keyboard is on it.
        let whole = reviewer.name.clone();
        let title = ReviewerTitle {
            id: id.clone(),
            name: reviewer.name,
            note: reviewer.note,
            state: reviewer.state,
            state_label: reviewer.state_label,
        };
        // The same title, not cut and under another id: what its tooltip measures it against.
        let natural = {
            let title = ReviewerTitle {
                id: (id.clone(), "natural").into(),
                ..title.clone()
            };
            move |_: &mut Window, _: &mut App| title.clone().into_any_element()
        };
        let title = div().flex_1().min_w_0().flex().child(title);
        let mut item = Item::new(id)
            .size(ItemSize::Xs)
            .label(name)
            .media(avatar)
            .title_element(title)
            .title_tip(whole, natural, false);
        for action in reviewer.actions {
            item = item.action(action);
        }
        if let Some(handler) = reviewer.on_click {
            item = item
                .link(true)
                .on_click(move |event, window, cx| handler(event, window, cx));
        }
        if let Some(menu) = reviewer.menu {
            item = item.context_menu(move |window, cx| menu(window, cx));
        }
        *item.style() = style;
        item
    }
}

impl RenderOnce for Reviewer {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        Item::from(self)
    }
}

impl Styled for Reviewer {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

impl std::fmt::Debug for Reviewer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reviewer")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}
