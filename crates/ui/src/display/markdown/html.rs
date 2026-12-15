//! The safe subset of HTML a forge's text holds (Dependabot's release notes and commits, an
//! issue template's lists), written as the Markdown it means, so [`Markdown`](super::Markdown)
//! draws it without ever reading HTML itself.
//!
//! Lists (`ul`, `ol`, `li`), paragraphs (`p`, `br`), headings (`h1`–`h6`), quotes
//! (`blockquote`), rules (`hr`), code (`code`, `pre`), emphasis (`b`, `strong`, `i`, `em`), links
//! (`a href`, on the web only), images (`img src`, on the web only, its `alt`, its `width` and
//! `height` as hints in its title; a `picture` is its `img`, its `source`s left out) and tables
//! (`table`, `thead`, `tbody`, `tfoot`, `tr`, `th`, `td`) become their Markdown; comments are
//! dropped, as a forge hides them. A table becomes a pipe table, its first row the head, each cell
//! one line of inline Markdown; one Markdown cannot draw (a cell spanning others, a table in a
//! table, a caption, text outside the cells) stays text. Any other tag (`script`, `style`, a
//! `div`, an image off the web, an event attribute with it) stays the text it is written as, and
//! nothing is fetched or run here.

use markdown::mdast::Node;

use super::image::{Hint, Hints};
use super::{escape, opens};

/// How deep quotes and lists nest before deeper ones show as text: each level indents every
/// line under it, so an untrusted text nesting thousands would grow with each line it has.
const MAX_NESTING: usize = 8;

/// How much bigger than its source the Markdown written may be before the source is kept as it
/// is: a backstop to [`MAX_NESTING`].
const MAX_GROWTH: usize = 8;

/// The biggest number a list item may start with: a marker has at most nine digits.
const MAX_NUMBER: u32 = 999_999_999;

/// `source` with its HTML in the subset written as Markdown; the rest as it was. Only HTML the
/// Markdown parser reads as HTML (a block at the top of the text, a tag in a paragraph, a heading
/// or a table cell) is rewritten: in code, it stays code.
pub(super) fn to_markdown(source: &str) -> String {
    let options = markdown::ParseOptions::gfm();
    // markdown 1.0.0 panics on some inputs (wooorm/markdown-rs#275): such a text stays as it is.
    let Ok(Ok(root)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(source, &options)))
    else {
        return source.to_owned();
    };
    let children = root.children().map_or(&[][..], Vec::as_slice);
    let mut regions = Vec::new();
    for child in children {
        if let Node::Html(_) = child {
            push_region(child, source, Mode::Block, usize::MAX, &mut regions);
        } else {
            line_html(child, source, None, &mut regions);
        }
    }
    if regions.is_empty() {
        return source.to_owned();
    }
    regions.sort_by_key(|region| region.start);
    let limit = source.len().saturating_mul(MAX_GROWTH).saturating_add(1024);
    let mut writer = Writer {
        line_start: true,
        tables: drawn_tables(children, source),
        limit,
        ..Writer::default()
    };
    let mut end = 0;
    // The end of the paragraph (heading, cell) whose tags are being rewritten: what they left
    // open (code, a link) ends there, as a browser ends it with its block.
    let mut line_end: Option<usize> = None;
    for region in regions {
        if region.start < end {
            continue;
        }
        if let Some(until) = line_end.take_if(|until| *until <= region.start) {
            writer.markdown(&source[end..until.max(end)]);
            end = until.max(end);
            writer.end_block();
        }
        writer.markdown(&source[end..region.start]);
        writer.html(&source[region.start..region.stop], region.mode, region.start);
        end = region.stop;
        match region.mode {
            Mode::Block => writer.end_block(),
            Mode::Line { .. } => line_end = Some(region.block_end),
        }
        if writer.out.len() > limit || writer.too_big {
            return source.to_owned();
        }
    }
    if let Some(until) = line_end {
        writer.markdown(&source[end..until.max(end)]);
        end = until.max(end);
        writer.end_block();
    }
    writer.markdown(&source[end..]);
    match writer.finish() {
        Some(out) if out.len() <= limit => out,
        _ => source.to_owned(),
    }
}

/// Whether `text` draws nothing: only whitespace, comments and line breaks.
pub(super) fn draws_nothing(text: &str) -> bool {
    let mut rest = text;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            return true;
        }
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
        } else if let Some(tag) = tag(rest).filter(|tag| tag.name == "br") {
            rest = &rest[tag.raw.len()..];
        } else {
            return false;
        }
    }
}

/// Where the tables Markdown draws start, in order: in the HTML blocks at the top of the text,
/// closed, holding rows of cells (in `thead`, `tbody` and `tfoot`, or not), each cell spanning
/// one row and one column, and nothing outside the cells but whitespace and comments. A cell may
/// hold Markdown between two blocks of HTML (a forge's bot writes its links so); Markdown outside
/// the cells, a caption, columns' tags or a table in a table keep the table as text.
fn drawn_tables(nodes: &[Node], source: &str) -> Vec<usize> {
    /// The table being read.
    struct Reading {
        start: usize,
        draws: bool,
        /// Tables open in it.
        inner: usize,
        row: bool,
        cell: bool,
    }
    let mut drawn = Vec::new();
    let mut table: Option<Reading> = None;
    for node in nodes {
        let Some(position) = node.position() else { continue };
        let Some(html) = source.get(position.start.offset..position.end.offset) else {
            continue;
        };
        if !matches!(node, Node::Html(_)) {
            if let Some(reading) = table.as_mut().filter(|reading| !reading.cell) {
                reading.draws = false;
            }
            continue;
        }
        let mut rest = html;
        while !rest.is_empty() {
            let at = position.start.offset + html.len() - rest.len();
            let text_end = rest.find('<').unwrap_or(rest.len());
            let (text, tag) = if text_end > 0 {
                (&rest[..text_end], None)
            } else if let Some(comment) = rest.strip_prefix("<!--") {
                rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            } else if let Some(tag) = tag(rest) {
                ("", Some(tag))
            } else {
                ("<", None)
            };
            rest = &rest[tag.as_ref().map_or(text.len(), |tag| tag.raw.len())..];
            let Some(reading) = table.as_mut() else {
                if tag.is_some_and(|tag| tag.name == "table" && !tag.closing) {
                    table = Some(Reading {
                        start: at,
                        draws: true,
                        inner: 0,
                        row: false,
                        cell: false,
                    });
                }
                continue;
            };
            let Some(tag) = tag else {
                if !reading.cell && !text.trim().is_empty() {
                    reading.draws = false;
                }
                continue;
            };
            match (tag.name.as_str(), tag.closing) {
                ("table", false) => {
                    reading.inner += 1;
                    reading.draws = false;
                }
                ("table", true) if reading.inner > 0 => reading.inner -= 1,
                ("table", true) => {
                    if reading.draws {
                        drawn.push(reading.start);
                    }
                    table = None;
                }
                ("thead" | "tbody" | "tfoot", _) | ("tr", true) => {
                    reading.row = false;
                    reading.cell = false;
                }
                ("tr", false) => {
                    reading.row = true;
                    reading.cell = false;
                }
                ("td" | "th", false) => {
                    let spans = ["colspan", "rowspan"]
                        .into_iter()
                        .any(|name| attribute(tag.attributes, name).is_some_and(|span| span.trim() != "1"));
                    if spans || !reading.row {
                        reading.draws = false;
                    }
                    reading.cell = true;
                }
                ("td" | "th", true) => reading.cell = false,
                ("caption" | "colgroup" | "col", _) => reading.draws = false,
                _ if !reading.cell => reading.draws = false,
                _ => {}
            }
        }
    }
    drawn
}

/// How HTML is read where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A block of HTML: its text is HTML's, and its tags may make blocks.
    Block,
    /// A tag among Markdown on one line of text (a paragraph, a heading, a table cell): only the
    /// tags inside a line are rewritten; a line break only where the text may break (`breaks`).
    Line { breaks: bool },
}

/// HTML in a text, and how it is read.
#[derive(Debug)]
struct Region {
    start: usize,
    stop: usize,
    mode: Mode,
    /// Where the paragraph (heading, cell) holding it ends.
    block_end: usize,
}

fn push_region(node: &Node, source: &str, mode: Mode, block_end: usize, regions: &mut Vec<Region>) {
    if let Some(position) = node.position()
        && source.get(position.start.offset..position.end.offset).is_some()
    {
        regions.push(Region {
            start: position.start.offset,
            stop: position.end.offset,
            mode,
            block_end: block_end.max(position.end.offset),
        });
    }
}

/// The tags in the paragraphs, headings and table cells under `node`; `line` is the one they are
/// in: whether it may break, and where it ends. HTML blocks deeper than the top (in a Markdown
/// list or quote) stay as they are: their source holds the container's markers.
fn line_html(node: &Node, source: &str, line: Option<(bool, usize)>, regions: &mut Vec<Region>) {
    let end = node.position().map_or(usize::MAX, |position| position.end.offset);
    let line = match node {
        Node::Paragraph(_) => Some((true, end)),
        Node::Heading(_) | Node::TableCell(_) => Some((false, end)),
        _ => line,
    };
    match node {
        Node::Html(_) => {
            if let Some((breaks, end)) = line {
                push_region(node, source, Mode::Line { breaks }, end, regions);
            }
        }
        Node::Code(_) | Node::InlineCode(_) | Node::Math(_) | Node::InlineMath(_) => {}
        _ => {
            for child in node.children().into_iter().flatten() {
                line_html(child, source, line, regions);
            }
        }
    }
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
    lists: Vec<(Option<u32>, usize)>,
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
    /// Where the marker just written to open emphasis or a link starts, while nothing follows it:
    /// a space read then goes before it (`** x**` is no emphasis).
    opened: Option<usize>,
    /// Quotes and lists past [`MAX_NESTING`], open and shown as text.
    too_deep: usize,
    /// Where the text of the list item just opened starts in `out`, while nothing follows its
    /// marker: a block starts there, on the marker's line.
    item_text: Option<usize>,
    /// Where the tables that draw start in the source ([`drawn_tables`]).
    tables: Vec<usize>,
    /// The table being written.
    table: Option<Table>,
    /// How long `out` may grow: a table that would grow it past is not written.
    limit: usize,
    /// A table was too big to write within `limit`: the source is kept as it is.
    too_big: bool,
}

/// A table being read: its rows, written when it closes.
#[derive(Debug, Default)]
struct Table {
    /// Where it starts in `out`: what follows is the open cell's text, cut out when it closes.
    start: usize,
    rows: Vec<Vec<String>>,
    row: Option<Vec<String>>,
    /// Whether a cell is open.
    cell: bool,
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
        let text = if self.opened.is_some() && text.starts_with([' ', '\t']) {
            self.hoist_space();
            text.trim_start_matches([' ', '\t'])
        } else {
            text
        };
        if text.is_empty() {
            return;
        }
        self.opened = None;
        self.flush_space();
        self.out.push_str(text);
        let trailing = text.trim_end_matches([' ', '\t']);
        self.breaks = trailing.len() - trailing.trim_end_matches('\n').len();
        self.line_start = text.ends_with('\n');
        if let Some(newline) = text.rfind('\n') {
            self.line_text = self.out.len() - (text.len() - newline - 1);
        }
    }

    /// HTML read in `mode`, found at `start` in the source.
    fn html(&mut self, html: &str, mode: Mode, start: usize) {
        let block = mode == Mode::Block;
        let mut rest = html;
        while let Some(at) = rest.find('<') {
            self.text(&rest[..at], block);
            rest = &rest[at..];
            let at = start + html.len() - rest.len();
            if let Some(comment) = rest.strip_prefix("<!--") {
                rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            if let Some(tag) = tag(rest) {
                rest = &rest[tag.raw.len()..];
                match mode {
                    Mode::Block => self.tag(&tag, at),
                    Mode::Line { breaks } => self.inline_tag(&tag, breaks),
                }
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
                self.whitespace();
                continue;
            }
            self.opened = None;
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

    /// Whitespace read: one space, if text follows on the line.
    fn whitespace(&mut self) {
        if self.opened.is_some() {
            self.hoist_space();
        } else {
            self.space = !self.line_start;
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
        if self.opened.is_none() {
            self.opened = Some(self.out.len());
        }
        self.out.push_str(marker);
        self.line_start = false;
        self.breaks = 0;
    }

    /// A space read just after an opening marker: written before it, unless one is there.
    fn hoist_space(&mut self) {
        let Some(at) = self.opened else { return };
        if at > self.line_text && !self.out[..at].ends_with(' ') {
            self.out.insert(at, ' ');
            self.opened = Some(at + 1);
        }
    }

    /// Writes `marker` where text ends: the space read before it goes after it.
    fn close_marker(&mut self, marker: &str) {
        self.opened = None;
        self.out.push_str(marker);
        self.line_start = false;
        self.breaks = 0;
    }

    /// Writes `text` (a code span) as one piece of text.
    fn span(&mut self, text: &str) {
        self.opened = None;
        self.flush_space();
        self.out.push_str(text);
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
        self.opened = None;
        self.out.push('\n');
        self.item_text = None;
        // A cell's lines are joined into one: no markers.
        if !self.in_cell() {
            self.out.push_str(&self.prefix());
        }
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

    /// Starts a block: after a blank line, unless it is the first thing written or follows a list
    /// item's marker (a blank line there would end the item).
    fn block(&mut self) {
        if self.out.is_empty() || self.item_text == Some(self.out.len()) {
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

    /// A tag of a block of HTML, found at `at` in the source.
    fn tag(&mut self, tag: &Tag<'_>, at: usize) {
        let name = tag.name.as_str();
        // In `pre`, only its end counts: its text is code.
        if self.pre.is_some() {
            if name == "pre" && tag.closing {
                self.close_pre();
            }
            return;
        }
        if self.table_tag(tag, at) {
            return;
        }
        if self.code.is_some() && name != "code" {
            return;
        }
        if self.too_deep(tag) {
            self.text(tag.raw, true);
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
                self.span(&format!("{} ", "#".repeat(level)));
                self.line_start = true;
            }
            ("ul" | "ol", false) => {
                if matches!(self.containers.last(), Some(Container::Item(_))) {
                    self.end_line();
                } else {
                    self.block();
                }
                // A list marker has at most nine digits.
                let start = (name == "ol").then(|| {
                    attribute(tag.attributes, "start")
                        .and_then(|start| start.trim().parse::<u32>().ok())
                        .map_or(1, |start| start.min(MAX_NUMBER))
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
            ("li", false) => self.open_item(),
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
            ("pre", false) => {
                self.block();
                self.pre = Some(String::new());
            }
            ("hr", false) => {
                self.block();
                self.span("***");
                self.block();
            }
            _ => self.inline_tag(tag, true),
        }
    }

    /// Starts an item of the innermost list, after its marker.
    fn open_item(&mut self) {
        self.close_item();
        self.end_line();
        let marker = match self.lists.last_mut() {
            Some((Some(number), _)) => {
                let marker = format!("{number}. ");
                *number = number.saturating_add(1).min(MAX_NUMBER);
                marker
            }
            _ => "- ".to_owned(),
        };
        self.out.push_str(&marker);
        self.containers.push(Container::Item(marker.len()));
        self.line_start = true;
        self.line_text = self.out.len();
        self.item_text = Some(self.out.len());
        self.breaks = 0;
    }

    fn in_cell(&self) -> bool {
        self.table.as_ref().is_some_and(|table| table.cell)
    }

    /// A tag of a table, or of a block in one of its cells: whether it was one. A table's tags end
    /// what they end in HTML (a cell, a row), and code open in a cell; in a cell, a block is a
    /// space and `pre` is code, so the cell stays one line.
    fn table_tag(&mut self, tag: &Tag<'_>, at: usize) -> bool {
        let Some(table) = self.table.as_mut() else {
            if tag.name == "table" && !tag.closing && self.tables.binary_search(&at).is_ok() {
                // A block: what was left open before it (code, a link) ends there.
                self.end_block();
                self.block();
                self.table = Some(Table {
                    start: self.out.len(),
                    ..Table::default()
                });
                return true;
            }
            return false;
        };
        let cell = table.cell;
        match (tag.name.as_str(), tag.closing) {
            ("table", true) => self.close_table(),
            ("thead" | "tbody" | "tfoot", _) | ("tr", true) => self.close_row(),
            ("tr", false) => {
                self.close_row();
                if let Some(table) = self.table.as_mut() {
                    table.row = Some(Vec::new());
                }
            }
            ("td" | "th", false) => {
                self.close_cell();
                if let Some(table) = self.table.as_mut() {
                    // What came between the cells is whitespace.
                    self.out.truncate(table.start);
                    table.row.get_or_insert_default();
                    table.cell = true;
                }
                self.line_start = true;
                self.line_text = self.out.len();
                self.breaks = 0;
                self.space = false;
                self.opened = None;
            }
            ("td" | "th", true) => self.close_cell(),
            _ if !cell => return false,
            ("pre", false) => {
                self.whitespace();
                self.code = Some(String::new());
            }
            ("pre", true) => {
                self.close_code();
                self.whitespace();
            }
            _ if self.code.is_some() => return false,
            ("p" | "br" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "li" | "blockquote" | "hr", _) => {
                self.whitespace();
            }
            _ => return false,
        }
        true
    }

    /// Ends the open cell: its text becomes one line of the row, its pipes escaped.
    fn close_cell(&mut self) {
        if !self.in_cell() {
            return;
        }
        self.end_block();
        let start = self.table.as_ref().map_or(self.out.len(), |table| table.start);
        let text = self.out.split_off(start.min(self.out.len()));
        let line = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let mut cell = String::with_capacity(line.len());
        let mut backslashes = 0;
        for character in line.chars() {
            if character == '|' && backslashes % 2 == 0 {
                cell.push('\\');
            }
            backslashes = if character == '\\' { backslashes + 1 } else { 0 };
            cell.push(character);
        }
        if let Some(table) = self.table.as_mut() {
            table.cell = false;
            table.row.get_or_insert_default().push(cell);
        }
    }

    /// Ends the open row, and its open cell.
    fn close_row(&mut self) {
        self.close_cell();
        if let Some(table) = self.table.as_mut()
            && let Some(row) = table.row.take()
        {
            table.rows.push(row);
        }
    }

    /// Ends the table: written as a pipe table, its first row the head, every row as wide as the
    /// widest. A table with no cell writes nothing; one that would grow the text past `limit`
    /// writes nothing either, and keeps the source as it is (`too_big`).
    fn close_table(&mut self) {
        self.close_row();
        let Some(table) = self.table.take() else { return };
        // Back where the table started: after a blank line, or a list item's marker.
        self.out.truncate(table.start);
        self.line_start = true;
        self.line_text = table.start;
        self.breaks = 0;
        self.space = false;
        self.opened = None;
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        // Each row: its cells' text, `| ` before each and ` |` at the end, its markers; and the
        // head's line under the first.
        let prefix = self.prefix().len();
        let size = table
            .rows
            .iter()
            .map(|row| row.iter().map(String::len).sum::<usize>() + columns * 3 + 1 + prefix + 1)
            .sum::<usize>()
            + columns * 4
            + 2;
        if self.out.len().saturating_add(size) > self.limit {
            self.too_big = true;
            return;
        }
        for (index, row) in table.rows.iter().enumerate() {
            if index > 0 {
                self.newline();
            }
            let mut line = String::from("|");
            for column in 0..columns {
                line.push(' ');
                line.push_str(row.get(column).map_or("", String::as_str));
                line.push_str(" |");
            }
            self.span(&line);
            if index == 0 {
                self.newline();
                self.span(&"|---".repeat(columns));
                self.span("|");
            }
        }
        self.block();
    }

    /// A tag inside a line: emphasis, a link, code, a line break where the line may break
    /// (`breaks`, else a space); any other shows as it is written.
    fn inline_tag(&mut self, tag: &Tag<'_>, breaks: bool) {
        if self.code.is_some() && tag.name != "code" {
            return;
        }
        match (tag.name.as_str(), tag.closing) {
            ("br", _) if !breaks => self.space = !self.line_start,
            ("br", _) => {
                if !self.line_start {
                    self.out.push_str("  ");
                    self.newline();
                    self.breaks = 1;
                }
            }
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
            ("img", false) => match image(tag.attributes) {
                Some(image) => self.span(&image),
                None => self.text(tag.raw, true),
            },
            // A picture is its `img`: the sources it offers for other screens are left out.
            ("picture" | "source", _) => {}
            // Anything else shows as it is written.
            _ => self.text(tag.raw, true),
        }
    }

    /// Whether `tag` opens or closes a quote or list past [`MAX_NESTING`]: shown as text.
    fn too_deep(&mut self, tag: &Tag<'_>) -> bool {
        if !matches!(tag.name.as_str(), "blockquote" | "ul" | "ol" | "li") {
            return false;
        }
        if !tag.closing && (self.containers.len() >= MAX_NESTING || self.lists.len() >= MAX_NESTING) {
            self.too_deep += 1;
        }
        if self.too_deep == 0 {
            return false;
        }
        if tag.closing {
            self.too_deep -= 1;
        }
        true
    }

    /// Ends the item open in the innermost list, if any.
    fn close_item(&mut self) {
        let outside = self.lists.last().map_or(0, |(_, outside)| *outside);
        if self.containers.len() > outside
            && let Some(Container::Item(_)) = self.containers.last()
        {
            self.containers.pop();
            self.item_text = None;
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
        self.span(&format!("{fence}{pad}{code}{pad}{fence}"));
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

    /// The end of a block of HTML, or of the paragraph its tags are in: what they left open ends.
    fn end_block(&mut self) {
        self.close_pre();
        self.close_code();
        while let Some(link) = self.links.pop() {
            if let Some(href) = link {
                self.close_marker(&format!("](<{href}>)"));
            }
        }
    }

    /// What was written, or `None` when a table was too big to write.
    fn finish(mut self) -> Option<String> {
        self.end_block();
        self.close_table();
        (!self.too_big).then_some(self.out)
    }
}

/// The Markdown image an `<img>` with `attributes` means, its size hints in its title
/// ([`Hints::title`]); `None` when its source is not on the web, or cannot be written in angle
/// brackets.
fn image(attributes: &str) -> Option<String> {
    let src = decode(attribute(attributes, "src")?.trim());
    if !opens(&src) || src.contains(['<', '>', '\\', '\n', '\r']) {
        return None;
    }
    let alt = attribute(attributes, "alt").map_or_else(String::new, decode);
    let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
    let hints = Hints {
        width: attribute(attributes, "width").and_then(Hint::parse),
        height: attribute(attributes, "height").and_then(Hint::parse),
    };
    Some(format!("![{}](<{src}>{})", escape(&alt), hints.title()))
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
    fn deep_nesting_stays_bounded() {
        let source = format!("{}{}", "<blockquote>".repeat(3000), "x<br>".repeat(3000));
        let markdown = to_markdown(&source);
        assert!(
            markdown.len() <= source.len() * MAX_GROWTH + 1024,
            "{} bytes",
            markdown.len()
        );
        let deepest = markdown
            .lines()
            .map(|line| line.matches("> ").count())
            .max()
            .unwrap_or(0);
        assert!(deepest <= MAX_NESTING, "{deepest} levels");
        let lists = format!("{}x", "<ul><li>".repeat(3000));
        let markdown = to_markdown(&lists);
        assert!(
            markdown.len() <= lists.len() * MAX_GROWTH + 1024,
            "{} bytes",
            markdown.len()
        );
    }

    #[test]
    fn a_line_break_where_a_line_cannot_break_is_a_space() {
        let table = "| a | b |\n|---|---|\n| a<br>b | <ul><li>c</li></ul> |\n";
        assert_eq!(
            to_markdown(table),
            "| a | b |\n|---|---|\n| a b | \\<ul\\>\\<li\\>c\\</li\\>\\</ul\\> |\n"
        );
        assert_eq!(to_markdown("## Title<br>sub"), "## Title sub");
        assert_eq!(to_markdown("- item<br>more"), "- item  \nmore");
    }

    #[test]
    fn an_unclosed_code_ends_with_its_paragraph() {
        assert_eq!(
            to_markdown("Wrap it in a <code> tag.\n\n## Steps\n- fix #12\n"),
            "Wrap it in a `tag.`\n\n## Steps\n- fix #12\n"
        );
    }

    #[test]
    fn a_list_number_is_a_marker_however_big() {
        assert_eq!(
            to_markdown("<ol start=\"4294967295\"><li>a</li><li>b</li></ol>"),
            "999999999. a\n999999999. b\n\n"
        );
        assert_eq!(to_markdown("<ol start=\"-1\"><li>a</li></ol>"), "1. a\n\n");
    }

    #[test]
    fn a_space_inside_emphasis_goes_outside() {
        assert_eq!(to_markdown("<p><strong> Note:</strong> x</p>"), "**Note:** x\n\n");
        assert_eq!(to_markdown("<p>a<b> b</b></p>"), "a **b**\n\n");
        assert_eq!(to_markdown("Say<b> hi</b>"), "Say **hi**");
    }

    /// The tables `markdown` draws, each a list of rows of cells, a cell's inline Markdown
    /// written back (links, code, emphasis), and how many rules it draws.
    fn drawn(markdown: &str) -> (Vec<Vec<Vec<String>>>, usize) {
        fn inline(node: &Node, out: &mut String) {
            match node {
                Node::Text(text) => out.push_str(&text.value),
                Node::InlineCode(code) => {
                    out.push('`');
                    out.push_str(&code.value);
                    out.push('`');
                }
                Node::Link(link) => {
                    out.push('[');
                    node.children()
                        .into_iter()
                        .flatten()
                        .for_each(|child| inline(child, out));
                    out.push_str("](");
                    out.push_str(&link.url);
                    out.push(')');
                }
                Node::Emphasis(_) | Node::Strong(_) => {
                    let marker = if matches!(node, Node::Strong(_)) { "**" } else { "*" };
                    out.push_str(marker);
                    node.children()
                        .into_iter()
                        .flatten()
                        .for_each(|child| inline(child, out));
                    out.push_str(marker);
                }
                _ => node
                    .children()
                    .into_iter()
                    .flatten()
                    .for_each(|child| inline(child, out)),
            }
        }
        fn walk(node: &Node, tables: &mut Vec<Vec<Vec<String>>>, rules: &mut usize) {
            match node {
                Node::Table(table) => tables.push(
                    table
                        .children
                        .iter()
                        .map(|row| {
                            row.children()
                                .into_iter()
                                .flatten()
                                .map(|cell| {
                                    let mut text = String::new();
                                    inline(cell, &mut text);
                                    text
                                })
                                .collect()
                        })
                        .collect(),
                ),
                Node::ThematicBreak(_) => *rules += 1,
                _ => node
                    .children()
                    .into_iter()
                    .flatten()
                    .for_each(|child| walk(child, tables, rules)),
            }
        }
        let root = markdown::to_mdast(markdown, &markdown::ParseOptions::gfm()).expect("Markdown");
        let (mut tables, mut rules) = (Vec::new(), 0);
        walk(&root, &mut tables, &mut rules);
        (tables, rules)
    }

    fn rows(rows: &[&[&str]]) -> Vec<Vec<String>> {
        rows.iter()
            .map(|row| row.iter().map(|cell| (*cell).to_owned()).collect())
            .collect()
    }

    #[test]
    fn a_gitlab_bot_draws_its_rule_and_its_table() {
        let comment = include_str!("../../stories/data/gitlab-pipeline-tasks.md");
        let markdown = to_markdown(comment);
        let logs = "https://ci.example.com/ns/widget-tenant/pipelinerun/widget-on-pull-request-x7k2p/logs";
        let (tables, rules) = drawn(&markdown);
        assert_eq!(rules, 1, "{markdown}");
        assert_eq!(
            tables,
            [rows(&[
                &["Status", "Duration", "Name"],
                &["✅ Succeeded", "4 seconds", &format!("[init]({logs}/init)")],
                &[
                    "✅ Succeeded",
                    "12 seconds",
                    &format!("[clone-repository]({logs}/clone-repository)")
                ],
                &[
                    "✅ Succeeded",
                    "1 minute 3 seconds",
                    &format!("[build-container]({logs}/build-container)")
                ],
                &[
                    "Failed",
                    "21 seconds",
                    &format!("[sast-snyk-check]({logs}/sast-snyk-check)")
                ],
            ])],
            "{markdown}"
        );
        assert!(!markdown.contains("\\<"), "{markdown}");
        assert!(markdown.contains("**Task Statuses:**"), "{markdown}");
    }

    #[test]
    fn a_rule_is_a_rule() {
        assert_eq!(to_markdown("<p>a</p><hr><p>b</p>"), "a\n\n***\n\nb\n\n");
        assert_eq!(drawn(&to_markdown("Text\n<hr/>\n\nmore")).1, 1);
        assert_eq!(drawn(&to_markdown("<ul><li><hr></li></ul>")).1, 1);
    }

    #[test]
    fn a_table_is_a_markdown_table() {
        assert_eq!(
            to_markdown(
                "<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>"
            ),
            "| a | b |\n|---|---|\n| 1 | 2 |\n\n"
        );
    }

    #[test]
    fn a_table_without_a_head_or_full_rows() {
        let markdown = to_markdown("<table>\n<tr><td>a</td><td>b</td></tr>\n<tr><td>c</td></tr>\n<tr></tr>\n</table>");
        assert_eq!(
            drawn(&markdown).0,
            [rows(&[&["a", "b"], &["c", ""], &["", ""]])],
            "{markdown}"
        );
        let markdown =
            to_markdown("<table><tbody><tr><td>a</td></tr></tbody><tfoot><tr><td>sum</td></tr></tfoot></table>");
        assert_eq!(drawn(&markdown).0, [rows(&[&["a"], &["sum"]])], "{markdown}");
    }

    #[test]
    fn ends_left_out_end_where_html_ends_them() {
        let markdown = to_markdown("<table><tr><th>a<th>b<tr><td>1<td>2</table>");
        assert_eq!(drawn(&markdown).0, [rows(&[&["a", "b"], &["1", "2"]])], "{markdown}");
    }

    #[test]
    fn a_cell_keeps_its_inline_markdown() {
        let markdown = to_markdown(
            "<table><tr><th>What</th></tr><tr><td><b>bold</b>, <em>it</em>, <code>x</code>, <a href=\"https://e.com/a\">a link</a></td></tr></table>",
        );
        assert_eq!(
            drawn(&markdown).0,
            [rows(&[&["What"], &["**bold**, *it*, `x`, [a link](https://e.com/a)"]])],
            "{markdown}"
        );
    }

    #[test]
    fn a_cell_with_blocks_is_one_line() {
        let markdown = to_markdown(
            "<table><tr><th>a</th></tr><tr><td><p>one</p><p>two</p><ul><li>three</li><li>four</li></ul><h3>five</h3><pre><code>six</code></pre>seven<br>eight<blockquote>nine</blockquote></td></tr></table>",
        );
        assert_eq!(
            drawn(&markdown).0,
            [rows(&[&["a"], &["one two three four five `six` seven eight nine"]])],
            "{markdown}"
        );
        // Markdown between the cell's tags, over several lines and paragraphs.
        let markdown = to_markdown("<table><tr><td>\n\nfirst *line*\nsecond\n\nthird\n\n</td></tr></table>");
        assert_eq!(
            drawn(&markdown).0,
            [rows(&[&["first *line* second third"]])],
            "{markdown}"
        );
    }

    #[test]
    fn a_pipe_in_a_cell_stays_in_it() {
        let markdown = to_markdown("<table><tr><td>a | b</td><td><code>c|d</code></td></tr></table>");
        assert_eq!(drawn(&markdown).0, [rows(&[&["a | b", "`c|d`"]])], "{markdown}");
        let markdown = to_markdown("<table><tr><td>\n\ne | `f|g` | h\\|i | j\\\\|k\n\n</td></tr></table>");
        assert_eq!(
            drawn(&markdown).0,
            [rows(&[&["e | `f|g` | h|i | j\\|k"]])],
            "{markdown}"
        );
    }

    #[test]
    fn a_table_in_a_list_stays_in_its_item() {
        let markdown =
            to_markdown("<ul><li><table><tr><th>a</th></tr><tr><td>1</td></tr></table></li><li>next</li></ul>");
        let root = markdown::to_mdast(&markdown, &markdown::ParseOptions::gfm()).expect("Markdown");
        let Some(Node::List(list)) = root.children().and_then(|children| children.first()) else {
            panic!("no list: {markdown}");
        };
        assert_eq!(list.children.len(), 2, "{markdown}");
        assert!(
            matches!(
                list.children[0].children().and_then(|item| item.first()),
                Some(Node::Table(_))
            ),
            "{markdown}"
        );
        assert_eq!(drawn(&markdown).0, [rows(&[&["a"], &["1"]])], "{markdown}");
    }

    #[test]
    fn a_block_in_a_list_item_starts_on_its_line() {
        assert_eq!(to_markdown("<ul><li><p>a</p></li><li>b</li></ul>"), "- a\n  \n- b\n\n");
    }

    #[test]
    fn a_block_after_an_empty_heading_is_not_in_it() {
        assert_eq!(to_markdown("<h2></h2><p>Body</p>"), "## \n\nBody\n\n");
        assert_eq!(to_markdown("<h2><!-- x --></h2><hr>"), "## \n\n***\n\n");
    }

    #[test]
    fn a_table_html_cannot_draw_stays_text() {
        for html in [
            // Cells spanning others.
            "<table><tr><td colspan=\"2\">a</td></tr><tr><td>b</td><td>c</td></tr></table>",
            "<table><tr><td rowspan=2>a</td></tr></table>",
            // A table in a table.
            "<table><tr><td><table><tr><td>a</td></tr></table></td></tr></table>",
            // Never closed.
            "<table><tr><td>a</td></tr>",
            // Text outside the cells, a caption.
            "<table>loose<tr><td>a</td></tr></table>",
            "<table><caption>c</caption><tr><td>a</td></tr></table>",
            // A cell outside a row.
            "<table><td>a</td></table>",
        ] {
            let markdown = to_markdown(html);
            assert!(drawn(&markdown).0.is_empty(), "{html} drew a table: {markdown}");
            assert!(markdown.contains("\\<table\\>"), "{html}: {markdown}");
        }
        // Markdown outside the cells.
        let markdown = to_markdown("<table><tr><td>a</td></tr>\n\n*loose*\n\n</table>");
        assert!(drawn(&markdown).0.is_empty(), "{markdown}");
        // A cell spanning one is a cell.
        let markdown = to_markdown("<table><tr><td colspan=\"1\">a</td></tr></table>");
        assert_eq!(drawn(&markdown).0, [rows(&[&["a"]])], "{markdown}");
        // A row and a cell outside any table.
        assert_eq!(
            to_markdown("<tr><td>a</td></tr>"),
            "\\<tr\\>\\<td\\>a\\</td\\>\\</tr\\>"
        );
    }

    #[test]
    fn code_or_a_link_left_open_ends_before_a_table() {
        let markdown = to_markdown("<p><code>x <a href=\"https://e.com\">y<table><tr><td>a</td></tr></table>");
        assert_eq!(drawn(&markdown).0, [rows(&[&["a"]])], "{markdown}");
        let markdown = to_markdown("<p><a href=\"https://e.com\">y<table><tr><td>a</td></tr></table>");
        assert_eq!(markdown, "[y](<https://e.com>)\n\n| a |\n|---|\n\n", "{markdown}");
    }

    #[test]
    fn a_cell_opens_and_runs_nothing() {
        let markdown = to_markdown(
            "<table><tr><td><img src=x onerror=alert(1)> <a href=\"javascript:alert(1)\">x</a> <script>y</script></td></tr></table>",
        );
        assert_eq!(
            drawn(&markdown).0,
            [rows(&[&["<img src=x onerror=alert(1)> x <script>y</script>"]])],
            "{markdown}"
        );
    }

    #[test]
    fn a_huge_table_stays_bounded() {
        let source = format!(
            "<table><tr>{}</tr>{}</table>",
            "<td>a</td>".repeat(5000),
            "<tr><td>b</td></tr>".repeat(5000)
        );
        // Too big to write: the writer writes none of it, and the source is kept.
        let mut writer = Writer {
            line_start: true,
            tables: vec![0],
            limit: source.len() * MAX_GROWTH + 1024,
            ..Writer::default()
        };
        writer.html(&source, Mode::Block, 0);
        assert!(writer.too_big, "the table is too big");
        assert!(writer.out.len() <= writer.limit, "{} bytes written", writer.out.len());
        assert_eq!(to_markdown(&source), source);
    }

    #[test]
    fn an_image_on_the_web_is_a_markdown_image() {
        // As GitHub writes an attachment.
        assert_eq!(
            to_markdown(
                "<img width=\"1263\" height=\"544\" alt=\"Image\" src=\"https://github.com/user-attachments/assets/70356783-b055\" />"
            ),
            "![Image](<https://github.com/user-attachments/assets/70356783-b055> \"=1263x544\")"
        );
        assert_eq!(
            to_markdown("<p align=\"center\"><img src='https://e.com/a.png'></p>"),
            "![](<https://e.com/a.png>)\n\n",
            "no alt, no size"
        );
    }

    #[test]
    fn an_images_size_is_a_hint_in_pixels_or_a_share_of_the_column() {
        for (attributes, title) in [
            ("width=300", " \"=300x\""),
            ("height=\"40px\"", " \"=x40\""),
            ("width=\"50%\"", " \"=50%x\""),
            ("width=\"12.5\" height=\" 7 \"", " \"=12.5x7\""),
            // Not a size: left out.
            ("width=auto height=-3", ""),
            ("width=0 height=NaN", ""),
            ("width=1e999", ""),
            ("width=\"150%\"", ""),
        ] {
            assert_eq!(
                to_markdown(&format!("<img {attributes} src=\"https://e.com/a.png\">")),
                format!("![](<https://e.com/a.png>{title})"),
                "{attributes}"
            );
        }
    }

    #[test]
    fn an_images_alt_is_text_and_its_address_is_read() {
        assert_eq!(
            to_markdown("<img alt=\"a *b* &amp; [c](javascript:x)\" src=\"https://e.com/a?x=1&amp;y=2\">"),
            "![a \\*b\\* \\& \\[c\\]\\(javascript\\:x\\)](<https://e.com/a?x=1&y=2>)"
        );
    }

    #[test]
    fn a_picture_is_its_image() {
        // A bot's button (podman-desktop#20504): a picture of a source per colour scheme.
        assert_eq!(
            to_markdown(
                "<a href=\"https://e.com/explain\"><picture><source media=\"(prefers-color-scheme: dark)\" srcset=\"https://e.com/dark.svg\"><img src=\"https://e.com/light.svg\" alt=\"Explain Change →\" height=\"32\"></picture></a>"
            ),
            "[![Explain Change →](<https://e.com/light.svg> \"=x32\")](<https://e.com/explain>)"
        );
    }

    #[test]
    fn an_image_off_the_web_stays_text() {
        for html in [
            "<img src=x onerror=alert(1)>",
            "<img src=\"javascript:alert(1)\">",
            "<img src=\"data:image/svg+xml;base64,PHN2Zz4=\">",
            "<img src=\"file:///etc/passwd\">",
            "<img src=\"https://e.com/a b.png\">",
            "<img src=\"https://e.com/a>b.png\">",
            "<img alt=\"no source\">",
        ] {
            let markdown = to_markdown(html);
            assert!(markdown.starts_with("\\<img"), "{html} became {markdown}");
        }
    }

    #[test]
    fn an_image_among_words_in_a_cell_or_a_link() {
        assert_eq!(
            to_markdown("Before <img alt=\"shot\" src=\"https://e.com/a.png\"> after"),
            "Before ![shot](<https://e.com/a.png>) after"
        );
        let markdown =
            to_markdown("<table><tr><th>Before</th></tr><tr><td><img src=\"https://e.com/a.png\"></td></tr></table>");
        assert_eq!(drawn(&markdown).0, [rows(&[&["Before"], &[""]])], "{markdown}");
        assert!(markdown.contains("| ![](<https://e.com/a.png>) |"), "{markdown}");
        assert_eq!(
            to_markdown("<a href=\"https://ci.example\"><img alt=\"build\" src=\"https://ci.example/b.svg\"></a>"),
            "[![build](<https://ci.example/b.svg>)](<https://ci.example>)"
        );
    }

    #[test]
    fn what_draws_nothing() {
        assert!(draws_nothing("\n<br />\n<!-- x -->\n"));
        assert!(!draws_nothing("<br>x"));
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
