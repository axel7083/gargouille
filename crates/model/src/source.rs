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
}
