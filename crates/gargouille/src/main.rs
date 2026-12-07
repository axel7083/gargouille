//! Starts Gargouille.

use std::io::IsTerminal as _;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Gargouille: a workbench for the notifications of GitHub, GitLab and Jira.
#[derive(Debug, Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Checks for a newer version; installs it with --yes.
    Update {
        /// Install the newer version.
        #[arg(long)]
        yes: bool,
        /// Print the update channel (key id, endpoint) and how this copy was installed.
        #[arg(long, conflicts_with = "yes")]
        info: bool,
    },
}

fn main() -> ExitCode {
    if let Some(Command::Update { yes, info }) = Cli::parse().command {
        return match gargouille::update::run(yes, info) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("error: {error:#}");
                ExitCode::FAILURE
            }
        };
    }
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_ansi(std::io::stderr().is_terminal())
        .init();

    gpui_kit::application().with_assets(gargouille_ui::Assets).run(|cx| {
        // The event loop may never hand control back (macOS ends the process itself): a start that
        // fails exits here, with a failure.
        let fail = |error: anyhow::Error| -> ! {
            tracing::error!("cannot start: {error:#}");
            std::process::exit(1);
        };
        let opening = match gargouille::init(cx).and_then(|()| gargouille::Setup::detect()) {
            Ok(setup) => gargouille::open_main_window(std::sync::Arc::new(setup), cx),
            Err(error) => fail(error),
        };
        // The window opens asynchronously.
        #[allow(
            clippy::disallowed_methods,
            reason = "one-shot: the app's start, which owns nothing to hold it"
        )]
        cx.spawn(async move |_| match opening.await {
            Ok(_) => tracing::info!("window opened"),
            Err(error) => fail(error),
        })
        .detach();
    });
    ExitCode::SUCCESS
}
