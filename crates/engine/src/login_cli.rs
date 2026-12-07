//! A connection's token from the login of the forge's own command-line tool (`gh`, `glab`): the
//! source kind says which program and what to ask it ([`LoginCli`]); here it is found on `PATH`
//! and run, once, when the user asks. Its configuration is never read nor written by Gargouille.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use gargouille_platform::ProgramPath;
use gargouille_source::LoginCli;

/// How long the tool may take to print a token. It may refresh an expired one over the network.
const TIMEOUT: Duration = Duration::from_secs(30);

/// How many characters of what the tool says on its standard error are kept for an error.
const SAID_CHARS: usize = 1024;

/// A login tool found on `PATH`, ready to ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundLoginCli {
    cli: LoginCli,
    path: PathBuf,
}

/// Why the tool gave no token.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LoginCliError {
    /// It has no login for the host: it printed nothing, or failed saying `said`.
    #[error("no login{}", if .said.is_empty() { String::new() } else { format!(": {said}") })]
    NoLogin {
        /// What it said on its standard error, bounded.
        said: String,
    },
    /// It could not be run, or did not answer in time.
    #[error("{0}")]
    Run(String),
}

/// `cli`, if its program is in `programs`.
#[must_use]
pub fn find_login_cli(cli: LoginCli, programs: &ProgramPath) -> Option<FoundLoginCli> {
    let path = programs.find(cli.program)?;
    Some(FoundLoginCli { cli, path })
}

impl FoundLoginCli {
    /// The program's name: `gh`.
    #[must_use]
    pub fn program(&self) -> &'static str {
        self.cli.program
    }

    /// Asks the tool for its token. Blocks until it answers: never on the UI thread.
    ///
    /// # Errors
    ///
    /// When it has no login for the host, cannot be run, or does not answer in time.
    pub fn read_token(&self) -> Result<String, LoginCliError> {
        self.read_token_within(TIMEOUT)
    }

    fn read_token_within(&self, timeout: Duration) -> Result<String, LoginCliError> {
        let program = self.cli.program;
        let mut child = Command::new(&self.path)
            .args(&self.cli.token_args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| LoginCliError::Run(format!("{program}: {error}")))?;
        // Read on threads: a full pipe would stop the tool before it exits.
        let stdout = drain(child.stdout.take());
        let stderr = drain(child.stderr.take());
        let deadline = Instant::now() + timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(LoginCliError::Run(format!("{program} did not answer in time")));
                }
                Err(error) => return Err(LoginCliError::Run(format!("{program}: {error}"))),
            }
        };
        let said = || {
            let said = String::from_utf8_lossy(&stderr.join().unwrap_or_default())
                .trim()
                .to_owned();
            said.chars().take(SAID_CHARS).collect::<String>()
        };
        if !status.success() {
            return Err(LoginCliError::NoLogin { said: said() });
        }
        let printed = String::from_utf8(stdout.join().unwrap_or_default())
            .map_err(|_| LoginCliError::Run(format!("{program} printed something that is not a token")))?;
        let token = printed.trim();
        if token.is_empty() {
            return Err(LoginCliError::NoLogin { said: said() });
        }
        // A token is one word; anything else is not one, and is never shown (it may hold one).
        if token.chars().any(char::is_whitespace) {
            return Err(LoginCliError::Run(format!(
                "{program} printed something that is not a token"
            )));
        }
        Ok(token.to_owned())
    }
}

/// Everything `pipe` gives until it closes, read on its own thread.
fn drain(pipe: Option<impl std::io::Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut bytes);
        }
        bytes
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;

    /// A fake `gh` in `dir`: `unix` and `windows` are its script's body.
    fn fake_cli(dir: &TempDir, unix: &str, windows: &str) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let path = dir.0.join("gh");
            std::fs::write(&path, format!("#!/bin/sh\n{unix}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        #[cfg(windows)]
        std::fs::write(dir.0.join("gh.cmd"), format!("@echo off\r\n{windows}\r\n")).unwrap();
        let _ = (unix, windows);
    }

    fn gh(dir: &TempDir) -> Option<FoundLoginCli> {
        let cli = LoginCli {
            program: "gh",
            token_args: ["auth", "token", "--hostname", "github.com"]
                .map(str::to_owned)
                .to_vec(),
        };
        find_login_cli(cli, &ProgramPath::new(dir.0.as_os_str(), None))
    }

    #[test]
    fn a_login_tool_is_offered_only_when_it_is_on_the_path() {
        let dir = TempDir::new();
        assert_eq!(gh(&dir), None);
        fake_cli(&dir, "exit 0", "exit /b 0");
        assert_eq!(gh(&dir).map(|cli| cli.program()), Some("gh"));
    }

    #[test]
    fn the_token_is_what_the_tool_prints_for_the_host() {
        let dir = TempDir::new();
        fake_cli(
            &dir,
            r#"[ "$*" = "auth token --hostname github.com" ] && echo "  gho_t0ken  ""#,
            r#"if "%*"=="auth token --hostname github.com" echo gho_t0ken"#,
        );
        assert_eq!(gh(&dir).unwrap().read_token().as_deref(), Ok("gho_t0ken"));
    }

    #[test]
    fn a_tool_printing_nothing_has_no_login() {
        let dir = TempDir::new();
        fake_cli(&dir, "exit 0", "exit /b 0");
        assert_eq!(
            gh(&dir).unwrap().read_token(),
            Err(LoginCliError::NoLogin { said: String::new() })
        );
    }

    #[test]
    fn a_failing_tool_has_no_login_and_says_why() {
        let dir = TempDir::new();
        fake_cli(
            &dir,
            "echo 'no oauth token found for github.com' >&2; exit 1",
            "echo no oauth token found for github.com 1>&2\r\nexit /b 1",
        );
        assert_eq!(
            gh(&dir).unwrap().read_token(),
            Err(LoginCliError::NoLogin {
                said: "no oauth token found for github.com".into()
            })
        );
    }

    #[test]
    fn a_tool_printing_more_than_a_token_is_not_believed() {
        let dir = TempDir::new();
        fake_cli(&dir, "echo 'Logged in as me'", "echo Logged in as me");
        assert!(matches!(gh(&dir).unwrap().read_token(), Err(LoginCliError::Run(_))));
    }

    #[test]
    fn a_tool_that_does_not_answer_is_given_up() {
        let dir = TempDir::new();
        fake_cli(&dir, "exec sleep 10", "ping -n 11 127.0.0.1 >nul");
        let started = Instant::now();
        let read = gh(&dir).unwrap().read_token_within(Duration::from_millis(300));
        assert!(matches!(read, Err(LoginCliError::Run(_))), "{read:?}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
