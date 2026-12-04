use std::ops::Range;

use gargouille_model::ItemKey;
use gpui_kit::StyleRefinement;
use gpui_kit::base::markdown_ast::Node;
use gpui_kit::base::{InlineElement, InlineRenderContext, MarkdownNode, MarkdownParseContext, MarkdownPlugin};
use gpui_kit::component::StyledExt as _;
use gpui_kit::component::text::TextView;
use gpui_kit::prelude::*;
use gpui_kit::{App, ElementId, Role, SharedString, TestSupportExt as _, Window, div};

use crate::ItemChip;
use crate::live;

/// Text written in Markdown: a description, a comment, what an agent says. The items it names
/// (`#12`, `acme/widget!7`, `KEY-3`, a link to a pull request) show as they are now, as
/// [`ItemChip`]s; code, and links the author named, stay as written.
///
/// Every Markdown of the app is one, so a reference reads the same in a conversation and in a
/// description.
#[derive(Debug, IntoElement)]
pub struct Markdown {
    style: StyleRefinement,
    id: ElementId,
    text: SharedString,
    home: Option<ItemKey>,
}

impl Markdown {
    /// `text`, in Markdown.
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            style: StyleRefinement::default(),
            id: id.into(),
            text: text.into(),
            home: None,
        }
    }

    /// The item the text is about, which bare references are read against: `#12` in a comment
    /// of `acme/widget` is `acme/widget#12`.
    #[must_use]
    pub fn home(mut self, home: ItemKey) -> Self {
        self.home = Some(home);
        self
    }
}

impl RenderOnce for Markdown {
    fn render(mut self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let style = std::mem::take(&mut self.style);

        let home = self.home;
        // Marked once per text, home and resolver revision: not on every frame.
        let key = (self.text.clone(), home.clone(), live::references_revision(cx));
        let cache = window.use_keyed_state((self.id.clone(), "marked"), cx, |_, _| None::<Marked>);
        let cached = cache
            .read(cx)
            .as_ref()
            .filter(|marked| marked.key == key)
            .map(|marked| marked.text.clone());
        let marked = cached.unwrap_or_else(|| {
            let text = mark_references(&self.text, |text| live::find_references(text, home.as_ref(), cx));
            cache.update(cx, |cache, _| {
                *cache = Some(Marked {
                    key,
                    text: text.clone(),
                });
            });
            text
        });
        (div().id(self.id.clone()).test_support().role(Role::Document).child(
            TextView::markdown((self.id.clone(), "text"), marked).plugin(ItemReferences(self.id.to_string().into())),
        ))
        .refine_style(&style)
    }
}

impl Styled for Markdown {
    fn style(&mut self) -> &mut StyleRefinement {
        &mut self.style
    }
}

/// A text marked by [`mark_references`], and what it was marked from.
struct Marked {
    key: (SharedString, Option<ItemKey>, u64),
    text: SharedString,
}

/// The scheme of the links [`mark_references`] makes: never a destination an author writes.
const SCHEME: &str = "gargouille-item:";

/// `source` with every item it names in its text made a link to [`SCHEME`] and the item's key.
/// Code, raw HTML and links the author wrote keep their text; a bare link to an item (an
/// autolink) becomes the item.
fn mark_references(source: &str, find: impl Fn(&str) -> Vec<(Range<usize>, ItemKey)>) -> SharedString {
    let options = markdown::ParseOptions::gfm();
    // markdown 1.0.0 panics on some inputs (wooorm/markdown-rs#275): such a text is left as it is.
    let Ok(Ok(root)) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| markdown::to_mdast(source, &options)))
    else {
        return SharedString::new(source);
    };
    let mut found = Vec::new();
    collect(&root, source, &find, &mut found);
    if found.is_empty() {
        return SharedString::new(source);
    }
    found.sort_by_key(|(range, _)| range.start);
    let mut marked = String::with_capacity(source.len() + found.len() * 64);
    let mut end = 0;
    for (range, key) in found {
        if range.start < end {
            continue;
        }
        marked.push_str(&source[end..range.start]);
        marked.push('[');
        marked.push_str(&source[range.clone()]);
        marked.push_str("](<");
        marked.push_str(SCHEME);
        marked.push_str(&key.to_string());
        marked.push_str(">)");
        end = range.end;
    }
    marked.push_str(&source[end..]);
    marked.into()
}

/// The references in the text of `node`, as byte ranges of `source`.
fn collect(
    node: &Node,
    source: &str,
    find: &impl Fn(&str) -> Vec<(Range<usize>, ItemKey)>,
    found: &mut Vec<(Range<usize>, ItemKey)>,
) {
    let span = node
        .position()
        .map(|position| position.start.offset..position.end.offset);
    match node {
        Node::Text(_) => {
            let Some(span) = span.filter(|span| source.get(span.clone()).is_some()) else {
                return;
            };
            found.extend(
                find(&source[span.clone()])
                    .into_iter()
                    // An escaped marker (`\#12`) is not a reference.
                    .filter(|(range, _)| !escaped(source, span.start + range.start))
                    .map(|(range, key)| (span.start + range.start..span.start + range.end, key)),
            );
        }
        Node::Link(link) => {
            // An autolink, `<https://…>` or a bare URL, is the item it points to; a link the
            // author named keeps their words.
            let Some(span) = span else { return };
            let written = source.get(span.clone()).unwrap_or_default();
            if written.trim_start_matches('<').trim_end_matches('>') != link.url {
                return;
            }
            if let [(range, key)] = find(&link.url).as_slice()
                && *range == (0..link.url.len())
            {
                found.push((span, key.clone()));
            }
        }
        Node::Code(_)
        | Node::InlineCode(_)
        | Node::Html(_)
        | Node::LinkReference(_)
        | Node::Definition(_)
        | Node::Image(_)
        | Node::ImageReference(_)
        | Node::InlineMath(_)
        | Node::Math(_) => {}
        _ => {
            for child in node.children().into_iter().flatten() {
                collect(child, source, find, found);
            }
        }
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
            mark_references("Fixed by #12, *really*.", find).as_ref(),
            "Fixed by [#12](<gargouille-item:github:github.com/acme/widget#12>), *really*."
        );
    }

    #[test]
    fn a_reference_in_emphasis_or_a_list_too() {
        assert_eq!(
            mark_references("- **see #12**", find).as_ref(),
            "- **see [#12](<gargouille-item:github:github.com/acme/widget#12>)**"
        );
    }

    #[test]
    fn code_links_and_escapes_keep_their_text() {
        for text in [
            "`#12`",
            "```\n#12\n```",
            "[the fix #12](https://example.com)",
            "\\#12",
            "<div>\n#12\n</div>",
        ] {
            assert_eq!(mark_references(text, find).as_ref(), text, "{text}");
        }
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
                mark_references(&format!("See {text}."), find).as_ref(),
                format!("See [{text}](<gargouille-item:github:github.com/acme/widget!7>).")
            );
        }
    }

    #[test]
    fn a_named_link_to_an_item_keeps_its_words() {
        let text = "[the fix](https://github.com/acme/widget/pull/7)";
        assert_eq!(mark_references(text, find).as_ref(), text);
    }

    #[test]
    fn the_plugin_reads_the_key_back() {
        let marked = mark_references("#12", find);
        let root = markdown::to_mdast(&marked, &markdown::ParseOptions::gfm()).unwrap();
        let Node::Link(link) = &root.children().unwrap()[0].children().unwrap()[0] else {
            panic!("not a link: {root:?}")
        };
        assert_eq!(key_of(&link.url), Some(key("github:github.com/acme/widget#12")));
        assert_eq!(key_of("https://github.com/acme/widget/pull/7"), None);
    }
}
