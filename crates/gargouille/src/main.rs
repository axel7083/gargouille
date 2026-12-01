//! Starts Gargouille.

use std::io::IsTerminal as _;

use clap::Parser;

/// Gargouille: a workbench for the notifications of GitHub, GitLab and Jira.
#[derive(Debug, Parser)]
#[command(version)]
struct Cli {}

fn main() {
    Cli::parse();
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();

    gpui_kit::application().with_assets(gpui_kit::assets::Assets).run(|cx| {
        let opened = gargouille::init(cx).and_then(|()| gargouille::open_main_window(cx));
        match opened {
            Ok(_) => tracing::info!("window opened"),
            Err(error) => {
                tracing::error!("cannot start: {error:#}");
                cx.quit();
            }
        }
    });
}
