//! Jira's text as plain text: v2 sends text, v3 an Atlassian Document (a tree of nodes).

use serde_json::Value;

/// `value` as plain text: a string as it is; a document's text, one block per line, list items
/// with a dash; anything else empty.
pub(crate) fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Object(_) => {
            let mut out = String::new();
            walk(value, &mut out);
            out.trim().to_owned()
        }
        _ => String::new(),
    }
}

fn walk(node: &Value, out: &mut String) {
    let kind = node.get("type").and_then(Value::as_str).unwrap_or_default();
    match kind {
        "text" => out.push_str(node.get("text").and_then(Value::as_str).unwrap_or_default()),
        "hardBreak" => out.push('\n'),
        "mention" => out.push_str(node.pointer("/attrs/text").and_then(Value::as_str).unwrap_or_default()),
        "listItem" => out.push_str("- "),
        _ => {}
    }
    for child in node.get("content").and_then(Value::as_array).into_iter().flatten() {
        walk(child, out);
    }
    if matches!(kind, "paragraph" | "heading" | "codeBlock" | "blockquote" | "rule") && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// How Jira writes a mention of a Cloud account in text: `[~accountid:<id>]`.
const MENTION: &str = "[~accountid:";

/// `line`'s nodes: its text, each mention of a Cloud account written as Jira writes it in text
/// (`[~accountid:…]`, what [`gargouille_source::Person::mention`] gives) a mention node, what
/// Cloud notifies.
fn inline(line: &str, content: &mut Vec<Value>) {
    let mut rest = line;
    let mut text = String::new();
    while let Some(at) = rest.find(MENTION) {
        let after = &rest[at + MENTION.len()..];
        let id_ends = after
            .find(']')
            .filter(|end| *end > 0 && !after[..*end].contains(char::is_whitespace));
        if let Some(end) = id_ends {
            text.push_str(&rest[..at]);
            if !text.is_empty() {
                content.push(serde_json::json!({"type": "text", "text": std::mem::take(&mut text)}));
            }
            content.push(serde_json::json!({"type": "mention", "attrs": {"id": &after[..end]}}));
            rest = &after[end + 1..];
        } else {
            text.push_str(&rest[..at + MENTION.len()]);
            rest = after;
        }
    }
    text.push_str(rest);
    if !text.is_empty() {
        content.push(serde_json::json!({"type": "text", "text": text}));
    }
}

/// `text` as an Atlassian Document, what v3 takes: a paragraph per block of lines, its lines
/// joined by hard breaks, mentions of accounts mention nodes.
pub(crate) fn document(text: &str) -> Value {
    let mut paragraphs: Vec<Value> = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut flush = |lines: &mut Vec<&str>| {
        if lines.is_empty() {
            return;
        }
        let mut content = Vec::new();
        for (at, line) in lines.drain(..).enumerate() {
            if at > 0 {
                content.push(serde_json::json!({"type": "hardBreak"}));
            }
            inline(line, &mut content);
        }
        paragraphs.push(serde_json::json!({"type": "paragraph", "content": content}));
    };
    for line in text.lines() {
        if line.trim().is_empty() {
            flush(&mut lines);
        } else {
            lines.push(line);
        }
    }
    flush(&mut lines);
    serde_json::json!({"type": "doc", "version": 1, "content": paragraphs})
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_document_reads_as_lines() {
        let document = json!({
            "type": "doc", "version": 1,
            "content": [
                {"type": "paragraph", "content": [
                    {"type": "text", "text": "Fails on "},
                    {"type": "mention", "attrs": {"text": "@alice"}},
                    {"type": "hardBreak"},
                    {"type": "text", "text": "every start."}
                ]},
                {"type": "bulletList", "content": [
                    {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "one"}]}]},
                    {"type": "listItem", "content": [{"type": "paragraph", "content": [{"type": "text", "text": "two"}]}]}
                ]}
            ]
        });
        assert_eq!(plain(&document), "Fails on @alice\nevery start.\n- one\n- two");
        assert_eq!(plain(&json!("as text")), "as text");
        assert_eq!(plain(&Value::Null), "");
    }

    /// A person's mention as Jira writes it in text (`[~accountid:…]`) is a mention node in a
    /// document, what Cloud notifies; the rest of the line stays text.
    #[test]
    fn a_mention_in_text_is_a_mention_node() {
        assert_eq!(
            document("Can you look, [~accountid:5b10ac8d82e05b22cc7d4ef5]?\n[~accountid:7d32ce] too"),
            json!({"type": "doc", "version": 1, "content": [{"type": "paragraph", "content": [
                {"type": "text", "text": "Can you look, "},
                {"type": "mention", "attrs": {"id": "5b10ac8d82e05b22cc7d4ef5"}},
                {"type": "text", "text": "?"},
                {"type": "hardBreak"},
                {"type": "mention", "attrs": {"id": "7d32ce"}},
                {"type": "text", "text": " too"}
            ]}]})
        );
        // Not a mention: left as written.
        assert_eq!(
            document("[~accountid:] and [~accountid:x"),
            json!({"type": "doc", "version": 1, "content": [{"type": "paragraph", "content": [
                {"type": "text", "text": "[~accountid:] and [~accountid:x"}
            ]}]})
        );
    }
}
