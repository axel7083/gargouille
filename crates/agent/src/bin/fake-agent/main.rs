//! A fake coding agent speaking ACP on its standard input and output, for the tests: no model, no
//! network. What it does is in `agent.rs`. `fake-agent sleep` only sleeps: the process the agent
//! starts for the prompt `spawn`.
//!
//! `fake-agent [--sign-in <file>] [--logout] [--ask-at-initialize | --fail-initialize]
//! [--ask-at-new-session] [--config-options] [--update-after-config | --crash-on-set-config]`:
//! sessions need signing in, which writes `file` (so it lasts across processes); `--logout`
//! advertises signing out, which removes it; `--ask-at-initialize` asks a question while
//! initialising, `--fail-initialize` too, then fails to initialise; `--ask-at-new-session` asks
//! one about each new session as soon as it is opened; `--config-options` gives sessions config
//! options; `--update-after-config` changes one right after answering `session/new` or
//! `session/set_config_option`; `--crash-on-set-config` exits at `session/set_config_option`.
//!
//! `[--state <file>] [--resume] [--list] [--close] [--delete] [--system-prompt]
//! [--additional-directories] [--pid-file <file>]`: its sessions are kept in `file`, so another
//! process resumes, lists and deletes them; it advertises `session/resume`, `session/list` (two
//! per page), `session/close`, `session/delete`, `systemPrompt` and `additionalDirectories`;
//! `--pid-file` appends its process id to `file` when it starts.
//!
//! `[--image] [--audio] [--embedded-context]`: it advertises them in prompts
//! (`promptCapabilities`); a prompt holding what it did not advertise is refused `-32602`.
//!
//! `[--auth-status <json>] [--auth-status-update <json>] [--providers <json>]
//! [--fail-provider-set <message> | --hang-provider-set] [--unadvertised] [--asked <file>]`: it
//! advertises and answers `auth/status` with `json`, tells the second `json`
//! (`auth/status_update`) at the prompt `sign-in-changed`, advertises and lists the providers of
//! `json` (a list), fails `providers/set` with `message` or never answers it, or answers them all
//! without advertising them; `--asked` appends each of these requests to `file` (`auth.rs`).
//!
//! `[--subagents-at-resume]`: resuming a session announces its sub-agents again (see the
//! prompt `subagents`).
//!
//! `[--protocol 2]`: it speaks ACP v2 too, to a client asking for it (`v2.rs`); without it, v1
//! only (a client asking for v2 is answered 1). `--initialize-answer <json>` answers
//! `initialize` with `json` (`{"result": …}` or `{"error": …}`) and nothing else.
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
        flags => {
            let Some((options, pid_file)) = options(flags) else {
                eprintln!(
                    "usage: fake-agent [sleep | --replay <recording> [--pace recorded] | [--sign-in <file>] [--logout] [--ask-at-initialize | --fail-initialize] [--ask-at-new-session] [--config-options] [--update-after-config | --crash-on-set-config] [--state <file>] [--resume] [--list] [--close] [--delete] [--system-prompt] [--additional-directories] [--image] [--audio] [--embedded-context] [--subagents-at-resume] [--auth-status <json>] [--auth-status-update <json>] [--providers <json>] [--fail-provider-set <message> | --hang-provider-set] [--unadvertised] [--asked <file>] [--prompts-to <file>] [--protocol 2 | --initialize-answer <json>] [--pid-file <file>]]"
                );
                return ExitCode::from(2);
            };
            if let Some(file) = pid_file {
                use std::io::Write as _;
                let written = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&file)
                    .and_then(|mut file| writeln!(file, "{}", std::process::id()));
                if let Err(error) = written {
                    eprintln!("fake-agent: cannot write {}: {error}", file.display());
                    return ExitCode::FAILURE;
                }
            }
            match agent::serve(tokio::io::stdin(), tokio::io::stdout(), options).await {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("fake-agent: {error}");
                    ExitCode::FAILURE
                }
            }
        }
    }
}

/// `[--sign-in <file>] [--logout] [--ask-at-initialize] [--fail-initialize]
/// [--ask-at-new-session] [--config-options] [--update-after-config | --crash-on-set-config]
/// [--state <file>] [--resume] [--list] [--close] [--delete] [--system-prompt]
/// [--additional-directories] [--image] [--audio] [--embedded-context] [--subagents-at-resume]
/// [--auth-status <json>] [--auth-status-update <json>] [--providers <json>]
/// [--fail-provider-set <message> | --hang-provider-set] [--unadvertised] [--asked <file>]
/// [--prompts-to <file>]
/// [--protocol 2 | --initialize-answer <json>] [--pid-file <file>]`, with
/// the pid file apart; `None` for anything
/// else.
#[allow(clippy::too_many_lines, reason = "one arm per flag")]
fn options(mut flags: &[&str]) -> Option<(agent::Options, Option<std::path::PathBuf>)> {
    let mut options = agent::Options {
        exits: true,
        ..agent::Options::default()
    };
    let mut pid_file = None;
    loop {
        flags = match flags {
            [] => return Some((options, pid_file)),
            ["--state", file, rest @ ..] => {
                options.state = Some((*file).into());
                rest
            }
            ["--pid-file", file, rest @ ..] => {
                pid_file = Some((*file).into());
                rest
            }
            ["--resume", rest @ ..] => {
                options.sessions.resume = true;
                rest
            }
            ["--list", rest @ ..] => {
                options.sessions.list = true;
                rest
            }
            ["--close", rest @ ..] => {
                options.closed = Some(std::sync::Arc::default());
                rest
            }
            ["--delete", rest @ ..] => {
                options.sessions.delete = true;
                rest
            }
            ["--system-prompt", rest @ ..] => {
                options.sessions.system_prompt = true;
                rest
            }
            ["--image", rest @ ..] => {
                options.prompt.image = true;
                rest
            }
            ["--audio", rest @ ..] => {
                options.prompt.audio = true;
                rest
            }
            ["--embedded-context", rest @ ..] => {
                options.prompt.embedded_context = true;
                rest
            }
            ["--subagents-at-resume", rest @ ..] => {
                options.subagents_at_resume = true;
                rest
            }
            ["--additional-directories", rest @ ..] => {
                options.sessions.additional_directories = true;
                rest
            }
            ["--sign-in", file, rest @ ..] => {
                options.sign_in = Some((*file).into());
                rest
            }
            ["--logout", rest @ ..] => {
                options.logout = true;
                rest
            }
            ["--ask-at-initialize", rest @ ..] => {
                options.at_initialize = agent::AtInitialize::Ask;
                rest
            }
            ["--ask-at-new-session", rest @ ..] => {
                options.ask_at_new_session = true;
                rest
            }
            ["--config-options", rest @ ..] => {
                options.session_config = Some(agent::FakeConfig::default());
                rest
            }
            ["--update-after-config", rest @ ..] => {
                options.at_config = agent::AtConfig::AnswerThenUpdate;
                rest
            }
            ["--crash-on-set-config", rest @ ..] => {
                options.at_config = agent::AtConfig::Crash;
                rest
            }
            ["--protocol", "2", rest @ ..] => {
                options.speaks = agent::Speaks::V1AndV2;
                rest
            }
            ["--initialize-answer", answer, rest @ ..] => {
                options.speaks = agent::Speaks::Answers(serde_json::from_str(answer).ok()?);
                rest
            }
            ["--auth-status", json, rest @ ..] => {
                options.auth.status = Some(serde_json::from_str(json).ok()?);
                rest
            }
            ["--auth-status-update", json, rest @ ..] => {
                options.auth.status_update = Some(serde_json::from_str(json).ok()?);
                rest
            }
            ["--providers", json, rest @ ..] => {
                options.auth.providers = Some(serde_json::from_str(json).ok()?);
                rest
            }
            ["--fail-provider-set", message, rest @ ..] => {
                options.auth.set_fails = Some((*message).to_owned());
                rest
            }
            ["--asked", file, rest @ ..] => {
                options.auth.asked_file = Some(file.into());
                rest
            }
            ["--prompts-to", file, rest @ ..] => {
                options.prompts_to = Some(file.into());
                rest
            }
            ["--hang-provider-set", rest @ ..] => {
                options.auth.set_hangs = true;
                rest
            }
            ["--unadvertised", rest @ ..] => {
                options.auth.unadvertised = true;
                rest
            }
            ["--fail-initialize", rest @ ..] => {
                options.at_initialize = agent::AtInitialize::AskThenFail;
                rest
            }
            _ => return None,
        };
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
