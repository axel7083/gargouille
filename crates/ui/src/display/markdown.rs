use std::ops::Range;
use std::sync::Arc;

use gargouille_model::ItemKey;
use gpui_kit::StyleRefinement;
use gpui_kit::base::markdown_ast::Node;
use gpui_kit::base::{
    InlineElement, InlineRenderContext, MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
};
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::text::{TextView, TextViewStyle};
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

mod html;
mod image;

pub use image::{ImageLoad, ImageLoader};

use crate::ItemChip;
use crate::live;
use crate::tokens::{Space, Typography};

/// Text written in Markdown: a description, a comment, what an agent says. The items it names
/// (`#12`, `acme/widget!7`, `KEY-3`, a link to a pull request) show as they are now, as
/// [`ItemChip`]s; code, and links the author named, stay as written.
///
/// Every Markdown of the app is one, so a reference reads the same in a conversation and in a
/// description.
///
/// The text is untrusted: anyone can write a forge's description or comment, and an agent
/// repeats what it reads. So nothing in it reaches out or runs:
/// - a link opens only if it is `http` or `https`; any other (`javascript:`, `file:`, `data:`,
///   an app's own scheme) shows as its text, not clickable;
/// - an image is never fetched by it: with a loader from its owner ([`Markdown::images`]), an
///   image on the web (`![alt](url)`, an `<img src>`) draws through it, its alt text muted while it
///   loads or when it fails; without one, its alt text shows, as a link to it when it is `http(s)`;
/// - `<details>` and its `<summary>` fold their Markdown as a forge does;
/// - a safe subset of HTML (lists, paragraphs and line breaks, headings, quotes, code, emphasis,
///   links and images on the web, tables) draws as the Markdown it means, Dependabot's release
///   notes and commits among them; any other HTML (scripts, styles, event attributes) shows as
///   the text it is written as;
/// - headings are no bigger than a section title, so `# !!!` doesn't shout over the page.
#[derive(Debug, IntoElement)]
pub struct Markdown {
    style: StyleRefinement,
    id: ElementId,
    text: SharedString,
    home: Option<ItemKey>,
    images: Option<Images>,
    /// How many `<details>` it is folded in: past [`MAX_DETAILS`], they stay text.
    depth: u8,
}

/// How deep `<details>` fold in one another before the deeper ones show as text: an untrusted
/// text nesting hundreds would cost a parse per level and a deep stack.
const MAX_DETAILS: u8 = 4;

impl Markdown {
    /// `text`, in Markdown.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            text: text.into(),
            home: None,
            images: None,
            depth: 0,
        }
    }

    /// The first line `source` says, as plain text: the first paragraph or heading with words,
    /// its first line, without its Markdown (a link's text without its URL, code without its
    /// backticks), HTML (comments, tags, pictures) and code blocks skipped. What a folded
    /// [`Comment`](crate::Comment) shows of a bot's body.
    #[must_use]
    pub fn excerpt(source: &str) -> SharedString {
        let options = markdown::ParseOptions::gfm();
        let Ok(Ok(root)) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(source, &options)))
        else {
            return first_line(source);
        };
        first_line(&first_words(&root).unwrap_or_default())
    }

    /// The item the text is about, which bare references are read against: `#12` in a comment
    /// of `acme/widget` is `acme/widget#12`.
    #[must_use]
    pub fn home(mut self, home: ItemKey) -> Self {
        self.home = Some(home);
        self
    }

    /// Draws its images through `loader`, which fetches them and opens one clicked: a paragraph
    /// of images alone as a block, each as wide as it is or as its `width` and `height` say,
    /// never wider than the column; one among words at most a line tall; each keeps its aspect,
    /// and is named by its alt text. Without a loader, an image is its alt text.
    #[must_use]
    pub fn images(mut self, loader: Arc<dyn ImageLoader>) -> Self {
        self.images = Some(Images(loader));
        self
    }
}

/// The loader a [`Markdown`] draws its images through.
#[derive(Clone)]
struct Images(Arc<dyn ImageLoader>);

impl std::fmt::Debug for Images {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Images")
    }
}

impl RenderOnce for Markdown {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let home = self.home;
        let images = self.images.map(|images| images.0);
        // Cut and marked once per text, home, resolver revision and whether images draw: not on
        // every frame.
        let key = (
            self.text.clone(),
            home.clone(),
            live::references_revision(cx),
            images.is_some(),
        );
        let cache = window.use_keyed_state((self.id.clone(), "marked"), cx, |_, _| None::<Marked>);
        let cached = cache
            .read(cx)
            .as_ref()
            .filter(|marked| marked.key == key)
            .map(|marked| marked.pieces.clone());
        let pieces = cached.unwrap_or_else(|| {
            let parts = if self.depth < MAX_DETAILS {
                split_details(&self.text)
            } else {
                vec![Part::Text(self.text.to_string())]
            };
            let pieces: Vec<Piece> = parts
                .into_iter()
                .map(|part| match part {
                    Part::Text(text) => Piece::Text(mark_references(
                        &html::to_markdown(&text),
                        |text| live::find_references(text, home.as_ref(), cx),
                        images.is_some(),
                    )),
                    Part::Details { summary, open, body } => Piece::Details {
                        summary: summary.into(),
                        open,
                        body: body.into(),
                    },
                })
                .collect();
            cache.update(cx, |cache, _| {
                *cache = Some(Marked {
                    key,
                    pieces: pieces.clone(),
                });
            });
            pieces
        });
        let id = self.id.clone();
        let text = |at: ElementId, marked: SharedString| {
            let view = TextView::markdown(at, marked)
                // Raw HTML shows as its text. Before the plugin: the extensions hold the plugins.
                .markdown_extensions(MarkdownExtensions::default().raw_html(false))
                .plugin(ItemReferences(id.to_string().into()));
            // A paragraph of images alone is a block of them; an image among words is inline;
            // without a loader, any image reaching the view (none should) is its words.
            let view = match &images {
                Some(loader) => view.plugin(image::BlockImages {
                    id: id.to_string().into(),
                    loader: loader.clone(),
                }),
                None => view,
            };
            view.plugin(image::Images {
                id: id.to_string().into(),
                loader: images.clone(),
            })
            // Headings no bigger than a section title: `# !!!` doesn't shout over the page.
            .style(TextViewStyle::default().heading_font_size(heading_size))
            // Anything not on the web shows as its text, with no link colour, and opens nothing.
            .link(|link, _| opens(&link.url).then(|| link.clone()))
        };
        let single = pieces.len() == 1;
        let children = pieces.into_iter().enumerate().map(|(index, piece)| match piece {
            // One piece keeps the id it always had.
            Piece::Text(marked) if single => text((self.id.clone(), "text").into(), marked).into_any_element(),
            Piece::Text(marked) => text(
                ElementId::NamedInteger(format!("{}-text", self.id).into(), index as u64),
                marked,
            )
            .into_any_element(),
            // A `<details>`: a disclosure, closed unless written `open`; its body is Markdown
            // under the same rules (and may fold more).
            Piece::Details { summary, open, body } => {
                let at = ElementId::NamedInteger(format!("{}-details", self.id).into(), index as u64);
                let mut body = Markdown::new((at.clone(), "body"), body);
                body.depth = self.depth + 1;
                let body = match &home {
                    Some(home) => body.home(home.clone()),
                    None => body,
                };
                let body = match &images {
                    Some(loader) => body.images(loader.clone()),
                    None => body,
                };
                crate::Collapsible::new(at, summary)
                    .open(open)
                    .content(body)
                    .into_any_element()
            }
        });
        (div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Document)
            .when(!single, |text| text.flex().flex_col().gap(Space::Sm))
            .children(children))
        .refine_style(&style)
    }
}

impl Styled for Markdown {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A part of a text: Markdown, or a `<details>` block with its summary and body.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    /// Markdown, drawn as such.
    Text(String),
    /// `<details><summary>summary</summary>body</details>`: a disclosure, its body Markdown.
    Details { summary: String, open: bool, body: String },
}

/// A `<details>` block opened and not closed yet.
struct Opened {
    /// Where its opening tag starts.
    start: usize,
    /// Where its body starts: after the HTML block holding the tag.
    body: usize,
    /// What followed the summary in that block.
    prefix: String,
    summary: String,
    open: bool,
    /// How many `<details>` are open, this one included.
    depth: usize,
}

/// Where in `html` the `</details>` closing the outer one of `depth` open ones starts, or how
/// many stay open after it.
fn closing(html: &str, mut depth: usize) -> Result<usize, usize> {
    let lower = html.to_ascii_lowercase();
    let mut at = 0;
    while let Some(found) = lower[at..].find("details") {
        let name = at + found;
        at = name + "details".len();
        if lower[..name].ends_with("</") {
            depth -= 1;
            if depth == 0 {
                return Ok(name - 2);
            }
        } else if lower[..name].ends_with('<') && lower[at..].starts_with(['>', ' ', '\t', '\n', '\r']) {
            depth += 1;
        }
    }
    Err(depth)
}

/// The first line with words of `text`, trimmed.
fn first_line(text: &str) -> SharedString {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .to_owned()
        .into()
}

/// The words of the first paragraph or heading under `node` that has some.
fn first_words(node: &Node) -> Option<String> {
    match node {
        Node::Paragraph(_) | Node::Heading(_) => {
            let mut words = String::new();
            inline_words(node, &mut words);
            (!words.trim().is_empty()).then_some(words)
        }
        // What is not prose: no words of a line.
        Node::Html(_) | Node::Code(_) | Node::Table(_) | Node::Math(_) | Node::Definition(_) => None,
        _ => node.children()?.iter().find_map(first_words),
    }
}

/// The words of the inline `node`, added to `words`: text, code and a link's text; no HTML or
/// picture.
fn inline_words(node: &Node, words: &mut String) {
    match node {
        Node::Text(text) => words.push_str(&text.value),
        Node::InlineCode(code) => words.push_str(&code.value),
        Node::Break(_) => words.push('\n'),
        Node::Html(_) | Node::Image(_) | Node::ImageReference(_) | Node::FootnoteReference(_) => {}
        _ => {
            for child in node.children().map_or(&[][..], Vec::as_slice) {
                inline_words(child, words);
            }
        }
    }
}

/// `source` cut around its top-level `<details>` blocks, the only HTML drawn as what it means
/// (a forge's issue templates fold logs in them); any other HTML stays text.
fn split_details(source: &str) -> Vec<Part> {
    let options = markdown::ParseOptions::gfm();
    let Ok(Ok(root)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(source, &options)))
    else {
        return vec![Part::Text(source.to_owned())];
    };
    let children = root.children().map_or(&[][..], Vec::as_slice);
    let mut parts = Vec::new();
    let mut end = 0;
    let mut opened: Option<Opened> = None;
    // Text between folds that draws nothing (whitespace, a `<br>`) is no part, and no gap.
    let push_text = |parts: &mut Vec<Part>, text: &str| {
        if !html::draws_nothing(text) {
            parts.push(Part::Text(text.to_owned()));
        }
    };
    for child in children {
        let Node::Html(_) = child else { continue };
        let Some((start, stop)) = child
            .position()
            .map(|position| (position.start.offset, position.end.offset))
            .filter(|(start, stop)| source.get(*start..*stop).is_some())
        else {
            continue;
        };
        // One HTML block may hold several folds, one after another (Dependabot writes its
        // release notes and its commits without a blank line between them): read it to its end.
        let mut at = start;
        while at < stop {
            let block = &source[at..stop];
            match opened.take() {
                None => {
                    // The block's first fold starts it; a later one may follow other HTML.
                    let found = if at == start {
                        opening(block).map(|opening| (0, opening))
                    } else {
                        next_opening(block)
                    };
                    let Some((offset, (open, summary, rest))) = found else {
                        break;
                    };
                    let tag = at + offset;
                    match closing(rest, 1) {
                        Ok(close) => {
                            push_text(&mut parts, &source[end..tag]);
                            parts.push(Part::Details {
                                summary,
                                open,
                                body: rest[..close].trim_start().to_owned(),
                            });
                            end = stop - (rest.len() - close - "</details>".len());
                            at = end;
                        }
                        Err(depth) => {
                            opened = Some(Opened {
                                start: tag,
                                body: stop,
                                prefix: rest.trim_start().to_owned(),
                                summary,
                                open,
                                depth,
                            });
                            break;
                        }
                    }
                }
                Some(mut details) => match closing(block, details.depth) {
                    Ok(close) => {
                        push_text(&mut parts, &source[end..details.start]);
                        let body = format!("{}{}{}", details.prefix, &source[details.body..at], &block[..close]);
                        parts.push(Part::Details {
                            summary: details.summary,
                            open: details.open,
                            body: body.trim_start().to_owned(),
                        });
                        end = at + close + "</details>".len();
                        at = end;
                    }
                    Err(depth) => {
                        details.depth = depth;
                        opened = Some(details);
                        break;
                    }
                },
            }
        }
    }
    // Never closed: its body runs to the end, as a browser shows it.
    if let Some(details) = opened {
        push_text(&mut parts, &source[end..details.start]);
        let body = format!("{}{}", details.prefix, &source[details.body..]);
        parts.push(Part::Details {
            summary: details.summary,
            open: details.open,
            body: body.trim_start().to_owned(),
        });
        end = source.len();
    }
    push_text(&mut parts, &source[end..]);
    if parts.is_empty() {
        parts.push(Part::Text(String::new()));
    }
    parts
}

/// An HTML block opening `<details>`: whether it is `open`, its summary (as plain text, or
/// "Details"), and what follows the summary.
fn opening(block: &str) -> Option<(bool, String, &str)> {
    let trimmed = block.trim_start();
    let lower = trimmed.get(..8)?.to_ascii_lowercase();
    if lower != "<details" {
        return None;
    }
    let after_name = &trimmed[8..];
    if !after_name.starts_with(['>', ' ', '\t', '\n', '\r']) {
        return None;
    }
    let tag_end = after_name.find('>')?;
    let open = after_name[..tag_end]
        .split_ascii_whitespace()
        .any(|attribute| attribute.eq_ignore_ascii_case("open") || attribute.to_ascii_lowercase().starts_with("open="));
    let rest = after_name[tag_end + 1..].trim_start();
    if rest.get(..8).is_some_and(|name| name.eq_ignore_ascii_case("<summary"))
        && let (Some(start), Some(stop)) = (rest.find('>'), find_ascii(rest, "</summary>"))
        && start < stop
    {
        let summary = strip_tags(&rest[start + 1..stop]);
        let summary = if summary.trim().is_empty() {
            "Details".to_owned()
        } else {
            summary.trim().to_owned()
        };
        return Some((open, summary, &rest[stop + "</summary>".len()..]));
    }
    Some((open, "Details".to_owned(), rest))
}

/// The first `<details>` opening in `html`, past its start: where, and what [`opening`] reads.
fn next_opening(html: &str) -> Option<(usize, (bool, String, &str))> {
    let mut from = 0;
    while let Some(found) = find_ascii(&html[from..], "<details") {
        let at = from + found;
        if let Some(opening) = opening(&html[at..]) {
            return Some((at, opening));
        }
        from = at + 1;
    }
    None
}

/// Where `needle` (ASCII) is in `haystack`, in any case.
fn find_ascii(haystack: &str, needle: &str) -> Option<usize> {
    haystack
        .as_bytes()
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

/// `html`'s text, its tags dropped.
fn strip_tags(html: &str) -> String {
    let mut text = String::with_capacity(html.len());
    let mut in_tag = false;
    for character in html.chars() {
        match character {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => text.push(character),
            _ => {}
        }
    }
    text
}

/// A text cut by [`split_details`] and marked by [`mark_references`], and what it was made from.
struct Marked {
    key: (SharedString, Option<ItemKey>, u64, bool),
    pieces: Vec<Piece>,
}

/// A part of a [`Markdown`], ready to draw.
#[derive(Clone)]
enum Piece {
    /// Marked Markdown.
    Text(SharedString),
    /// A `<details>` block.
    Details {
        summary: SharedString,
        open: bool,
        body: SharedString,
    },
}

/// The scheme of the links [`mark_references`] makes: never a destination an author writes.
const SCHEME: &str = "gargouille-item:";

/// What [`mark_references`] puts in place of a part of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Rewrite {
    /// A reference: a link to the item, drawn as its chip.
    Item(ItemKey),
    /// An image, never fetched: its alt text, a link to it if it may open and `linked`.
    Image { alt: String, url: String, linked: bool },
}

/// `source` with every item it names in its text made a link to [`SCHEME`] and the item's key,
/// and every image made its alt text, unless `images` draw: then an image on the web, not in a
/// link, stays, and one alone on a line of a paragraph becomes a paragraph of its own, a block.
/// Code, raw HTML and links the author wrote keep their text; a bare link to an item (an
/// autolink) becomes the item.
fn mark_references(source: &str, find: impl Fn(&str) -> Vec<(Range<usize>, ItemKey)>, images: bool) -> SharedString {
    // Read as the view reads it (no raw HTML): what this skips, the view must not draw either.
    let options = view_options();
    // markdown 1.0.0 panics on some inputs (wooorm/markdown-rs#275): such a text shows as text.
    let Ok(Ok(root)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(source, &options)))
    else {
        return escape(source).into();
    };
    let mut found = Vec::new();
    collect(&root, source, &find, true, &mut found);
    if found.is_empty() {
        return SharedString::new(source);
    }
    found.sort_by_key(|(range, _)| range.start);
    let mut marked = String::with_capacity(source.len() + found.len() * 64);
    let mut end = 0;
    for (range, rewrite) in found {
        if range.start < end {
            continue;
        }
        marked.push_str(&source[end..range.start]);
        match rewrite {
            Rewrite::Item(key) => {
                unbang(&mut marked);
                marked.push('[');
                marked.push_str(&source[range.clone()]);
                marked.push_str("](<");
                marked.push_str(SCHEME);
                marked.push_str(&key.to_string());
                marked.push_str(">)");
            }
            Rewrite::Image { linked: true, url, .. } if images && opens(&url) => {
                end = shown_image(source, range, end, &mut marked);
                continue;
            }
            Rewrite::Image { alt, url, linked } => {
                let text = if alt.trim().is_empty() {
                    url.as_str()
                } else {
                    alt.as_str()
                };
                // A destination in angle brackets holds anything but those and line ends.
                let fits = !url.contains(['<', '>', '\\', '\n', '\r']);
                if linked && opens(&url) && fits {
                    unbang(&mut marked);
                    marked.push('[');
                    marked.push_str(&escape(text));
                    marked.push_str("](<");
                    marked.push_str(&url);
                    marked.push_str(">)");
                } else {
                    marked.push_str(&escape(text));
                }
            }
        }
        end = range.end;
    }
    marked.push_str(&source[end..]);
    marked.into()
}

/// Writes the image at `range` of `source` as it is, after `marked` (which holds `source` to
/// its start, from `end`); alone on its line in a paragraph, with a blank line around it, the
/// markers of its line (`> `, an item's indent) kept, so it is a paragraph of its own. Where the
/// source goes on from.
fn shown_image(source: &str, range: Range<usize>, end: usize, marked: &mut String) -> usize {
    let line_start = source[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = source[range.end..].find('\n').map_or(source.len(), |at| range.end + at);
    let prefix = &source[line_start..range.start];
    let markers = |line: &str| line.chars().all(|character| matches!(character, '>' | ' ' | '\t'));
    // A line ending in a backslash breaks there: alone, the image needs no break.
    let rest = &source[range.end..line_end];
    let alone = line_start >= end && markers(prefix) && matches!(rest.trim(), "" | "\\");
    marked.push_str(&source[range.clone()]);
    if !alone {
        return range.end;
    }
    let has_words = |line: &str| !markers(line);
    let before = line_start > 0 && has_words(source[..line_start - 1].rsplit('\n').next().unwrap_or_default());
    let after = line_end < source.len() && has_words(source[line_end + 1..].split('\n').next().unwrap_or_default());
    let blank = prefix.trim_end();
    if before {
        let at = marked.len() - (range.end - line_start);
        marked.insert_str(at, &format!("{blank}\n"));
    }
    if after {
        marked.push('\n');
        marked.push_str(blank);
        return line_end;
    }
    range.end
}

/// `text` with every ASCII punctuation escaped: Markdown reads it as the text it is.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len() * 2);
    for character in text.chars() {
        if character.is_ascii_punctuation() {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// The references and images in `node`, as byte ranges of `source`; `linkable` when an image
/// there may become a link (not inside one).
fn collect(
    node: &Node,
    source: &str,
    find: &impl Fn(&str) -> Vec<(Range<usize>, ItemKey)>,
    linkable: bool,
    found: &mut Vec<(Range<usize>, Rewrite)>,
) {
    let span = node
        .position()
        .map(|position| position.start.offset..position.end.offset)
        .filter(|span| source.get(span.clone()).is_some());
    match node {
        Node::Text(_) if linkable => {
            let Some(span) = span else { return };
            found.extend(
                find(&source[span.clone()])
                    .into_iter()
                    // An escaped marker (`\#12`) is not a reference.
                    .filter(|(range, _)| !escaped(source, span.start + range.start))
                    .map(|(range, key)| (span.start + range.start..span.start + range.end, Rewrite::Item(key))),
            );
        }
        Node::Link(link) => {
            // An autolink, `<https://…>` or a bare URL, is the item it points to; a link the
            // author named keeps their words (an image in them shows as its alt text).
            let Some(span) = span else { return };
            let written = source.get(span.clone()).unwrap_or_default();
            if written.trim_start_matches('<').trim_end_matches('>') == link.url
                && let [(range, key)] = find(&link.url).as_slice()
                && *range == (0..link.url.len())
            {
                found.push((span, Rewrite::Item(key.clone())));
                return;
            }
            for child in &link.children {
                collect(child, source, find, false, found);
            }
        }
        Node::LinkReference(link) => {
            for child in &link.children {
                collect(child, source, find, false, found);
            }
        }
        Node::Image(image) => {
            if let Some(span) = span {
                let (alt, url) = (image.alt.clone(), image.url.clone());
                found.push((
                    span,
                    Rewrite::Image {
                        alt,
                        url,
                        linked: linkable,
                    },
                ));
            }
        }
        Node::ImageReference(image) => {
            if let Some(span) = span {
                let alt = image.alt.clone();
                found.push((
                    span,
                    Rewrite::Image {
                        alt,
                        url: String::new(),
                        linked: false,
                    },
                ));
            }
        }
        Node::Code(_)
        | Node::InlineCode(_)
        | Node::Html(_)
        | Node::Definition(_)
        | Node::InlineMath(_)
        | Node::Math(_)
        | Node::Text(_) => {}
        _ => {
            for child in node.children().into_iter().flatten() {
                collect(child, source, find, linkable, found);
            }
        }
    }
}

/// Whether a link to `url` may open: only on the web (`http`, `https`), whatever its case.
fn opens(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")) else {
        return false;
    };
    // A host, and nothing a browser would read differently from what shows.
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !host.is_empty()
        && !url
            .chars()
            .any(|character| character.is_whitespace() || character.is_control())
}

/// How the view parses a text: GFM without raw HTML.
fn view_options() -> markdown::ParseOptions {
    let mut options = markdown::ParseOptions::gfm();
    options.constructs.html_flow = false;
    options.constructs.html_text = false;
    options
}

/// Escapes a `!` ending `marked`, so that the link written after it isn't read as an image.
fn unbang(marked: &mut String) {
    if marked.ends_with('!') && !escaped(marked, marked.len() - 1) {
        marked.pop();
        marked.push_str("\\!");
    }
}

/// A heading's size: the first two levels a panel title's, the others the body's.
fn heading_size(level: u8, body: gpui_kit::Pixels) -> gpui_kit::Pixels {
    if level <= 2 {
        body * (Typography::Lg.size().0 / Typography::Md.size().0)
    } else {
        body
    }
}

/// The item a link [`mark_references`] made points to.
fn key_of(url: &str) -> Option<ItemKey> {
    url.strip_prefix(SCHEME)?.parse().ok()
}

/// Whether the character at `at` is escaped: an odd run of backslashes before it (`\\#12` is a
/// backslash, then `#12`).
fn escaped(source: &str, at: usize) -> bool {
    let run = source[..at].bytes().rev().take_while(|&byte| byte == b'\\').count();
    run % 2 == 1
}

/// Draws the links [`mark_references`] made as [`ItemChip`]s.
/// Its chips' ids start with the [`Markdown`]'s own, so two texts naming one item do not share
/// a chip's state.
struct ItemReferences(SharedString);

/// The name of the nodes [`ItemReferences`] makes.
const NODE: &str = "item";

impl MarkdownPlugin for ItemReferences {
    fn name(&self) -> &str {
        NODE
    }

    fn parse(&self, node: &Node, _cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let Node::Link(link) = node else { return None };
        let key = key_of(&link.url)?;
        let written: String = link
            .children
            .iter()
            .filter_map(|child| match child {
                Node::Text(text) => Some(text.value.as_str()),
                _ => None,
            })
            .collect();
        Some(MarkdownNode::new(NODE, key).text(written.clone()).markdown(written))
    }

    fn render_inline(
        &self,
        node: &MarkdownNode,
        context: &InlineRenderContext,
        window: &mut Window,
        _cx: &mut App,
    ) -> Option<InlineElement> {
        let key = node.data::<ItemKey>()?.clone();
        let id = SharedString::from(format!("{}/{key}@{:?}", self.0, node.source_range()));
        let (font_size, line_height) = (context.font_size(), context.line_height());
        // The chip is a line tall with its text centred, as TextView sets a line: its baseline is
        // the line's.
        let space = window
            .text_system()
            .shape_line(" ".into(), font_size, &[context.text_style().to_run(1)], None);
        let baseline = (line_height - space.ascent - space.descent) / 2. + space.ascent;
        Some(
            InlineElement::new(ItemChip::new(id, key, node.as_text().to_owned()).line(font_size, line_height))
                .with_baseline(baseline),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_excerpt_is_the_first_line_of_words_without_markdown_or_html() {
        // Real bodies of bots' comments (podman-desktop#20504).
        assert_eq!(
            Markdown::excerpt(include_str!("../stories/data/podman-desktop-20504-coderabbit.md")),
            "No actionable comments were generated in the recent review."
        );
        assert_eq!(
            Markdown::excerpt(include_str!("../stories/data/podman-desktop-20504-codecov.md")),
            "Codecov Report"
        );
        assert_eq!(
            Markdown::excerpt("```\nlog\n```\n\nSee [the guide](https://example.org) and `cargo test`.\nMore."),
            "See the guide and cargo test."
        );
        assert_eq!(Markdown::excerpt("<!-- only a comment -->"), "");
    }

    fn key(text: &str) -> ItemKey {
        text.parse().unwrap()
    }

    /// Finds `#12` and the URL of change 7, as a source would.
    fn find(text: &str) -> Vec<(Range<usize>, ItemKey)> {
        let mut found = Vec::new();
        if let Some(start) = text.find("#12") {
            found.push((start..start + 3, key("github:github.com/acme/widget#12")));
        }
        let url = "https://github.com/acme/widget/pull/7";
        if let Some(start) = text.find(url) {
            found.push((start..start + url.len(), key("github:github.com/acme/widget!7")));
        }
        found
    }

    #[test]
    fn a_reference_in_the_text_becomes_the_item() {
        assert_eq!(
            mark_references("Fixed by #12, *really*.", find, false).as_ref(),
            "Fixed by [#12](<gargouille-item:github:github.com/acme/widget#12>), *really*."
        );
    }

    #[test]
    fn a_reference_in_emphasis_or_a_list_too() {
        assert_eq!(
            mark_references("- **see #12**", find, false).as_ref(),
            "- **see [#12](<gargouille-item:github:github.com/acme/widget#12>)**"
        );
    }

    #[test]
    fn code_links_and_escapes_keep_their_text() {
        for text in ["`#12`", "```\n#12\n```", "[the fix #12](https://example.com)", "\\#12"] {
            assert_eq!(mark_references(text, find, false).as_ref(), text, "{text}");
        }
        // Raw HTML is text, as the view draws it: a reference in it is one.
        assert!(mark_references("<div>\n#12\n</div>", find, false).contains("gargouille-item:"));
    }

    #[test]
    fn an_even_run_of_backslashes_does_not_escape() {
        assert!(escaped("\\#12", 1));
        assert!(!escaped("\\\\#12", 2));
        assert!(escaped("\\\\\\#12", 3));
        assert!(!escaped("#12", 0));
    }

    #[test]
    fn a_bare_link_to_an_item_becomes_the_item() {
        for text in [
            "https://github.com/acme/widget/pull/7",
            "<https://github.com/acme/widget/pull/7>",
        ] {
            assert_eq!(
                mark_references(&format!("See {text}."), find, false).as_ref(),
                format!("See [{text}](<gargouille-item:github:github.com/acme/widget!7>).")
            );
        }
    }

    #[test]
    fn a_named_link_to_an_item_keeps_its_words() {
        let text = "[the fix](https://github.com/acme/widget/pull/7)";
        assert_eq!(mark_references(text, find, false).as_ref(), text);
    }

    #[test]
    fn only_a_link_to_the_web_opens() {
        for url in ["https://example.com", "http://example.com/a?b", "HTTPS://EXAMPLE.COM"] {
            assert!(opens(url), "{url}");
        }
        for url in [
            "javascript:alert(1)",
            "JavaScript:alert(1)",
            "data:text/html;base64,PHNjcmlwdD4=",
            "file:///etc/passwd",
            "vscode://open?file=x",
            "gargouille-item:github:github.com/acme/widget#12",
            "//example.com",
            "example.com",
            "",
        ] {
            assert!(!opens(url), "{url}");
        }
    }

    #[test]
    fn an_image_is_its_alt_text_a_link_to_it_on_the_web() {
        assert_eq!(
            mark_references("![the logo](https://example.com/logo.png)", find, false).as_ref(),
            "[the logo](<https://example.com/logo.png>)"
        );
        assert_eq!(
            mark_references("![](https://example.com/logo.png)", find, false).as_ref(),
            "[https\\:\\/\\/example\\.com\\/logo\\.png](<https://example.com/logo.png>)",
            "without alt text, its address"
        );
        assert_eq!(
            mark_references("![x](data:image/svg+xml;base64,PHN2Zz4=)", find, false).as_ref(),
            "x",
            "not on the web: only its text"
        );
        assert_eq!(
            mark_references("![*bold* [link](javascript:x)](https://e.com/a.png)", find, false).as_ref(),
            "[bold link](<https://e.com/a.png>)",
            "its alt text is text: no emphasis, no link"
        );
    }

    #[test]
    fn with_a_loader_an_image_on_the_web_stays_an_image() {
        let shown = |text: &str| mark_references(text, find, true).to_string();
        for text in [
            "![the logo](https://example.com/logo.png)",
            "![](<https://example.com/logo.png> \"=300x\")",
            "Before ![a badge](https://ci.example/b.svg) after #12 too",
        ] {
            assert_eq!(drawn_images(&shown(text)), 1, "{text}");
        }
        assert_eq!(
            shown("![x](data:image/svg+xml;base64,PHN2Zz4=)"),
            "x",
            "not on the web: only its text"
        );
        assert_eq!(
            shown("[![build](https://ci.example/badge.svg)](https://ci.example)"),
            "[build](https://ci.example)",
            "in a link: its alt text, the link stays"
        );
        assert_eq!(drawn_images(&shown("!![t](https://e.com/p.gif)")), 1, "one, not two");
    }

    #[test]
    fn with_a_loader_an_image_alone_on_its_line_is_a_paragraph_of_its_own() {
        let shown = |text: &str| mark_references(text, find, true).to_string();
        assert_eq!(
            shown("Before:\n![shot](https://e.com/a.png)\nAfter"),
            "Before:\n\n![shot](https://e.com/a.png)\n\nAfter"
        );
        assert_eq!(
            shown("Before:  \n![shot](https://e.com/a.png)\\\nAfter"),
            "Before:  \n\n![shot](https://e.com/a.png)\n\nAfter",
            "line breaks around it"
        );
        assert_eq!(
            shown("> Before\n> ![shot](https://e.com/a.png)\n> After"),
            "> Before\n>\n> ![shot](https://e.com/a.png)\n>\n> After",
            "in a quote"
        );
        assert_eq!(
            shown("- Before\n  ![shot](https://e.com/a.png)\n- Next"),
            "- Before\n\n  ![shot](https://e.com/a.png)\n\n- Next",
            "in a list item"
        );
        for text in [
            "![shot](https://e.com/a.png)",
            "Before\n\n![shot](https://e.com/a.png)\n\nAfter",
            "Before ![shot](https://e.com/a.png)\nAfter",
            "Before\n![shot](https://e.com/a.png) after",
        ] {
            assert_eq!(shown(text), text, "already alone, or among words");
        }
        // Each image of the text, alone in its paragraph.
        let root = markdown::to_mdast(
            &shown("> Before\n> ![shot](https://e.com/a.png)\n> After"),
            &view_options(),
        )
        .expect("Markdown");
        let Some(Node::Blockquote(quote)) = root.children().and_then(|children| children.first()) else {
            panic!("{root:?}")
        };
        assert_eq!(quote.children.len(), 3, "{quote:?}");
        assert!(matches!(
            quote.children[1].children().map(Vec::as_slice),
            Some([Node::Image(_)])
        ));
    }

    #[test]
    fn an_image_in_a_link_is_its_alt_text_the_link_stays() {
        assert_eq!(
            mark_references(
                "[![build](https://ci.example/badge.svg)](https://ci.example)",
                find,
                false
            )
            .as_ref(),
            "[build](https://ci.example)"
        );
        assert_eq!(
            mark_references(
                "[![build][badge]][ci]\n\n[badge]: https://ci.example/b.svg\n[ci]: https://ci.example",
                find,
                false
            )
            .as_ref(),
            "[build][ci]\n\n[badge]: https://ci.example/b.svg\n[ci]: https://ci.example"
        );
    }

    #[test]
    fn html_and_hostile_text_stay_text() {
        for text in [
            "<img src=x onerror=alert(1)>",
            "<script>alert(1)</script>",
            "[click](javascript:alert(1))",
            "<javascript:alert(1)>",
        ] {
            assert_eq!(
                mark_references(text, find, false).as_ref(),
                text,
                "left to the view, which shows it as text"
            );
        }
    }

    #[test]
    fn details_is_a_disclosure_of_markdown() {
        let source = "Before\n\n<details><summary>click to <b>expand</b></summary>\n\n```json\n{}\n```\n\n- a\n- b\n\n</details>\n\nAfter\n";
        assert_eq!(
            split_details(source),
            vec![
                Part::Text("Before\n\n".into()),
                Part::Details {
                    summary: "click to expand".into(),
                    open: false,
                    body: "```json\n{}\n```\n\n- a\n- b\n\n".into(),
                },
                Part::Text("\n\nAfter\n".into()),
            ]
        );
    }

    #[test]
    fn details_open_unclosed_or_without_summary() {
        // `open` is kept; without `</details>` the body runs to the end.
        assert_eq!(
            split_details("<details open>\n<summary>Logs</summary>\n\ntext"),
            vec![Part::Details {
                summary: "Logs".into(),
                open: true,
                body: "text".into(),
            }]
        );
        // Without a summary it is "Details", as a browser says.
        assert_eq!(
            split_details("<details>\n\nbody\n\n</details>"),
            vec![Part::Details {
                summary: "Details".into(),
                open: false,
                body: "body\n\n".into(),
            }]
        );
        // All in one HTML block.
        assert_eq!(
            split_details("<details><summary>S</summary>inside</details>"),
            vec![Part::Details {
                summary: "S".into(),
                open: false,
                body: "inside".into(),
            }]
        );
    }

    #[test]
    fn a_short_or_multibyte_block_after_details_does_not_panic() {
        assert_eq!(split_details("<details>é").len(), 1);
        assert_eq!(split_details("<details>\n<summé>").len(), 1);
    }

    #[test]
    fn other_html_and_details_in_code_stay_text() {
        let source = "<div>x</div>\n\n`<details>`\n\n```\n<details>\n```\n";
        assert_eq!(split_details(source), vec![Part::Text(source.into())]);
    }

    /// The images a view reading `text` would draw: GFM without raw HTML, as `TextView` reads it.
    fn drawn_images(text: &str) -> usize {
        fn count(node: &Node) -> usize {
            let own = usize::from(matches!(node, Node::Image(_) | Node::ImageReference(_)));
            own + node.children().map_or(0, |children| children.iter().map(count).sum())
        }
        let mut options = markdown::ParseOptions::gfm();
        options.constructs.html_flow = false;
        options.constructs.html_text = false;
        count(&markdown::to_mdast(text, &options).expect("Markdown"))
    }

    #[test]
    fn a_bang_before_an_image_or_a_reference_draws_no_image() {
        let marked = mark_references("!![tracker](https://attacker.example/pixel.gif) and !#12", find, false);
        assert_eq!(drawn_images(&marked), 0, "{marked}");
    }

    #[test]
    fn an_image_inside_html_draws_no_image() {
        for source in [
            "<div>\n![tracker](https://attacker.example/pixel.gif)\n</div>",
            "<a title=\"![t](https://attacker.example/p.gif)\">x</a>",
            "<span>![t](data:image/svg+xml;base64,PHN2Zy8+)</span>",
        ] {
            let marked = mark_references(source, find, false);
            assert_eq!(drawn_images(&marked), 0, "{source} became {marked}");
        }
    }

    #[test]
    fn nested_details_close_on_their_own_close() {
        let source = "<details><summary>Outer</summary>\n\n<details><summary>Inner</summary>\n\nx\n\n</details>\n\ntail\n\n</details>\n\nafter";
        let parts = split_details(source);
        assert_eq!(parts.len(), 2, "{parts:?}");
        let Part::Details { summary, body, .. } = &parts[0] else {
            panic!("{parts:?}")
        };
        assert_eq!(summary, "Outer");
        assert!(body.contains("tail") && body.contains("Inner"), "{body}");
        assert_eq!(parts[1], Part::Text("\n\nafter".into()));
    }

    /// The body of a Dependabot pull request: two folds in one HTML block, their bodies HTML
    /// (podman-desktop/extension-podman-quadlet#2017).
    const DEPENDABOT: &str = include_str!("../stories/data/dependabot-quadlet-2017.md");

    #[test]
    fn dependabot_folds_its_release_notes_and_its_commits() {
        let parts = split_details(DEPENDABOT);
        let [Part::Text(intro), first, second] = parts.as_slice() else {
            panic!("{parts:#?}")
        };
        assert!(intro.starts_with("Bumps [ssh2-sftp-client]"), "{intro}");
        let Part::Details {
            summary, open: false, ..
        } = first
        else {
            panic!("{first:?}")
        };
        assert_eq!(summary, "Release notes");
        let Part::Details {
            summary,
            open: false,
            body,
        } = second
        else {
            panic!("{second:?}")
        };
        assert_eq!(summary, "Commits");
        let commits = html::to_markdown(body);
        let items: Vec<&str> = commits.lines().filter(|line| line.starts_with("- ")).collect();
        assert_eq!(items.len(), 11, "{commits}");
        assert_eq!(
            items[0],
            "- [`fc33b4b`](<https://github.com/theophilusx/ssh2-sftp-client/commit/fc33b4b07fc312157ca166176c9584970a106537>) Update README. Bump version and remove v12 change details"
        );
    }

    /// The text a view reading `markdown` shows: its words and its code.
    fn shown(markdown: &str) -> String {
        fn words(node: &Node, out: &mut String) {
            match node {
                Node::Text(text) => out.push_str(&text.value),
                Node::InlineCode(code) => out.push_str(&code.value),
                Node::Code(code) => out.push_str(&code.value),
                _ => {}
            }
            for child in node.children().into_iter().flatten() {
                words(child, out);
            }
            out.push(' ');
        }
        let mut out = String::new();
        words(
            &markdown::to_mdast(markdown, &view_options()).expect("Markdown"),
            &mut out,
        );
        out
    }

    #[test]
    fn dependabot_shows_no_tag() {
        let mut texts = Vec::new();
        for part in split_details(DEPENDABOT) {
            match part {
                Part::Text(text) => texts.push(text),
                Part::Details { summary, body, .. } => {
                    texts.push(summary);
                    texts.push(body);
                }
            }
        }
        for text in texts {
            let shown = shown(&html::to_markdown(&text));
            for tag in [
                "<p",
                "<em",
                "<a ",
                "</a",
                "<code",
                "<ul",
                "<li",
                "<blockquote",
                "<h2",
                "<br",
                "<details",
                "<summary",
            ] {
                assert!(!shown.contains(tag), "{tag} shows in {shown}");
            }
        }
    }

    #[test]
    fn only_a_web_address_with_a_host_opens() {
        for url in [
            "http:/etc/passwd",
            "http:javascript:alert(1)",
            "https://",
            "https:///x",
            "https://a b",
            "https://a\u{7}b",
        ] {
            assert!(!opens(url), "{url:?} opens");
        }
        for url in ["https://example.com", "HTTP://example.com/a?b#c"] {
            assert!(opens(url), "{url:?} doesn't open");
        }
    }

    #[test]
    fn an_image_address_ending_in_a_backslash_is_no_link() {
        // An address ending in a backslash (`a\\` escapes it): `<…\>` would escape the `>`.
        let marked = mark_references("![x](https://example.com/a\\\\)", find, false);
        assert!(!marked.contains("\\>"), "{marked}");
    }

    #[test]
    fn a_heading_is_no_bigger_than_a_panel_title() {
        let body = gpui_kit::Pixels::from(14.0_f32);
        assert_eq!(heading_size(1, body), gpui_kit::Pixels::from(16.0_f32));
        assert_eq!(heading_size(2, body), gpui_kit::Pixels::from(16.0_f32));
        assert_eq!(heading_size(3, body), body);
    }

    #[test]
    fn an_image_that_reaches_the_view_is_its_words() {
        let words = |text: &str| {
            let root = markdown::to_mdast(text, &view_options()).expect("Markdown");
            let paragraph = &root.children().expect("children")[0];
            image::image_words(&paragraph.children().expect("children")[0])
        };
        assert_eq!(words("![a cat](https://example.com/c.png)").as_deref(), Some("a cat"));
        assert_eq!(
            words("![](https://example.com/c.png)").as_deref(),
            Some("https://example.com/c.png")
        );
        assert_eq!(words("text"), None);
    }

    #[test]
    fn the_plugin_reads_the_key_back() {
        let marked = mark_references("#12", find, false);
        let root = markdown::to_mdast(&marked, &markdown::ParseOptions::gfm()).unwrap();
        let Node::Link(link) = &root.children().unwrap()[0].children().unwrap()[0] else {
            panic!("not a link: {root:?}")
        };
        assert_eq!(key_of(&link.url), Some(key("github:github.com/acme/widget#12")));
        assert_eq!(key_of("https://github.com/acme/widget/pull/7"), None);
    }
}
