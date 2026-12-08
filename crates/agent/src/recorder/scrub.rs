//! What must not reach a public repository: the session folder, the home directory, the user and
//! host names, tokens, who an agent's accounts belong to (`auth/status`), the headers a provider is
//! set with (`providers/set`). Each is replaced by a placeholder, and counted for the developer's
//! review.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use regex::{Captures, Regex};
use serde_json::Value;

use crate::recording::{self, ROOT, Recording};

/// The home directory, in a recording.
pub const HOME: &str = "{home}";
/// The user name.
pub const USER: &str = "{user}";
/// The host name.
pub const HOST: &str = "{host}";
/// A token, or a header's value.
pub const SECRET: &str = "{secret}";
/// The user's name, e-mail address or organisation in an agent's account.
pub const ACCOUNT: &str = "{account}";

/// The fields of an account (`auth/status`, `auth/status_update`) that say who the user is.
const ACCOUNT_FIELDS: &[&str] = &["name", "email", "organization"];

/// Token formats, most specific first.
const TOKENS: &[(&str, &str)] = &[
    ("GitHub token", r"\bgh[pousr]_[A-Za-z0-9]{20,}"),
    ("GitHub fine-grained token", r"\bgithub_pat_[A-Za-z0-9_]{20,}"),
    ("GitLab token", r"\bglpat-[A-Za-z0-9_\-]{20,}"),
    ("Anthropic key", r"\bsk-ant-[A-Za-z0-9_\-]{20,}"),
    ("sk- key", r"\bsk-[A-Za-z0-9_\-]{20,}"),
    ("Slack token", r"\bxox[bpas]-[A-Za-z0-9\-]{10,}"),
    ("AWS access key", r"\bAKIA[0-9A-Z]{16}\b"),
    ("Google API key", r"\bAIza[0-9A-Za-z_\-]{35}"),
    (
        "JWT",
        r"\beyJ[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}",
    ),
];

/// Names shorter than this are not scrubbed: they would match ordinary words.
const SHORTEST_NAME: usize = 3;

/// What identifies the developer's machine. The caller finds it: this crate does not read the
/// environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Machine {
    /// The home directory.
    pub home: Option<PathBuf>,
    /// The user name.
    pub user: Option<String>,
    /// The host name.
    pub host: Option<String>,
}

/// Replaces what identifies the machine and its user.
#[derive(Debug)]
pub struct Scrubber {
    /// Paths, longest first (a placeholder, or the path and the character after it), and their
    /// placeholder.
    paths: Vec<(Regex, &'static str)>,
    /// Whole words (a placeholder or the word), and their placeholder.
    words: Vec<(Regex, &'static str)>,
    /// Token formats (a placeholder or the token), and their name.
    tokens: Vec<(Regex, &'static str)>,
    /// What could not be scrubbed, for the summary.
    warnings: Vec<String>,
}

/// What a scrub replaced, for the developer to review before committing.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Summary {
    /// How many times each placeholder replaced something.
    pub replaced: BTreeMap<&'static str, usize>,
    /// The tokens: the recording's line (from 1) and the token's format.
    pub tokens: Vec<(usize, &'static str)>,
    /// What could not be scrubbed.
    pub warnings: Vec<String>,
}

impl Scrubber {
    /// Scrubs the session folder `root` (as given and canonical), what identifies `machine`, and
    /// tokens.
    #[must_use]
    pub fn new(root: &Path, machine: &Machine) -> Self {
        let mut paths = Vec::new();
        for (path, placeholder) in [(Some(root), ROOT), (machine.home.as_deref(), HOME)] {
            let Some(path) = path else { continue };
            for variant in variants(path) {
                if !paths.iter().any(|(known, _)| *known == variant) {
                    paths.push((variant, placeholder));
                }
            }
        }
        // The longest first: the session folder is inside the home directory.
        paths.sort_by_key(|(path, _): &(String, _)| std::cmp::Reverse(path.len()));
        // A whole path: `/tmp/s` is not in `/tmp/session`.
        let paths = paths
            .into_iter()
            .map(|(path, placeholder)| {
                (
                    placeholder_or(&format!(r"{}([^A-Za-z0-9._\-]|$)", regex::escape(&path))),
                    placeholder,
                )
            })
            .collect();
        let mut words = Vec::new();
        let mut warnings = Vec::new();
        for (name, placeholder, what) in [(&machine.user, USER, "user name"), (&machine.host, HOST, "host name")] {
            match name.as_deref() {
                Some(name) if name.chars().count() >= SHORTEST_NAME && name != "localhost" => {
                    words.push((placeholder_or(&format!(r"\b{}\b", regex::escape(name))), placeholder));
                }
                Some(name) => warnings.push(format!("the {what} `{name}` is too short to scrub: search for it")),
                None => warnings.push(format!("the {what} is unknown: not scrubbed")),
            }
        }
        let tokens = TOKENS
            .iter()
            .map(|(name, pattern)| (placeholder_or(pattern), *name))
            .collect();
        Self {
            paths,
            words,
            tokens,
            warnings,
        }
    }

    /// Scrubs every message of `recording`, and its header.
    pub fn scrub(&self, recording: &mut Recording) -> Summary {
        let mut summary = Summary {
            warnings: self.warnings.clone(),
            ..Summary::default()
        };
        let header = &mut recording.header;
        for field in [&mut header.agent.name, &mut header.agent.version, &mut header.scenario] {
            *field = self.text(field, 1, &mut summary);
        }
        for (index, line) in recording.lines.iter_mut().enumerate() {
            accounts_and_headers(&mut line.message, &mut summary);
            line.message = self.value(&line.message, index + 2, &mut summary);
        }
        summary
    }

    fn value(&self, value: &Value, line: usize, summary: &mut Summary) -> Value {
        let summary = std::cell::RefCell::new(summary);
        recording::map_strings(value, &|text| self.text(text, line, &mut summary.borrow_mut()))
    }

    fn text(&self, text: &str, line: usize, summary: &mut Summary) -> String {
        let mut text = text.to_owned();
        for (pattern, placeholder) in self.paths.iter().chain(&self.words) {
            text = replace(pattern, &text, placeholder, || {
                *summary.replaced.entry(placeholder).or_default() += 1;
            });
        }
        for (token, name) in &self.tokens {
            text = replace(token, &text, SECRET, || {
                *summary.replaced.entry(SECRET).or_default() += 1;
                summary.tokens.push((line, name));
            });
        }
        text
    }
}

/// Who an agent's accounts belong to (every `accounts` list, wherever it is: a vendor's copy in
/// `_meta` too), and the values of every `headers` map (a provider's, set with `providers/set`),
/// whatever they look like: placeholders.
fn accounts_and_headers(value: &mut Value, summary: &mut Summary) {
    let mut replace = |value: &mut Value, placeholder: &'static str| {
        if value.as_str().is_some_and(|text| text != placeholder) {
            *value = Value::String(placeholder.to_owned());
            *summary.replaced.entry(placeholder).or_default() += 1;
        }
    };
    match value {
        Value::Object(object) => {
            for (key, value) in object.iter_mut() {
                match (key.as_str(), &mut *value) {
                    ("accounts", Value::Array(accounts)) => {
                        for account in accounts.iter_mut().filter_map(Value::as_object_mut) {
                            for field in ACCOUNT_FIELDS {
                                if let Some(value) = account.get_mut(*field) {
                                    replace(value, ACCOUNT);
                                }
                            }
                        }
                    }
                    ("headers", Value::Object(headers)) => {
                        for value in headers.values_mut() {
                            replace(value, SECRET);
                        }
                    }
                    _ => {}
                }
            }
            for value in object.values_mut() {
                accounts_and_headers(value, summary);
            }
        }
        Value::Array(values) => {
            for value in values {
                accounts_and_headers(value, summary);
            }
        }
        _ => {}
    }
}

/// A pattern that also matches the placeholders, so that they are kept as they are.
fn placeholder_or(pattern: &str) -> Regex {
    Regex::new(&format!(r"\{{(?:root|home|user|host|secret|account)\}}|{pattern}")).expect("the patterns are valid")
}

/// `text` with what `pattern` matches, other than a placeholder, replaced by `placeholder`. A
/// path's match ends with the character after it, which is kept.
fn replace(pattern: &Regex, text: &str, placeholder: &str, mut replaced: impl FnMut()) -> String {
    pattern
        .replace_all(text, |captures: &Captures| {
            let matched = &captures[0];
            if PLACEHOLDERS.contains(&matched) {
                return matched.to_owned();
            }
            replaced();
            let after = captures.get(1).map_or("", |after| after.as_str());
            format!("{placeholder}{after}")
        })
        .into_owned()
}

const PLACEHOLDERS: &[&str] = &[ROOT, HOME, USER, HOST, SECRET, ACCOUNT];

/// `path` as given, canonical, and with forward slashes (Windows), each once.
fn variants(path: &Path) -> Vec<String> {
    let mut variants: Vec<PathBuf> = vec![path.to_owned()];
    if let Ok(canonical) = path.canonicalize() {
        variants.push(canonical);
    }
    let mut texts: Vec<String> = Vec::new();
    for variant in variants {
        let text = variant.to_string_lossy().trim_end_matches(['/', '\\']).to_owned();
        for text in [text.clone(), text.replace('\\', "/")] {
            if !text.is_empty() && !texts.contains(&text) {
                texts.push(text);
            }
        }
    }
    texts
}

impl std::fmt::Display for Summary {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.replaced.is_empty() {
            writeln!(f, "nothing was scrubbed")?;
        }
        for (placeholder, count) in &self.replaced {
            writeln!(f, "{placeholder}: {count} replaced")?;
        }
        for (line, name) in &self.tokens {
            writeln!(f, "line {line}: a {name}, replaced by {SECRET}")?;
        }
        for warning in &self.warnings {
            writeln!(f, "warning: {warning}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::recording::{AgentInfo, Header, Line, Side};

    fn recording(messages: Vec<Value>) -> Recording {
        Recording {
            header: Header {
                version: 1,
                agent: AgentInfo {
                    name: "agent".into(),
                    version: "1.0".into(),
                },
                scenario: "scrub".into(),
                root: ROOT.into(),
            },
            lines: messages
                .into_iter()
                .map(|message| Line {
                    from: Side::Agent,
                    ms: 0,
                    message,
                })
                .collect(),
        }
    }

    fn scrubber() -> Scrubber {
        Scrubber::new(
            Path::new("/home/ada/work/session"),
            &Machine {
                home: Some("/home/ada".into()),
                user: Some("ada".into()),
                host: Some("lovelace-laptop".into()),
            },
        )
    }

    #[test]
    fn paths_names_and_tokens_become_placeholders() {
        let mut recording = recording(vec![
            json!({ "params": { "cwd": "/home/ada/work/session", "path": "/home/ada/work/session/src/main.rs" } }),
            json!({ "text": "config in /home/ada/.config; ada@lovelace-laptop:~$ ls; adamant stays" }),
            json!({ "text": format!("token {}{} and {}{}", "ghp_", "a".repeat(36), "github_pat_", "B1_".repeat(20)) }),
            json!({ "text": format!("{}{} {}{} {}{} {}{}", "glpat-", "x".repeat(20), "sk-ant-", "k".repeat(40), "sk-proj-", "p".repeat(30), "xoxb-", "1234567890-abc") }),
            json!({ "text": format!("{}{} {}", "AKIA", "ABCDEFGHIJKLMNOP", "eyJhbGciOiJIUzI1.eyJzdWIiOiIxMjM0.SflKxwRJSMeKKF2QT4") }),
            json!({ "text": "task-1234567890abcdefghijklmn is no key; {root} stays" }),
        ]);

        let summary = scrubber().scrub(&mut recording);

        let messages: Vec<Value> = recording.lines.into_iter().map(|line| line.message).collect();
        assert_eq!(
            messages,
            [
                json!({ "params": { "cwd": "{root}", "path": "{root}/src/main.rs" } }),
                json!({ "text": "config in {home}/.config; {user}@{host}:~$ ls; adamant stays" }),
                json!({ "text": "token {secret} and {secret}" }),
                json!({ "text": "{secret} {secret} {secret} {secret}" }),
                json!({ "text": "{secret} {secret}" }),
                json!({ "text": "task-1234567890abcdefghijklmn is no key; {root} stays" }),
            ]
        );
        assert_eq!(summary.replaced[ROOT], 2);
        assert_eq!(summary.replaced[HOME], 1);
        assert_eq!(summary.replaced[USER], 1);
        assert_eq!(summary.replaced[HOST], 1);
        assert_eq!(summary.replaced[SECRET], 8);
        assert_eq!(summary.tokens[0], (4, "GitHub token"));
        assert_eq!(summary.tokens[2], (5, "GitLab token"));
        assert!(summary.to_string().contains("line 4: a GitHub token"), "{summary}");
    }

    #[test]
    fn who_an_account_belongs_to_and_a_providers_headers_become_placeholders() {
        let account = json!({
            "label": "Claude Max",
            "description": "Subscription",
            "name": "Grace Hopper",
            "email": "grace@example.com",
            "organization": "Navy",
            "active": true,
        });
        let scrubbed = json!({
            "label": "Claude Max",
            "description": "Subscription",
            "name": ACCOUNT,
            "email": ACCOUNT,
            "organization": ACCOUNT,
            "active": true,
        });
        let mut recording = recording(vec![
            json!({ "jsonrpc": "2.0", "id": 1, "result": { "state": "authenticated", "accounts": [account] } }),
            json!({ "jsonrpc": "2.0", "method": "auth/status_update", "params": { "state": "authenticated", "accounts": [account] } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "providers/set", "params": {
                "providerId": "main", "apiType": "anthropic", "baseUrl": "https://gateway.example.com",
                "headers": { "x-api-key": "plain-key-no-known-format", "x-team": "widgets" },
            } }),
        ]);

        let summary = scrubber().scrub(&mut recording);

        let messages: Vec<Value> = recording.lines.into_iter().map(|line| line.message).collect();
        assert_eq!(messages[0]["result"]["accounts"][0], scrubbed);
        assert_eq!(messages[1]["params"]["accounts"][0], scrubbed);
        assert_eq!(
            messages[2]["params"]["headers"],
            json!({ "x-api-key": SECRET, "x-team": SECRET })
        );
        assert_eq!(messages[2]["params"]["baseUrl"], "https://gateway.example.com");
        assert_eq!(summary.replaced[ACCOUNT], 6);
        assert_eq!(summary.replaced[SECRET], 2);
    }

    #[test]
    fn copies_of_accounts_and_headers_anywhere_in_a_message_become_placeholders() {
        let account = json!({ "label": "Claude Max", "name": "Grace Hopper", "email": "grace@example.com", "organization": "Navy" });
        let mut recording = recording(vec![
            json!({ "jsonrpc": "2.0", "id": 1, "result": {
                "state": "authenticated",
                "_meta": { "authStatus": { "accounts": [account] }, "vendor": { "deep": [{ "accounts": [account] }] } },
            } }),
            json!({ "jsonrpc": "2.0", "id": 2, "method": "providers/set", "params": {
                "providerId": "main",
                "_meta": { "copy": { "headers": { "x-api-key": "plain-key-no-known-format" } } },
            } }),
        ]);

        let summary = scrubber().scrub(&mut recording);

        let text =
            serde_json::to_string(&recording.lines.iter().map(|line| &line.message).collect::<Vec<_>>()).unwrap();
        for hidden in ["Grace", "grace@example.com", "Navy", "plain-key-no-known-format"] {
            assert!(!text.contains(hidden), "{text}");
        }
        assert!(text.contains("Claude Max"), "{text}");
        assert_eq!(summary.replaced[ACCOUNT], 6);
        assert_eq!(summary.replaced[SECRET], 1);
    }

    #[test]
    fn a_user_named_like_a_placeholder_keeps_the_placeholders() {
        let scrubber = Scrubber::new(
            Path::new("/r"),
            &Machine {
                home: Some("/root".into()),
                user: Some("root".into()),
                host: None,
            },
        );
        let mut recording = recording(vec![json!("/r/a and /root/b by root, {root}")]);

        let summary = scrubber.scrub(&mut recording);

        assert_eq!(
            recording.lines[0].message,
            json!("{root}/a and {home}/b by {user}, {root}")
        );
        assert!(summary.warnings[0].contains("host name is unknown"), "{summary:?}");
    }

    #[test]
    fn a_short_name_is_left_with_a_warning() {
        let scrubber = Scrubber::new(
            Path::new("/r"),
            &Machine {
                home: None,
                user: Some("al".into()),
                host: Some("pc-of-al".into()),
            },
        );
        let mut recording = recording(vec![json!("al was on pc-of-al")]);

        let summary = scrubber.scrub(&mut recording);

        assert_eq!(recording.lines[0].message, json!("al was on {host}"));
        assert!(summary.to_string().contains("`al` is too short"), "{summary}");
    }
}
