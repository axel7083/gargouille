//! What the commands print: plain text, one line per thing, stable enough to grep.
//!
//! Titles, logins, URLs and error messages come from forges, written by anyone who can open an
//! issue: they are [`clean`]ed before they reach a terminal, so they cannot move the cursor,
//! rewrite the screen, set the clipboard or forge another line.

use std::io::{self, Write};
use std::path::Path;

use gargouille_engine::{InboxRow, Notification, Status};
use gargouille_model::Care;
use gargouille_source::Account;

/// A connection as `connections list` prints it.
pub struct ConnectionRow<'a> {
    pub id: &'a str,
    pub kind: &'a str,
    pub url: &'a str,
    pub token: &'a str,
    pub feeds: Vec<&'a str>,
}

pub fn connections(out: &mut dyn Write, rows: &[ConnectionRow<'_>], file: &Path) -> io::Result<()> {
    if rows.is_empty() {
        return writeln!(
            out,
            "No connections yet ({}). Add one with `gargouille-cli connections add`.",
            file.display()
        );
    }
    let id_width = rows.iter().map(|row| row.id.len()).max().unwrap_or(0);
    for row in rows {
        let feeds = if row.feeds.is_empty() {
            "no feeds".to_owned()
        } else {
            row.feeds.join(", ")
        };
        writeln!(
            out,
            "{:id_width$}  {}  {}  {}; {feeds}",
            row.id, row.kind, row.url, row.token
        )?;
    }
    Ok(())
}

pub fn account(out: &mut dyn Write, connection: &str, account: &Account) -> io::Result<()> {
    let scopes = if account.scopes.is_empty() {
        String::new()
    } else {
        format!(" (scopes: {})", account.scopes.join(", "))
    };
    let write = if account.can_write { "can write" } else { "read only" };
    writeln!(
        out,
        "{connection}: signed in as {}{}, {write}",
        clean(&account.login),
        clean(&scopes)
    )
}

pub fn inbox(out: &mut dyn Write, rows: &[InboxRow]) -> io::Result<()> {
    if rows.is_empty() {
        return writeln!(out, "Nothing here.");
    }
    let keys: Vec<String> = rows.iter().map(|row| clean(&row.item.key.to_string())).collect();
    let key_width = keys.iter().map(|key| key.chars().count()).max().unwrap_or(0);
    for (row, key) in rows.iter().zip(keys) {
        let care = match row.care {
            Care::NeedsMe => "needs me",
            Care::Later => "later",
            Care::Dismissed => "dismissed",
        };
        let mut notes = Vec::new();
        if let Some(reason) = row.reason {
            notes.push(reason.as_str().replace('_', " "));
        }
        notes.push(row.item.state.as_str().to_owned());
        if row.done {
            notes.push("done".to_owned());
        }
        writeln!(
            out,
            "{care:9} {key:key_width$}  {}  ({})",
            clean(&row.item.title),
            notes.join(", ")
        )?;
    }
    Ok(())
}

/// Where syncing stands: what was read on `out`, what could not be on `err`.
pub fn status(out: &mut dyn Write, err: &mut dyn Write, status: &Status) -> io::Result<()> {
    for (id, connection) in &status.connections {
        if connection.error.is_none()
            && let Some(quota) = connection.quota
        {
            writeln!(out, "{id}: {} of {} requests left", quota.remaining, quota.limit)?;
        }
    }
    for (id, feed) in &status.feeds {
        if feed.error.is_none() {
            writeln!(out, "{id}: read")?;
        }
    }
    if status.feeds.is_empty() {
        writeln!(out, "No feeds to read.")?;
    }
    problems(err, status)
}

/// What could not be read, one line each.
pub fn problems(err: &mut dyn Write, status: &Status) -> io::Result<()> {
    for line in problem_lines(status) {
        writeln!(err, "{line}")?;
    }
    Ok(())
}

/// What could not be read, as lines: connections, then feeds.
pub fn problem_lines(status: &Status) -> Vec<String> {
    let connections = status
        .connections
        .iter()
        .filter_map(|(id, connection)| Some(format!("{id}: {}", clean(connection.error.as_deref()?))));
    let feeds = status
        .feeds
        .iter()
        .filter_map(|(id, feed)| Some(format!("{id}: {}", clean(feed.error.as_deref()?))));
    connections.chain(feeds).collect()
}

pub fn notification(out: &mut dyn Write, notification: &Notification) -> io::Result<()> {
    writeln!(
        out,
        "{}  {}  {}",
        clean(&notification.key.to_string()),
        clean(&notification.title),
        clean(&notification.url)
    )
}

/// `text` safe for a terminal: control characters (escape sequences, carriage returns, line
/// breaks…) and the characters that reorder text on screen become `�`.
pub fn clean(text: &str) -> String {
    text.chars()
        .map(|c| {
            let reorders = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}');
            if c.is_control() || reorders { '\u{fffd}' } else { c }
        })
        .collect()
}

/// `text` safe in a notification body, which some daemons read as markup.
pub fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
