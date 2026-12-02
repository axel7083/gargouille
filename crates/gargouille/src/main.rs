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
        let engine = gargouille::start_engine().map_err(|error| {
            tracing::error!("cannot start the engine: {error:#}");
            format!("{error:#}")
        });
        let opened = gargouille::init(cx).and_then(|()| gargouille::open_main_window(engine, cx));
        match opened {
            Ok(_) => tracing::info!("window opened"),
            Err(error) => {
                tracing::error!("cannot start: {error:#}");
                // The event loop may never hand control back (macOS ends the process itself):
                // exit here, with a failure.
                std::process::exit(1);
            }
        }
    });
    ExitCode::SUCCESS
}
