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

/// `text` as an Atlassian Document, what v3 takes: a paragraph per block of lines, its lines
/// joined by hard breaks.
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
            if !line.is_empty() {
                content.push(serde_json::json!({"type": "text", "text": line}));
            }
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
}
