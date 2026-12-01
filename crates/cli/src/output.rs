//! What the commands print: plain text, one line per thing, stable enough to grep.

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
    writeln!(out, "{connection}: signed in as {}{scopes}, {write}", account.login)
}

pub fn inbox(out: &mut dyn Write, rows: &[InboxRow]) -> io::Result<()> {
    if rows.is_empty() {
        return writeln!(out, "Nothing here.");
    }
    let key_width = rows.iter().map(|row| row.item.key.to_string().len()).max().unwrap_or(0);
    for row in rows {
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
            "{care:9} {:key_width$}  {}  ({})",
            row.item.key.to_string(),
            row.item.title,
            notes.join(", ")
        )?;
    }
    Ok(())
}

pub fn status(out: &mut dyn Write, status: &Status) -> io::Result<()> {
    for (id, connection) in &status.connections {
        if let Some(error) = &connection.error {
            writeln!(out, "{id}: {error}")?;
        } else if let Some(quota) = connection.quota {
            writeln!(out, "{id}: {} of {} requests left", quota.remaining, quota.limit)?;
        }
    }
    for (id, feed) in &status.feeds {
        match &feed.error {
            Some(error) => writeln!(out, "{id}: {error}")?,
            None => writeln!(out, "{id}: read")?,
        }
    }
    if status.feeds.is_empty() {
        writeln!(out, "No feeds to read.")?;
    }
    Ok(())
}

pub fn notification(out: &mut dyn Write, notification: &Notification) -> io::Result<()> {
    writeln!(
        out,
        "{}  {}  {}",
        notification.key, notification.title, notification.url
    )
}
