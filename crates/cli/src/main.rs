//! `gargouille-cli`: Gargouille's backend from a terminal, for people who only want their
//! notifications filtered. The desktop app uses the same engine, never this binary.

mod commands;
mod output;
#[cfg(test)]
mod tests;

use std::io::IsTerminal as _;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::Context as _;
use clap::Parser as _;
use futures::future::BoxFuture;
use gargouille_engine::TokenStore;
use gargouille_platform::{AppIdentity, Keychain, Paths};

use crate::commands::{Cli, Env, SecretStore};

fn main() -> ExitCode {
    let cli = Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .with_max_level(if cli.verbose {
            tracing::Level::DEBUG
        } else {
            tracing::Level::WARN
        })
        .init();

    let outcome = env().and_then(|env| {
        commands::run(
            cli.command,
            &env,
            &mut std::io::stdout().lock(),
            &mut std::io::stderr().lock(),
        )
    });
    match outcome {
        Ok(code) => code,
        Err(error) => {
            // Errors may quote a forge's message.
            eprintln!("error: {}", output::clean(&format!("{error:#}")));
            ExitCode::FAILURE
        }
    }
}

fn env() -> anyhow::Result<Env> {
    let app = AppIdentity::GARGOUILLE;
    let paths = Paths::detect(&app).context("cannot find the home directory")?;
    Ok(Env {
        paths,
        secrets: Arc::new(SystemSecrets(Keychain::new(&app))),
        kinds: vec![
            Arc::new(gargouille_github::GitHub),
            Arc::new(gargouille_gitlab::GitLab),
            Arc::new(gargouille_jira::Jira),
        ],
        stdin: Box::new(|| {
            let stdin = std::io::stdin();
            if stdin.is_terminal() {
                return Ok(None);
            }
            std::io::read_to_string(stdin).map(Some)
        }),
    })
}

/// The system keychain, read by the engine and written by `connections add`.
struct SystemSecrets(Keychain);

impl TokenStore for SystemSecrets {
    fn get<'a>(&'a self, account: &'a str) -> BoxFuture<'a, gargouille_engine::Result<Option<String>>> {
        TokenStore::get(&self.0, account)
    }
}

impl SecretStore for SystemSecrets {
    fn set<'a>(&'a self, account: &'a str, secret: &'a str) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async move { Ok(self.0.set(account, secret).await?) })
    }
}
