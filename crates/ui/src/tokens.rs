//! The design tokens: every size the interface uses, defined once (docs/design.md).
//!
//! Sizes are written in pixels at the base font size and stored in rems, so the whole interface
//! scales with the base. Names follow gpui-kit's token scales (`SpacingTokens`,
//! `TypographyTokens`, `RadiusTokens`). Components and the app take their sizes from here, never
//! from numbered helpers such as `p_3` or `text_sm` (`cargo xtask check-ui`).

#![expect(
    clippy::disallowed_methods,
    reason = "the tokens are the one place raw sizes are written"
)]

use gpui_kit::component::{ActiveTheme as _, Size};
use gpui_kit::{
    AbsoluteLength, App, DefiniteLength, Global, Length, Pixels, Rems, Size as Dimensions, Styled, px, rems, size,
};

use crate::theme;

/// The base font size: the rem, of which every other size is a multiple.
const BASE: f32 = 14.;

/// The base font size: the default text size ([`theme::text_size`]), at which every token is
/// written in pixels.
#[must_use]
pub fn base_font_size() -> Pixels {
    px(BASE)
}

/// `pixels`, at the base font size, in rems.
fn at_base(pixels: f32) -> Rems {
    rems(pixels / BASE)
}

/// A size the content gives in CSS pixels, not the design (an image's own, an `<img>`'s
/// `width`), in rems: it scales with the interface as a browser's zoom scales a page.
#[must_use]
pub fn content_pixels(pixels: f32) -> Rems {
    at_base(pixels)
}

/// Space between and around things: padding, gaps, margins. gpui-kit's spacing scale, in pixels
/// at the base: 2, 4, 8, 12, 16, 24, 32.
///
/// ```ignore
/// div().p(Space::Lg).gap(Space::Sm)
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Space {
    /// 2 px: an optical correction, a compact separator.
    Xxs,
    /// 4 px: an icon and its label in a menu, a title and its description.
    Xs,
    /// 8 px: an icon and its label in a button, the actions of a dialog.
    Sm,
    /// 12 px: the columns of a row, compact form rows.
    Md,
    /// 16 px: a panel's padding, form groups.
    Lg,
    /// 24 px: between major blocks.
    Xl,
    /// 32 px: breathing room around an empty state.
    Xxl,
}

impl Space {
    /// `factor` of the space: a picture's height in whole steps (`Space::Xxl.times(2.)`).
    #[must_use]
    pub fn times(self, factor: f32) -> Rems {
        rems(self.rems().0 * factor)
    }

    /// The space, negative: to pull something over its parent's edge.
    #[must_use]
    pub fn negative(self) -> Rems {
        rems(-self.rems().0)
    }

    /// The space in rems.
    #[must_use]
    pub fn rems(self) -> Rems {
        at_base(match self {
            Self::Xxs => 2.,
            Self::Xs => 4.,
            Self::Sm => 8.,
            Self::Md => 12.,
            Self::Lg => 16.,
            Self::Xl => 24.,
            Self::Xxl => 32.,
        })
    }
}

/// A list's scrollbar ([`ListBox`](crate::ListBox)), drawn over its rows' end, at its edge: thin
/// at rest, wider under the pointer, caught as wide as it gets. A list's rows keep
/// [`Reach`](Self::Reach) clear at their end, so it hides none of what they show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollbarWidth {
    /// 4 px: its thumb at rest.
    Rest,
    /// 8 px: its thumb under the pointer, or dragged.
    Hover,
    /// 8 px: where the pointer catches it.
    Reach,
}

impl ScrollbarWidth {
    /// The width in rems.
    #[must_use]
    pub fn rems(self) -> Rems {
        match self {
            Self::Rest => Space::Xs.rems(),
            Self::Hover | Self::Reach => Space::Sm.rems(),
        }
    }
}

impl From<Space> for AbsoluteLength {
    fn from(space: Space) -> Self {
        space.rems().into()
    }
}

impl From<Space> for DefiniteLength {
    fn from(space: Space) -> Self {
        space.rems().into()
    }
}

impl From<Space> for Length {
    fn from(space: Space) -> Self {
        space.rems().into()
    }
}

/// A step of the type scale: a size and its line height. gpui-kit's names; the sizes, in pixels
/// at the base, are those of a dense desktop interface (body text is the base, 14 px).
///
/// Weights are chosen where the text is used, with [`FontWeight`](gpui_kit::FontWeight). Named
/// uses, so they look the
/// same everywhere:
///
/// | Use | Step | Weight |
/// |---|---|---|
/// | Body text | `Md` | normal |
/// | Secondary text: who, when, where from | `Sm` | normal, muted colour |
/// | A label above a field, a column header | `Sm` | medium |
/// | A section title | `Md` | semibold |
/// | A panel or dialog title | `Lg` | semibold |
/// | A page title | `Xl` | semibold |
/// | Identifiers, shortcuts, code | `Mono` | normal |
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Typography {
    /// 11 px on 16: counts, the smallest captions.
    Xs,
    /// 12 px on 16: secondary text and labels.
    Sm,
    /// 14 px on 20: body text.
    Md,
    /// 16 px on 24: panel and dialog titles.
    Lg,
    /// 20 px on 28: page titles.
    Xl,
    /// 13 px on 20, in the monospace font: identifiers, shortcuts, code.
    Mono,
}

impl Typography {
    /// The font size.
    #[must_use]
    pub fn size(self) -> Rems {
        at_base(match self {
            Self::Xs => 11.,
            Self::Sm => 12.,
            Self::Md => 14.,
            Self::Lg => 16.,
            Self::Xl => 20.,
            Self::Mono => 13.,
        })
    }

    /// The line height.
    #[must_use]
    pub fn line_height(self) -> Rems {
        at_base(match self {
            Self::Xs | Self::Sm => 16.,
            Self::Md | Self::Mono => 20.,
            Self::Lg => 24.,
            Self::Xl => 28.,
        })
    }

    /// The height of `count` lines of this step: a text area, a diff.
    #[must_use]
    pub fn lines(self, count: u16) -> Rems {
        rems(self.line_height().0 * f32::from(count))
    }
}

/// Sets text in a step of the [`Typography`] scale.
pub trait TypographyExt: Styled + Sized {
    /// The size and line height of `step`, and for `Mono` the bundled monospace font
    /// ([`theme::MONO_FAMILY`]). Code and identifiers take [`code_font`](Self::code_font)
    /// instead, which follows the user's choice.
    #[must_use]
    fn typography(self, step: Typography) -> Self {
        let styled = self.text_size(step.size()).line_height(step.line_height());
        if step == Typography::Mono {
            styled.font_family(theme::MONO_FAMILY)
        } else {
            styled
        }
    }

    /// Code, an identifier, a shortcut: the [`Mono`](Typography::Mono) step in the code font the
    /// user chose ([`theme::code_font`]).
    #[must_use]
    fn code_font(self, cx: &App) -> Self {
        self.typography(Typography::Mono).font_family(theme::code_font(cx))
    }
}

impl<T: Styled> TypographyExt for T {}

/// The rounding of corners, in pixels at the base: the Islands theme's radii. A rounded thing
/// inside another keeps its corners concentric: inner radius ≈ outer radius minus the space
/// between them, rounded to the closest tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radius {
    /// 3 px: small things inside others: a tag, a key.
    Sm,
    /// 4 px: controls: buttons, inputs, menu entries.
    Md,
    /// 8 px: cards, popovers, menus.
    Lg,
    /// 10 px: islands, dialogs, sheets.
    Xl,
    /// Pills and circles only: avatars, counts.
    Full,
}

impl Radius {
    /// The radius in rems.
    #[must_use]
    pub fn rems(self) -> Rems {
        at_base(match self {
            Self::Sm => 3.,
            Self::Md => 4.,
            Self::Lg => 8.,
            Self::Xl => 10.,
            Self::Full => 9999.,
        })
    }

    /// The radius in pixels at the base font size, for gpui-kit's theme.
    #[must_use]
    pub fn pixels(self) -> Pixels {
        self.rems().to_pixels(base_font_size())
    }

    /// The radius in pixels at the window's rem, as [`Space`] scales: what `rounded` takes.
    #[must_use]
    pub fn get(self, cx: &App) -> Pixels {
        self.rems().to_pixels(cx.theme().font_size)
    }

    /// The radius of what fills a surface rounded so, inside its border of 1 px: at the
    /// surface's own radius, the surface would show between its border and what fills it.
    #[must_use]
    pub fn inside_border(self, cx: &App) -> Pixels {
        (self.get(cx) - px(1.)).max(Pixels::ZERO)
    }
}

/// The width of a region of the window, in pixels at the base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Width {
    /// A list beside the thing it opens: 420 px.
    ListPane,
    /// A dialog: 480 px.
    Dialog,
    /// A sheet over the side of the window: 560 px.
    Sheet,
    /// The navigation of a window: 240 px.
    Sidebar,
    /// A rail of places at the edge of the window, an icon over its name: 64 px.
    Rail,
    /// A dock of facts beside what it describes: 300 px.
    Dock,
    /// The most a conversation spreads: 760 px, about 80 characters a line. Wider lines are hard
    /// to read.
    Reading,
    /// The most a page of rows spreads (settings, a form), not read line by line: 1100 px.
    Page,
    /// The side panel of the window, the list beside the rail, until the user resizes it: 320 px.
    Side,
    /// The margin of what is open, beside its reading column: the items it links, the chosen
    /// one's facts: 400 px.
    Margin,
    /// A card shown on hover: what an item or a person is, at a glance: 360 px.
    HoverCard,
    /// The narrowest the widest-share field of a form's row gets (the others in proportion):
    /// 160 px. Narrower, the fields wrap.
    Field,
    /// The narrowest a row's title and its checks get before the facts after them give way (an
    /// item's comment count): 360 px.
    RowTitle,
    /// The narrowest a row's second line (why it is there, what the agent says) gets before what
    /// leads it gives way (its author's avatar): 200 px, so the side panel keeps it at its
    /// default width.
    RowSummary,
    /// The narrowest what the agent says on a row gets after where it is and why: 120 px.
    /// Narrower, it gives way whole rather than show a few words. The narrowest a chip is cut to
    /// beside a fold's "+N more", too.
    RowBrief,
    /// A plan's steps as a bar at a row's end ([`PlanBar`](crate::PlanBar)), narrower only when
    /// the row is: 160 px.
    PlanBar,
    /// The same on a card narrower than [`Width::WorkCard`]: 80 px, the texts before it matter more.
    PlanBarNarrow,
    /// The narrowest a card of a session's work gets before its bars are
    /// [`Width::PlanBarNarrow`]: 480 px.
    WorkCard,
}

impl Width {
    /// The width in rems.
    #[must_use]
    pub fn rems(self) -> Rems {
        at_base(match self {
            Self::ListPane => 420.,
            Self::Side => 320.,
            Self::Margin => 400.,
            Self::Dialog | Self::WorkCard => 480.,
            Self::Sheet => 560.,
            Self::Sidebar => 240.,
            Self::Rail => 64.,
            Self::Dock => 300.,
            Self::Reading => 760.,
            Self::Page => 1100.,
            Self::HoverCard | Self::RowTitle => 360.,
            Self::Field | Self::PlanBar => 160.,
            Self::PlanBarNarrow => 80.,
            Self::RowSummary => 200.,
            Self::RowBrief => 120.,
        })
    }
}

impl Width {
    /// `factor` of the width: a field's part of [`Width::Field`] by its share.
    #[must_use]
    pub fn times(self, factor: f32) -> Rems {
        rems(self.rems().0 * factor)
    }

    /// A side panel `pixels` wide, as the user dragged it, in rems: kept between the narrowest
    /// ([`Width::Sidebar`]) and widest ([`Width::Sheet`]) a side panel may be.
    #[must_use]
    pub fn side_from_pixels(pixels: Pixels, rem: Pixels) -> Rems {
        let width = f32::from(pixels) / f32::from(rem);
        rems(width.clamp(Self::Sidebar.rems().0, Self::Sheet.rems().0))
    }
}

impl From<Width> for DefiniteLength {
    fn from(width: Width) -> Self {
        width.rems().into()
    }
}

impl From<Width> for Length {
    fn from(width: Width) -> Self {
        width.rems().into()
    }
}

/// The size of a large dialog ([`LargeDialog`](crate::LargeDialog)) in a window of `window`:
/// 1200 by 960 px, always 40 px clear of the window's edges.
#[must_use]
pub fn large_dialog(window: Dimensions<Pixels>, rem: Pixels) -> Dimensions<Pixels> {
    let clear = at_base(40.).to_pixels(rem) * 2.;
    let within = |most: f32, side: Pixels| at_base(most).to_pixels(rem).min((side - clear).max(Pixels::ZERO));
    size(within(1200., window.width), within(960., window.height))
}

/// The size of a control. Its text, icon, padding and hit target change together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlSize {
    /// Toolbars, dense tables, controls inside other controls.
    Sm,
    /// Everywhere else, in the compact density.
    Md,
    /// Everywhere else, in the comfortable density.
    Lg,
}

impl From<ControlSize> for Size {
    fn from(size: ControlSize) -> Self {
        match size {
            ControlSize::Sm => Size::Small,
            ControlSize::Md => Size::Medium,
            ControlSize::Lg => Size::Large,
        }
    }
}

impl ControlSize {
    /// The height of a control: 24, 28 or 32 px at the base.
    #[must_use]
    pub fn height(self) -> Rems {
        at_base(match self {
            Self::Sm => 24.,
            Self::Md => 28.,
            Self::Lg => 32.,
        })
    }

    /// The space on each side of a control's content.
    #[must_use]
    pub fn padding_x(self) -> Space {
        match self {
            Self::Sm => Space::Sm,
            Self::Md => Space::Md,
            Self::Lg => Space::Lg,
        }
    }

    /// The text of a control: smaller in a small one, body text otherwise.
    #[must_use]
    pub fn typography(self) -> Typography {
        match self {
            Self::Sm => Typography::Sm,
            Self::Md | Self::Lg => Typography::Md,
        }
    }

    /// The space above a control's line of text, inside its height: where a text beside the
    /// control, in the same step, starts to sit on the control's line.
    #[must_use]
    pub fn text_inset(self) -> Rems {
        rems((self.height().0 - self.typography().line_height().0) / 2.)
    }

    /// gpui-kit's size for what a control draws inside it: its icon stays the same size from
    /// `Md` up, only the control grows.
    #[must_use]
    pub fn content(self) -> Size {
        match self {
            Self::Sm => Size::Small,
            Self::Md | Self::Lg => Size::Medium,
        }
    }

    /// The size of an avatar: gpui-kit's one step down (16, 24 or 48 px), since its avatars are
    /// drawn for a roomier interface. Only its named sizes draw initials well.
    #[must_use]
    pub fn avatar(self) -> Size {
        match self {
            Self::Sm => Size::XSmall,
            Self::Md => Size::Small,
            Self::Lg => Size::Medium,
        }
    }
}

/// How tightly the interface is packed. It picks the controls' default [`ControlSize`] and the
/// height of rows, in one place.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Density {
    /// The default: as much on screen as stays readable, like an IDE.
    #[default]
    Compact,
    /// More room around everything.
    Comfortable,
}

impl Global for Density {}

/// The rows of lists, by how many lines of text they hold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    /// A title only: a menu entry, a setting.
    OneLine,
    /// A title and a line under it: an item in a list.
    TwoLines,
}

impl Row {
    /// The height of a toolbar holding controls of `size`: the control and a margin of
    /// [`Space::Xs`] above and below.
    #[must_use]
    pub fn toolbar(self, size: ControlSize) -> Rems {
        rems(size.height().0 + 2. * Space::Xs.rems().0)
    }
}

impl Density {
    /// The size controls are drawn at unless told otherwise.
    #[must_use]
    pub fn size(self) -> ControlSize {
        match self {
            Self::Compact => ControlSize::Md,
            Self::Comfortable => ControlSize::Lg,
        }
    }

    /// The height of a `row`. Rows of a list are all the same height, so virtual lists draw only
    /// what is visible.
    #[must_use]
    pub fn row_height(self, row: Row) -> Rems {
        at_base(match (self, row) {
            (Self::Compact, Row::OneLine) => 28.,
            (Self::Compact, Row::TwoLines) => 44.,
            (Self::Comfortable, Row::OneLine) => 32.,
            (Self::Comfortable, Row::TwoLines) => 52.,
        })
    }

    /// The height of `count` rows of `row`: a list that scrolls past it.
    #[must_use]
    pub fn rows_height(self, row: Row, count: u16) -> Rems {
        rems(self.row_height(row).0 * f32::from(count))
    }
}

/// The density in use.
pub trait ActiveDensity {
    /// The density set with [`set_density`], compact until then.
    fn density(&self) -> Density;
}

impl ActiveDensity for App {
    fn density(&self) -> Density {
        self.try_global::<Density>().copied().unwrap_or_default()
    }
}

/// Changes the density and redraws every window.
pub fn set_density(density: Density, cx: &mut App) {
    cx.set_global(density);
    cx.refresh_windows();
}

/// What a colour says, the same on an icon, a word or a mark: a theme role, never a literal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tone {
    /// The text's colour.
    #[default]
    Default,
    /// Says less: beside secondary text.
    Muted,
    /// The accent.
    Primary,
    /// Something done or passing.
    Success,
    /// Something to watch.
    Warning,
    /// Something wrong.
    Danger,
    /// Something to know.
    Info,
    /// Something finished: merged, done; the colour of a merged change's icon.
    Done,
}

impl Tone {
    /// Its colour in the current theme.
    #[must_use]
    pub fn color(self, cx: &App) -> gpui_kit::Hsla {
        let theme = cx.theme();
        match self {
            Self::Default => theme.foreground,
            Self::Muted => theme.muted_foreground,
            Self::Primary => theme.primary,
            Self::Success => theme.success,
            Self::Warning => theme.warning,
            Self::Danger => theme.danger,
            Self::Info => theme.info,
            Self::Done => theme.magenta,
        }
    }

    /// Its colour for a word: as [`color`](Self::color), but the accent is the theme's text accent
    /// (the link's), as the fill's does not read as small text, least of all on a chosen row.
    #[must_use]
    pub fn text_color(self, cx: &App) -> gpui_kit::Hsla {
        match self {
            Self::Primary => cx.theme().link,
            tone => tone.color(cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_is_gpui_kits_scale_at_the_base() {
        let pixels: Vec<f32> = [
            Space::Xxs,
            Space::Xs,
            Space::Sm,
            Space::Md,
            Space::Lg,
            Space::Xl,
            Space::Xxl,
        ]
        .map(|space| f32::from(space.rems().to_pixels(base_font_size())))
        .to_vec();
        assert_eq!(pixels, [2., 4., 8., 12., 16., 24., 32.]);
    }

    #[test]
    fn a_large_dialog_is_clear_of_the_windows_edges() {
        let in_window = |width: f32, height: f32| large_dialog(size(px(width), px(height)), base_font_size());
        assert_eq!(in_window(2560., 1408.), size(px(1200.), px(960.)));
        assert_eq!(in_window(1280., 1000.), size(px(1200.), px(920.)));
        assert_eq!(in_window(848., 480.), size(px(768.), px(400.)));
    }

    #[test]
    fn body_text_is_the_base_size() {
        assert_eq!(Typography::Md.size().to_pixels(base_font_size()), base_font_size());
    }

    #[test]
    fn every_line_is_taller_than_its_text() {
        for step in [
            Typography::Xs,
            Typography::Sm,
            Typography::Md,
            Typography::Lg,
            Typography::Xl,
            Typography::Mono,
        ] {
            assert!(step.line_height().0 > step.size().0, "{step:?}");
        }
    }

    #[test]
    fn comfortable_rows_are_taller() {
        for row in [Row::OneLine, Row::TwoLines] {
            assert!(Density::Comfortable.row_height(row).0 > Density::Compact.row_height(row).0);
        }
    }
}
