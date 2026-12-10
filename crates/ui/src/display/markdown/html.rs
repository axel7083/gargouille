//! The safe subset of HTML a forge's text holds (Dependabot's release notes and commits, an
//! issue template's lists), written as the Markdown it means, so [`Markdown`](super::Markdown)
//! draws it without ever reading HTML itself.
//!
//! Lists (`ul`, `ol`, `li`), paragraphs (`p`, `br`), headings (`h1`–`h6`), quotes
//! (`blockquote`), code (`code`, `pre`), emphasis (`b`, `strong`, `i`, `em`) and links (`a href`,
//! on the web only) become their Markdown; comments are dropped, as a forge hides them. Any other
//! tag (`img`, `script`, `style`, a `div`, an event attribute with it) stays the text it is
//! written as, and nothing is fetched or run.

use markdown::mdast::Node;

use super::opens;

/// `source` with its HTML in the subset written as Markdown; the rest as it was. Only HTML the
/// Markdown parser reads as HTML (a block at the top of the text, a tag in a paragraph) is
/// rewritten: in code, it stays code.
pub(super) fn to_markdown(source: &str) -> String {
    let options = markdown::ParseOptions::gfm();
    // markdown 1.0.0 panics on some inputs (wooorm/markdown-rs#275): such a text stays as it is.
    let Ok(Ok(root)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(source, &options)))
    else {
        return source.to_owned();
    };
    let mut regions = Vec::new();
    for child in root.children().into_iter().flatten() {
        if let Node::Html(_) = child {
            push_region(child, source, true, &mut regions);
        } else {
            inline_html(child, source, &mut regions);
        }
    }
    if regions.is_empty() {
        return source.to_owned();
    }
    regions.sort_by_key(|(start, ..)| *start);
    let mut writer = Writer {
        line_start: true,
        ..Writer::default()
    };
    let mut end = 0;
    for (start, stop, block) in regions {
        if start < end {
            continue;
        }
        writer.markdown(&source[end..start]);
        writer.html(&source[start..stop], block);
        end = stop;
    }
    writer.markdown(&source[end..]);
    writer.finish()
}

/// Pushes `node`'s span in `source`, and whether it is a block of HTML (its text is HTML's) or a
/// tag in a paragraph (the text around it is Markdown).
fn push_region(node: &Node, source: &str, block: bool, regions: &mut Vec<(usize, usize, bool)>) {
    if let Some(position) = node.position()
        && source.get(position.start.offset..position.end.offset).is_some()
    {
        regions.push((position.start.offset, position.end.offset, block));
    }
}

/// The tags in the paragraphs and headings under `node`. HTML blocks deeper than the top (in a
/// Markdown list or quote) stay as they are: their source holds the container's markers.
fn inline_html(node: &Node, source: &str, regions: &mut Vec<(usize, usize, bool)>) {
    match node {
        Node::Html(_) => push_region(node, source, false, regions),
        Node::Code(_) | Node::InlineCode(_) | Node::Math(_) | Node::InlineMath(_) => {}
        _ => {
            for child in node.children().into_iter().flatten() {
                if matches!(child, Node::Html(_)) && !phrasing(node) {
                    continue;
                }
                inline_html(child, source, regions);
            }
        }
    }
}

/// Whether `node` holds a line of text, where HTML is a tag among the Markdown.
fn phrasing(node: &Node) -> bool {
    matches!(
        node,
        Node::Paragraph(_)
            | Node::Heading(_)
            | Node::Emphasis(_)
            | Node::Strong(_)
            | Node::Delete(_)
            | Node::Link(_)
            | Node::LinkReference(_)
            | Node::TableCell(_)
    )
}

/// What a line is in: each adds its marker to the lines it holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Container {
    /// `> `.
    Quote,
    /// A list item: its lines are indented by its marker's width.
    Item(usize),
}

/// A tag, read from HTML.
#[derive(Debug, PartialEq, Eq)]
struct Tag<'a> {
    name: String,
    closing: bool,
    attributes: &'a str,
    /// The tag as written.
    raw: &'a str,
}

/// Markdown written from HTML and the Markdown around it.
#[derive(Debug, Default)]
struct Writer {
    out: String,
    containers: Vec<Container>,
    /// The open lists: the next number of an ordered one (`None` for bullets), and how many
    /// containers were open outside it.
    lists: Vec<(Option<u64>, usize)>,
    /// The open links: the address of one written as a link, `None` for one that opens nothing.
    links: Vec<Option<String>>,
    /// The text of an open `code`, written when it closes.
    code: Option<String>,
    /// The text of an open `pre`, written when it closes.
    pre: Option<String>,
    /// No text on the current line yet, past its containers' markers.
    line_start: bool,
    /// Where the text of the current line starts in `out`.
    line_text: usize,
    /// How many line ends since the last text: 2 is a blank line.
    breaks: usize,
    /// Whitespace read and not written yet: one space, if text follows on the line.
    space: bool,
}

impl Writer {
    /// Markdown as it is, between tags.
    fn markdown(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(buffer) = self.pre.as_mut().or(self.code.as_mut()) {
            buffer.push_str(text);
            return;
        }
        self.flush_space();
        self.out.push_str(text);
        let trailing = text.trim_end_matches([' ', '\t']);
        self.breaks = trailing.len() - trailing.trim_end_matches('\n').len();
        self.line_start = text.ends_with('\n');
        self.line_text = self.out.len();
    }

    /// HTML: a block's (`block`), whose text is HTML's, or a tag in a paragraph.
    fn html(&mut self, html: &str, block: bool) {
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            self.text(&rest[..at], block);
            rest = &rest[at..];
            if let Some(comment) = rest.strip_prefix("<!--") {
                rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            if let Some(tag) = tag(rest) {
                rest = &rest[tag.raw.len()..];
                self.tag(&tag);
            } else {
                self.text("<", block);
                rest = &rest[1..];
            }
        }
        self.text(rest, block);
    }

    /// Text in HTML: whitespace is one space, and what Markdown would read as its own is escaped.
    /// Text in a paragraph (`!block`) is Markdown already.
    fn text(&mut self, text: &str, block: bool) {
        if !block {
            self.markdown(text);
            return;
        }
        if let Some(pre) = self.pre.as_mut() {
            pre.push_str(text);
            return;
        }
        if let Some(code) = self.code.as_mut() {
            code.push_str(text);
            return;
        }
        for character in text.chars() {
            if character.is_whitespace() {
                self.space = !self.line_start;
                continue;
            }
            self.flush_space();
            let line = &self.out[self.line_text..];
            let escape = matches!(
                character,
                '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '!' | '|' | '~'
            ) || (line.is_empty() && matches!(character, '#' | '-' | '+' | '='))
                || (matches!(character, '.' | ')')
                    && !line.is_empty()
                    && line.bytes().all(|byte| byte.is_ascii_digit()));
            if escape {
                self.out.push('\\');
            }
            self.out.push(character);
            self.line_start = false;
            self.breaks = 0;
        }
    }

    /// Writes the space read before text, unless the line has none yet.
    fn flush_space(&mut self) {
        if std::mem::take(&mut self.space) && !self.line_start {
            self.out.push(' ');
        }
    }

    /// Writes `marker` (emphasis, a link's bracket) where text starts.
    fn open_marker(&mut self, marker: &str) {
        self.flush_space();
        self.out.push_str(marker);
        self.line_start = false;
        self.breaks = 0;
    }

    /// Writes `marker` where text ends: the space read before it goes after it.
    fn close_marker(&mut self, marker: &str) {
        self.out.push_str(marker);
        self.line_start = false;
        self.breaks = 0;
    }

    /// The markers of the containers, at the start of each line.
    fn prefix(&self) -> String {
        self.containers
            .iter()
            .map(|container| match container {
                Container::Quote => "> ".to_owned(),
                Container::Item(width) => " ".repeat(*width),
            })
            .collect()
    }

    fn newline(&mut self) {
        self.out.push('\n');
        self.out.push_str(&self.prefix());
        self.line_start = true;
        self.line_text = self.out.len();
        self.breaks += 1;
        self.space = false;
    }

    /// Ends the line, if it has text.
    fn end_line(&mut self) {
        if !self.line_start {
            self.newline();
        }
    }

    /// Starts a block: after a blank line, unless it is the first thing written.
    fn block(&mut self) {
        if self.out.is_empty() {
            return;
        }
        self.end_line();
        while self.breaks < 2 {
            self.newline();
        }
    }

    /// The containers changed: a line with no text yet gets their markers.
    fn repaint(&mut self) {
        if self.line_start {
            let start = self.out.rfind('\n').map_or(0, |at| at + 1);
            self.out.truncate(start);
            self.out.push_str(&self.prefix());
            self.line_text = self.out.len();
        }
    }

    fn tag(&mut self, tag: &Tag<'_>) {
        let name = tag.name.as_str();
        // In `pre`, only its end counts: its text is code.
        if self.pre.is_some() {
            if name == "pre" && tag.closing {
                self.close_pre();
            }
            return;
        }
        if self.code.is_some() && name != "code" {
            return;
        }
        match (name, tag.closing) {
            ("p", _) | ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => self.block(),
            ("br", _) => {
                if !self.line_start {
                    self.out.push_str("  ");
                    self.newline();
                    self.breaks = 1;
                }
            }
            ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                self.block();
                let level = usize::from(name.as_bytes()[1] - b'0');
                self.open_marker(&format!("{} ", "#".repeat(level)));
                self.line_start = true;
            }
            ("ul" | "ol", false) => {
                if matches!(self.containers.last(), Some(Container::Item(_))) {
                    self.end_line();
                } else {
                    self.block();
                }
                let start = (name == "ol").then(|| {
                    attribute(tag.attributes, "start")
                        .and_then(|start| start.parse().ok())
                        .unwrap_or(1)
                });
                self.lists.push((start, self.containers.len()));
            }
            ("ul" | "ol", true) => {
                self.close_item();
                self.lists.pop();
                if self.lists.is_empty() {
                    self.block();
                } else {
                    self.end_line();
                }
            }
            ("li", false) => {
                self.close_item();
                self.end_line();
                let marker = match self.lists.last_mut() {
                    Some((Some(number), _)) => {
                        let marker = format!("{number}. ");
                        *number += 1;
                        marker
                    }
                    _ => "- ".to_owned(),
                };
                self.out.push_str(&marker);
                self.containers.push(Container::Item(marker.len()));
                self.line_start = true;
                self.line_text = self.out.len();
                self.breaks = 0;
            }
            ("li", true) => self.close_item(),
            ("blockquote", false) => {
                self.block();
                self.containers.push(Container::Quote);
                self.repaint();
            }
            ("blockquote", true) => {
                self.close_item();
                if let Some(at) = self
                    .containers
                    .iter()
                    .rposition(|container| *container == Container::Quote)
                {
                    self.containers.truncate(at);
                }
                self.end_line();
                self.repaint();
                self.breaks = 1;
                self.block();
            }
            _ => self.inline_tag(tag),
        }
    }

    /// A tag inside a line: emphasis, a link, code; any other shows as it is written.
    fn inline_tag(&mut self, tag: &Tag<'_>) {
        match (tag.name.as_str(), tag.closing) {
            ("b" | "strong", _) if tag.closing => self.close_marker("**"),
            ("b" | "strong", _) => self.open_marker("**"),
            ("i" | "em", _) if tag.closing => self.close_marker("*"),
            ("i" | "em", _) => self.open_marker("*"),
            ("a", false) => {
                let href = attribute(tag.attributes, "href").filter(|href| {
                    self.links.iter().all(Option::is_none)
                        && opens(&decode(href))
                        && !href.contains(['<', '>', '\\', '\n', '\r'])
                });
                if href.is_some() {
                    self.open_marker("[");
                }
                self.links.push(href.map(str::to_owned));
            }
            ("a", true) => {
                if let Some(Some(href)) = self.links.pop() {
                    self.close_marker(&format!("](<{href}>)"));
                }
            }
            ("code", false) => self.code = Some(String::new()),
            ("code", true) => self.close_code(),
            ("pre", false) => {
                self.block();
                self.pre = Some(String::new());
            }
            // Anything else shows as it is written.
            _ => self.text(tag.raw, true),
        }
    }

    /// Ends the item open in the innermost list, if any.
    fn close_item(&mut self) {
        let outside = self.lists.last().map_or(0, |(_, outside)| *outside);
        if self.containers.len() > outside
            && let Some(Container::Item(_)) = self.containers.last()
        {
            self.containers.pop();
            self.repaint();
        }
    }

    fn close_code(&mut self) {
        let Some(code) = self.code.take() else { return };
        let code = decode(&code).split_whitespace().collect::<Vec<_>>().join(" ");
        if code.is_empty() {
            return;
        }
        let fence = "`".repeat(longest_run(&code, '`') + 1);
        let pad = if code.starts_with('`') || code.ends_with('`') {
            " "
        } else {
            ""
        };
        self.open_marker(&format!("{fence}{pad}{code}{pad}{fence}"));
    }

    fn close_pre(&mut self) {
        let Some(pre) = self.pre.take() else { return };
        let pre = decode(&pre);
        let pre = pre.strip_prefix('\n').unwrap_or(&pre).trim_end();
        let fence = "`".repeat(longest_run(pre, '`').max(2) + 1);
        self.close_marker(&fence);
        for line in pre.lines() {
            self.newline();
            self.out.push_str(line);
        }
        self.newline();
        self.close_marker(&fence);
        self.block();
    }

    fn finish(mut self) -> String {
        self.close_pre();
        self.close_code();
        while let Some(link) = self.links.pop() {
            if let Some(href) = link {
                self.close_marker(&format!("](<{href}>)"));
            }
        }
        self.out
    }
}

/// The longest run of `character` in `text`.
fn longest_run(text: &str, character: char) -> usize {
    text.split(|other| other != character).map(str::len).max().unwrap_or(0)
}

/// The tag `html` starts with (`<name …>`, `</name>`), or `None` when its `<` starts no tag.
fn tag(html: &str) -> Option<Tag<'_>> {
    let rest = html.strip_prefix('<')?;
    let (closing, rest) = rest.strip_prefix('/').map_or((false, rest), |rest| (true, rest));
    let name_len = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
    if name_len == 0 || !rest.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    let after = &rest[name_len..];
    if !after.starts_with(['>', '/', ' ', '\t', '\n', '\r']) {
        return None;
    }
    // The tag ends at the first `>` outside a quoted value.
    let mut quote = None;
    let end = after.char_indices().find_map(|(at, character)| {
        match (quote, character) {
            (None, '"' | '\'') => quote = Some(character),
            (Some(open), _) if open == character => quote = None,
            (None, '>') => return Some(at),
            _ => {}
        }
        None
    })?;
    let consumed = html.len() - after.len() + end + 1;
    Some(Tag {
        name: rest[..name_len].to_ascii_lowercase(),
        closing,
        attributes: after[..end].trim_end_matches('/'),
        raw: &html[..consumed],
    })
}

/// The value of `name` in a tag's `attributes`, quoted or not.
fn attribute<'a>(attributes: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attributes;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return None;
        }
        let key_len = rest
            .find(|character: char| character.is_whitespace() || character == '=')
            .unwrap_or(rest.len());
        let key = &rest[..key_len];
        rest = rest[key_len..].trim_start();
        let value = if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let (value, next) = if let Some(quote @ ('"' | '\'')) = after.chars().next() {
                let inner = &after[1..];
                let end = inner.find(quote).unwrap_or(inner.len());
                (&inner[..end], inner.get(end + 1..).unwrap_or(""))
            } else {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (&after[..end], &after[end..])
            };
            rest = next;
            Some(value)
        } else {
            None
        };
        if key.eq_ignore_ascii_case(name) {
            return value;
        }
    }
}

/// `text` with HTML's character references read: the named ones Markdown's text holds most, and
/// the numbered ones.
fn decode(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        decoded.push_str(&rest[..at]);
        rest = &rest[at..];
        let reference = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let name = &rest[1..end];
            let character = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => name.strip_prefix('#').and_then(|number| {
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => number.parse().ok(),
                    };
                    code.and_then(char::from_u32).filter(|character| *character != '\0')
                }),
            };
            character.map(|character| (character, end))
        });
        if let Some((character, end)) = reference {
            decoded.push(character);
            rest = &rest[end + 1..];
        } else {
            decoded.push('&');
            rest = &rest[1..];
        }
    }
    decoded.push_str(rest);
    decoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_links_to_code_is_a_markdown_list() {
        let html = "<ul>\n<li><a href=\"https://example.com/c/1\"><code>fc33b4b</code></a> Update README</li>\n<li>More in <a href=\"https://example.com/compare\">compare view</a></li>\n</ul>\n";
        assert_eq!(
            to_markdown(html),
            "- [`fc33b4b`](<https://example.com/c/1>) Update README\n- More in [compare view](<https://example.com/compare>)\n\n\n"
        );
    }

    #[test]
    fn paragraphs_quotes_headings_and_emphasis() {
        let html = "<p><em>Sourced from <a href=\"https://example.com/r\">releases</a>.</em></p>\n<blockquote>\n<h2>Fix</h2>\n<p>A <b>bold</b> move.</p>\n</blockquote>\n";
        assert_eq!(
            to_markdown(html),
            "*Sourced from [releases](<https://example.com/r>).*\n\n> ## Fix\n> \n> A **bold** move.\n> \n\n\n"
        );
    }

    #[test]
    fn an_ordered_list_counts_from_its_start() {
        assert_eq!(
            to_markdown("<ol start=\"3\"><li>a</li><li>b</li></ol>"),
            "3. a\n4. b\n\n"
        );
    }

    #[test]
    fn nested_lists_indent() {
        assert_eq!(
            to_markdown("<ul><li>a<ul><li>b</li></ul></li><li>c</li></ul>"),
            "- a\n  - b\n- c\n\n"
        );
    }

    #[test]
    fn text_in_html_stays_text() {
        assert_eq!(
            to_markdown("<p># not a heading, *not emphasis*, ![no image](https://example.com/p.gif)</p>"),
            "\\# not a heading, \\*not emphasis\\*, \\!\\[no image\\](https://example.com/p.gif)\n\n"
        );
        assert_eq!(to_markdown("<p>1. not a list</p>"), "1\\. not a list\n\n");
    }

    #[test]
    fn code_and_pre_keep_their_text() {
        assert_eq!(
            to_markdown("<p><code>a &lt;b&gt; `c`</code></p>"),
            "`` a <b> `c` ``\n\n"
        );
        assert_eq!(
            to_markdown("<pre><code>fn main() {\n    &lt;x&gt;\n}\n</code></pre>"),
            "```\nfn main() {\n    <x>\n}\n```\n\n"
        );
    }

    #[test]
    fn a_link_off_the_web_and_other_tags_stay_text() {
        assert_eq!(
            to_markdown("<p><a href=\"javascript:alert(1)\">x</a> <img src=x onerror=alert(1)></p>"),
            "x \\<img src=x onerror=alert(1)\\>\n\n"
        );
        assert_eq!(
            to_markdown("<div><script>alert(1)</script></div>"),
            "\\<div\\>\\<script\\>alert(1)\\</script\\>\\</div\\>"
        );
    }

    #[test]
    fn a_comment_is_dropped() {
        assert_eq!(to_markdown("<p>a<!-- hidden --> b</p>"), "a b\n\n");
    }

    #[test]
    fn tags_in_a_paragraph_around_markdown() {
        assert_eq!(
            to_markdown("Say <b>hi</b> to <a href=\"https://example.com\">*us*</a><br>now"),
            "Say **hi** to [*us*](<https://example.com>)  \nnow"
        );
    }

    #[test]
    fn html_in_code_and_plain_markdown_are_untouched() {
        for source in ["`<b>x</b>`", "```\n<p>x</p>\n```\n", "# Title\n\n- a *b*\n"] {
            assert_eq!(to_markdown(source), source);
        }
    }

    #[test]
    fn decode_reads_references() {
        assert_eq!(decode("a &amp; b &#60; &#x3e; &unknown; &"), "a & b < > &unknown; &");
    }

    #[test]
    fn a_tag_and_its_attributes() {
        let read = tag("<a title='x > y' href=\"https://e.com\">z").expect("a tag");
        assert_eq!(read.name, "a");
        assert_eq!(attribute(read.attributes, "href"), Some("https://e.com"));
        assert_eq!(attribute(read.attributes, "title"), Some("x > y"));
        assert!(tag("< b>").is_none());
        assert!(tag("<https://e.com>").is_none());
        assert!(tag("<br />").is_some_and(|tag| tag.name == "br"));
    }
}
