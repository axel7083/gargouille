//! A connection's token from the login of the forge's own command-line tool (`gh`, `glab`): the
//! source kind says which program and what to ask it ([`LoginCli`]); here it is found on `PATH`
//! and run, once, when the user asks. Its configuration is never read nor written by Gargouille.

use std::collections::HashMap;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use gargouille_platform::ProgramPath;
use gargouille_source::LoginCli;

/// How long the tool may take to print a token. It may refresh an expired one over the network.
const TIMEOUT: Duration = Duration::from_secs(30);

/// How much of what the tool prints on its standard output is read: a token, with room.
const PRINTED_BYTES: usize = 64 * 1024;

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

/// Where the login tools are: each program looked up on `PATH` once, then remembered.
#[derive(Debug)]
pub struct LoginClis {
    programs: ProgramPath,
    found: HashMap<&'static str, Option<PathBuf>>,
}

impl LoginClis {
    /// Login tools looked up in `programs`.
    #[must_use]
    pub fn new(programs: ProgramPath) -> Self {
        Self {
            programs,
            found: HashMap::new(),
        }
    }

    /// `cli`, if its program is installed.
    pub fn find(&mut self, cli: LoginCli) -> Option<FoundLoginCli> {
        let programs = &self.programs;
        let path = self
            .found
            .entry(cli.program)
            .or_insert_with(|| programs.find(cli.program))
            .clone()?;
        Some(FoundLoginCli { cli, path })
    }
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
        let mut child = self
            .spawn()
            .map_err(|error| LoginCliError::Run(format!("{program}: {error}")))?;
        // Read on threads: a full pipe would stop the tool before it exits.
        let stdout = drain(child.stdout.take(), PRINTED_BYTES);
        let stderr = drain(child.stderr.take(), SAID_CHARS * 4);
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
        if printed.trim().is_empty() {
            return Err(LoginCliError::NoLogin { said: said() });
        }
        // Anything else than a token is never shown: it may hold one.
        token_of(&printed)
            .map(str::to_owned)
            .ok_or_else(|| LoginCliError::Run(format!("{program} printed something that is not a token")))
    }

    /// Starts the tool. Linux refuses to run a program while a file descriptor writing it is
    /// open somewhere, if only for an instant in a process forked meanwhile (the tool being
    /// updated, another thread starting a process): tried again briefly.
    fn spawn(&self) -> std::io::Result<std::process::Child> {
        let mut tries = 0;
        loop {
            let mut command = Command::new(&self.path);
            command
                .args(&self.cli.token_args)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            // The app has no console in a release build: without this, Windows opens a console
            // window for the tool.
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut command, crate::CREATE_NO_WINDOW);
            let spawned = command.spawn();
            match spawned {
                Err(error) if error.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 10 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(50));
                }
                spawned => return spawned,
            }
        }
    }
}

/// The token in what a tool printed: one word of printable characters.
fn token_of(printed: &str) -> Option<&str> {
    let token = printed.trim();
    (!token.is_empty() && !token.chars().any(|c| c.is_whitespace() || c.is_control())).then_some(token)
}

/// The first `limit` bytes of what `pipe` gives, read to its end on its own thread (a tool
/// blocked on a full pipe would never exit).
fn drain(pipe: Option<impl Read + Send + 'static>, limit: usize) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = (&mut pipe)
                .take(u64::try_from(limit).unwrap_or(u64::MAX))
                .read_to_end(&mut bytes);
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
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

    fn gh_cli(host: &str) -> LoginCli {
        LoginCli {
            program: "gh",
            token_args: ["auth", "token", "--hostname", host].map(str::to_owned).to_vec(),
        }
    }

    fn gh(dir: &TempDir) -> Option<FoundLoginCli> {
        LoginClis::new(ProgramPath::new(dir.0.as_os_str(), None)).find(gh_cli("github.com"))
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
    fn a_token_is_one_word_of_printable_characters() {
        assert_eq!(token_of("  gho_t0ken\n"), Some("gho_t0ken"));
        assert_eq!(token_of("Logged in as me"), None);
        assert_eq!(
            token_of("\u{1b}[0mgho_t0ken"),
            None,
            "an escape sequence is not a token"
        );
        assert_eq!(token_of("gho\0t0ken"), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_tool_printing_control_characters_is_not_believed() {
        let dir = TempDir::new();
        fake_cli(&dir, r"printf '\033[0mgho_t0ken\n'", "");
        assert!(matches!(gh(&dir).unwrap().read_token(), Err(LoginCliError::Run(_))));
    }

    #[test]
    fn what_a_tool_prints_is_kept_bounded_and_read_to_the_end() {
        let pipe = std::io::Cursor::new(vec![b'x'; 100_000]);
        assert_eq!(drain(Some(pipe), 64).join().unwrap(), vec![b'x'; 64]);
    }

    #[test]
    fn a_login_tool_is_looked_up_once() {
        let dir = TempDir::new();
        fake_cli(&dir, "exit 0", "exit /b 0");
        let mut clis = LoginClis::new(ProgramPath::new(dir.0.as_os_str(), None));
        assert!(clis.find(gh_cli("github.com")).is_some());
        std::fs::remove_dir_all(&dir.0).unwrap();
        // Another host, the same program: not looked up again (on each key typed in an address).
        let found = clis.find(gh_cli("ghe.acme.com")).expect("remembered");
        assert_eq!(found.cli.token_args, ["auth", "token", "--hostname", "ghe.acme.com"]);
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
