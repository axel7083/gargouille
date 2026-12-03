//! A fake coding agent speaking ACP on its standard input and output, for the tests: no model, no
//! network. What it does is in `agent.rs`. `fake-agent sleep` only sleeps: the process the agent
//! starts for the prompt `spawn`.
//!
//! `fake-agent --replay <recording> [--pace recorded]` plays a recorded agent instead
//! (`gargouille_agent::replay`, built with the `test-support` feature, as the tests are): a client
//! sending something else than recorded ends it, with the difference on its standard error and a
//! failure status.

mod agent;

use std::process::ExitCode;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["sleep"] => {
            tokio::time::sleep(std::time::Duration::from_secs(3600)).await;
            ExitCode::SUCCESS
        }
        #[cfg(feature = "test-support")]
        ["--replay", path, pace @ ..] => replay(path, pace).await,
        #[cfg(not(feature = "test-support"))]
        ["--replay", ..] => {
            eprintln!("fake-agent was built without the `test-support` feature: no replay");
            ExitCode::from(2)
        }
        [] => match agent::serve(tokio::io::stdin(), tokio::io::stdout(), agent::Options::default()).await {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("fake-agent: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("usage: fake-agent [sleep | --replay <recording> [--pace recorded]]");
            ExitCode::from(2)
        }
    }
}

#[cfg(feature = "test-support")]
async fn replay(path: &str, pace: &[&str]) -> ExitCode {
    use gargouille_agent::replay::{Pace, Replay};

    let pace = match pace {
        [] => Pace::Instant,
        ["--pace", "recorded"] => Pace::Recorded,
        _ => {
            eprintln!("usage: fake-agent --replay <recording> [--pace recorded]");
            return ExitCode::from(2);
        }
    };
    let played = match Replay::from_file(std::path::Path::new(path)) {
        Ok(replay) => replay.pace(pace).serve(tokio::io::stdin(), tokio::io::stdout()).await,
        Err(error) => Err(error),
    };
    match played {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("fake-agent --replay {path}: {error}");
            ExitCode::FAILURE
        }
    }
}
