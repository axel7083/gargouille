/// How a source's items are shown: its name, its mark, its colour. Each source crate gives its
/// own, so nothing that draws items knows a source by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SourceIdentity {
    /// Its id, as in item keys and `sources.toml`: `github`.
    pub id: &'static str,
    /// Its name, as the brand writes it: `GitHub` (not translated).
    pub name: &'static str,
    /// Its mark: an SVG drawn in [`SourceIdentity::color_light`] or
    /// [`SourceIdentity::color_dark`] (its own colours are ignored).
    pub mark: &'static [u8],
    /// The mark's colour on a light background, as `0xRRGGBB`.
    pub color_light: u32,
    /// The mark's colour on a dark background, as `0xRRGGBB`.
    pub color_dark: u32,
    /// The reactions its comments take, in its own order; none where it has none.
    pub reactions: &'static [Reaction],
}

/// A reaction a source lets people give a comment: its emoji, the source's name of it, and
/// what it is called.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reaction {
    /// The source's name of it, as its API gives reactions: `+1`, `thumbsup`.
    pub key: &'static str,
    /// The emoji drawn: `👍`.
    pub emoji: &'static str,
    /// What it is called, for assistive technology: `Thumbs up`.
    pub name: &'static str,
}

impl Reaction {
    /// The reaction `key` of a source, drawn as `emoji` and called `name`.
    #[must_use]
    pub const fn new(key: &'static str, emoji: &'static str, name: &'static str) -> Self {
        Self { key, emoji, name }
    }
}
