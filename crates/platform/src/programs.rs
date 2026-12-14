//! Finding a program the way a shell would: a path as given, a name on `PATH` (on Windows, with
//! the extensions of `PATHEXT`), the user's login shell's `PATH` first.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError, RwLock};
#[cfg(unix)]
use std::time::Duration;

/// How long the login shell may take to say its `PATH`.
#[cfg(unix)]
const LOGIN_SHELL_WAIT: Duration = Duration::from_secs(3);

/// Around the `PATH` the login shell prints: what its start-up files print besides is left out.
#[cfg(unix)]
const MARK: &str = "__GARGOUILLE_PATH__";

/// Where programs are looked up: the directories of a `PATH` value, and on Windows the extensions
/// of a `PATHEXT` value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramPath {
    path: OsString,
    extensions: Vec<String>,
}

/// What Windows tries when `PATHEXT` is not set.
#[cfg(windows)]
const DEFAULT_PATHEXT: &str = ".COM;.EXE;.BAT;.CMD";

impl ProgramPath {
    /// This process's `PATH` (and `PATHEXT` on Windows).
    #[must_use]
    pub fn from_env() -> Self {
        #[expect(clippy::disallowed_methods, reason = "the platform crate reads the environment")]
        let path = std::env::var_os("PATH").unwrap_or_default();
        #[cfg(windows)]
        #[expect(clippy::disallowed_methods, reason = "the platform crate reads the environment")]
        let pathext = std::env::var_os("PATHEXT");
        #[cfg(not(windows))]
        let pathext: Option<OsString> = None;
        Self::new(path, pathext.as_deref())
    }

    /// `path`, a `PATH` value; `pathext`, a `PATHEXT` value, used on Windows only.
    pub fn new(path: impl Into<OsString>, pathext: Option<&OsStr>) -> Self {
        #[cfg(windows)]
        let extensions = pathext
            .map_or_else(
                || DEFAULT_PATHEXT.to_owned(),
                |pathext| pathext.to_string_lossy().into_owned(),
            )
            .split(';')
            .filter(|extension| !extension.is_empty())
            .map(str::to_owned)
            .collect();
        #[cfg(not(windows))]
        let extensions = {
            let _ = pathext;
            Vec::new()
        };
        Self {
            path: path.into(),
            extensions,
        }
    }

    /// The `PATH` value it looks in.
    #[must_use]
    pub fn path(&self) -> &OsStr {
        &self.path
    }

    /// `path` instead of its `PATH` value, its extensions kept.
    pub(crate) fn with_path(&self, path: OsString) -> Self {
        Self {
            path,
            extensions: self.extensions.clone(),
        }
    }

    /// Where `program` is: `program` itself when it is a path (made absolute), else the first
    /// match in the directories. `None` when it is not there, or not executable. On Windows, a
    /// name or path without one of `PATHEXT`'s extensions is tried with each of them, as
    /// `cmd.exe` does: `…\npm\claude` finds `…\npm\claude.cmd`.
    #[must_use]
    pub fn find(&self, program: &str) -> Option<PathBuf> {
        let given = Path::new(program);
        if program.is_empty() {
            return None;
        }
        if given.is_absolute() || given.components().count() > 1 {
            return self.candidate(given).and_then(|found| std::path::absolute(found).ok());
        }
        std::env::split_paths(&self.path)
            .filter(|dir| !dir.as_os_str().is_empty())
            .find_map(|dir| self.candidate(&dir.join(given)))
    }

    /// `path` if it is a program as named; on Windows, else `path` with each extension.
    fn candidate(&self, path: &Path) -> Option<PathBuf> {
        if self.runs_as_named(path) && is_program(path) {
            return Some(path.to_owned());
        }
        self.startable().find_map(|extension| {
            let mut with = path.as_os_str().to_owned();
            with.push(extension);
            let with = PathBuf::from(with);
            is_program(&with).then_some(with)
        })
    }

    /// Whether `path` can run as named: always without `PATHEXT` (Unix); with it (Windows), only
    /// with one of its startable extensions, whatever their case. Windows runs no file without
    /// one: npm's `claude`, a `sh` script beside `claude.cmd`, is not a program there.
    fn runs_as_named(&self, path: &Path) -> bool {
        if self.extensions.is_empty() {
            return true;
        }
        path.extension().is_some_and(|extension| {
            let extension = extension.to_string_lossy();
            self.startable()
                .any(|known| known.trim_start_matches('.').eq_ignore_ascii_case(&extension))
        })
    }

    /// `PATHEXT`'s extensions a process can start: `.com` and `.exe`, and `.bat` and `.cmd` (std
    /// runs them through `cmd.exe`). `cmd.exe` opens the others (`.js`, `.vbs`, `.msc`…) through
    /// their file association, which starting a process does not.
    fn startable(&self) -> impl Iterator<Item = &String> {
        self.extensions.iter().filter(|extension| {
            let extension = extension.trim_start_matches('.');
            ["com", "exe", "bat", "cmd"]
                .iter()
                .any(|startable| extension.eq_ignore_ascii_case(startable))
        })
    }
}

/// Where programs are, for the whole app: the user's login shell's `PATH`, resolved once off the
/// UI thread and kept, read again when asked ([`Programs::refresh`]). Programs are looked up in it
/// and agents start with it, so what Settings finds is what a session starts. Cloned, it is the
/// same: every holder sees a refresh.
#[derive(Clone)]
pub struct Programs {
    shared: Arc<Shared>,
}

struct Shared {
    current: RwLock<ProgramPath>,
    /// Where a refresh reads the `PATH` again.
    source: Source,
    /// Set once the first resolution is in.
    resolved: Mutex<bool>,
    changed: Condvar,
}

/// Where a refresh reads the `PATH` again.
enum Source {
    /// Nowhere: it stays as given (tests; a Unix without `$SHELL`; a system with neither a
    /// login shell nor a registry).
    Fixed,
    /// The user's login shell, which says the `PATH` its start-up files set.
    #[cfg(unix)]
    LoginShell(OsString),
    /// What the user's environment says now (Windows: the registry, [`registry_path`]), `None`
    /// when it cannot be read; a reader of the tests' own in tests, on every platform.
    #[cfg(any(windows, test))]
    Environment(Box<dyn Fn() -> Option<OsString> + Send + Sync>),
}

impl Shared {
    /// Always `path`, resolved: no login shell to ask.
    fn fixed(path: ProgramPath) -> Self {
        Self {
            current: RwLock::new(path),
            source: Source::Fixed,
            resolved: Mutex::new(true),
            changed: Condvar::new(),
        }
    }
}

impl std::fmt::Debug for Programs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Programs")
            .field("current", &self.current())
            .finish_non_exhaustive()
    }
}

impl Programs {
    /// The user's login shell's (`$SHELL`), resolved on a thread of its own from now on: until it
    /// is in, this process's `PATH`. Without a `$SHELL`, this process's for good.
    #[cfg(unix)]
    #[must_use]
    pub fn login_shell() -> Self {
        Self::asking_login_shell().unwrap_or_else(|| Self::fixed(ProgramPath::from_env()))
    }

    /// This process's `PATH` (and `PATHEXT`), read again from the user's environment in the
    /// registry on each [`Programs::refresh`]: an installer writes its directory there, which a
    /// running process never sees.
    #[cfg(windows)]
    #[must_use]
    pub fn login_shell() -> Self {
        Self::reading(ProgramPath::from_env(), Box::new(registry_path))
    }

    /// This process's `PATH`, for good: neither a login shell nor a registry to ask.
    #[cfg(not(any(unix, windows)))]
    #[must_use]
    pub fn login_shell() -> Self {
        Self::fixed(ProgramPath::from_env())
    }

    /// `path`, and on each [`Programs::refresh`] what `read` says, when it says something.
    #[cfg(any(windows, test))]
    fn reading(path: ProgramPath, read: Box<dyn Fn() -> Option<OsString> + Send + Sync>) -> Self {
        Self {
            shared: Arc::new(Shared {
                source: Source::Environment(read),
                ..Shared::fixed(path)
            }),
        }
    }

    /// This process's `PATH` until `$SHELL` says its own, asked on a thread of its own from now
    /// on; `None` without a `$SHELL`.
    #[cfg(unix)]
    fn asking_login_shell() -> Option<Self> {
        #[expect(clippy::disallowed_methods, reason = "the platform crate reads the environment")]
        let shell = std::env::var_os("SHELL").filter(|shell| !shell.is_empty())?;
        let programs = Self::asking(ProgramPath::from_env(), shell);
        let resolving = programs.clone();
        // Named, detached: it ends with the shell, bounded by its wait.
        let _ = std::thread::Builder::new()
            .name("login-shell-path".to_owned())
            .spawn(move || resolving.refresh());
        Some(programs)
    }

    /// `path` until login shell `shell` says its own ([`Programs::refresh`]).
    #[cfg(unix)]
    fn asking(path: ProgramPath, shell: OsString) -> Self {
        Self {
            shared: Arc::new(Shared {
                source: Source::LoginShell(shell),
                resolved: Mutex::new(false),
                ..Shared::fixed(path)
            }),
        }
    }

    /// Always `path`, which [`Programs::refresh`] keeps: tests give theirs, never the user's.
    #[must_use]
    pub fn fixed(path: ProgramPath) -> Self {
        Self {
            shared: Arc::new(Shared::fixed(path)),
        }
    }

    /// The `PATH` now: never waits.
    #[must_use]
    pub fn current(&self) -> ProgramPath {
        self.shared
            .current
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Where `program` is, on [`Programs::current`].
    #[must_use]
    pub fn find(&self, program: &str) -> Option<PathBuf> {
        self.current().find(program)
    }

    /// Waits until the login shell's `PATH` is in (a few seconds at most): off the UI thread
    /// only.
    pub fn wait_resolved(&self) {
        let mut resolved = self.shared.resolved.lock().unwrap_or_else(PoisonError::into_inner);
        while !*resolved {
            resolved = self
                .shared
                .changed
                .wait(resolved)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Asks the login shell again, or reads the user's environment on Windows (an install added
    /// a directory to it), and keeps what it says, the extensions as they were; what it was when
    /// it fails. Blocks for the shell, a few seconds at most: off the UI thread only. A fixed one
    /// stays as it is.
    pub fn refresh(&self) {
        let said = match &self.shared.source {
            Source::Fixed => None,
            #[cfg(unix)]
            Source::LoginShell(shell) => login_shell_path(shell, LOGIN_SHELL_WAIT),
            #[cfg(any(windows, test))]
            Source::Environment(read) => read(),
        };
        if let Some(path) = said {
            let mut current = self.shared.current.write().unwrap_or_else(PoisonError::into_inner);
            *current = current.with_path(path);
        }
        *self.shared.resolved.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.shared.changed.notify_all();
    }
}

/// The `PATH` login shell `shell` sets, said within `wait`; `None` when it fails, says nothing or
/// takes longer (its whole process group is stopped then: what it started too).
///
/// Interactive and login (`-i -l`), as VS Code and Zed ask: version managers (nvm, fnm) set their
/// `PATH` in `.bashrc`/`.zshrc`, which a non-interactive shell skips, and every npm-installed
/// agent needs their `node`. What the start-up files print is left out: the value is between
/// marks. In a process group of its own, without a terminal, so it cannot take one over.
#[cfg(unix)]
fn login_shell_path(shell: &OsStr, wait: Duration) -> Option<OsString> {
    use std::io::Read as _;
    use std::os::unix::ffi::OsStringExt as _;
    use std::os::unix::process::CommandExt as _;
    use std::process::{Command, Stdio};

    let mut child = Command::new(shell)
        .args(["-i", "-l", "-c", &format!("printf '%s%s%s' {MARK} \"$PATH\" {MARK}")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (send, receive) = std::sync::mpsc::channel();
    // A thread of its own reads: the wait is bounded. Once the group is stopped, nothing holds
    // the pipe and it ends.
    std::thread::spawn(move || {
        let mut said = Vec::new();
        let read = stdout.read_to_end(&mut said).map(|_| said);
        let _ = send.send(read);
    });
    let said = receive.recv_timeout(wait);
    if said.is_err() {
        stop_group(&child);
    }
    let status = child.wait().ok()?;
    let said = said.ok()?.ok()?;
    if !status.success() {
        return None;
    }
    let text = OsString::from_vec(said).into_string().ok()?;
    let start = text.find(MARK)? + MARK.len();
    let end = start + text[start..].find(MARK)?;
    let path = &text[start..end];
    (!path.is_empty()).then(|| OsString::from(path))
}

/// The user's `Path` as the registry says it now, as Windows builds a new process's: the
/// machine's, then the user's ([`environment_path`]); `None` when the machine's cannot be read.
#[cfg(windows)]
fn registry_path() -> Option<OsString> {
    let read = |key: &windows_registry::Key, path: &str| {
        let key = key.open(path).ok()?;
        let variables = key
            .values()
            .ok()?
            .filter_map(|(name, value)| {
                let expanded = value.ty() == windows_registry::Type::ExpandString;
                let value = String::try_from(value).ok()?;
                Some((name, value, expanded))
            })
            .collect();
        Some(RegistryEnvironment { variables })
    };
    let machine = read(
        windows_registry::LOCAL_MACHINE,
        r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment",
    );
    let user = read(windows_registry::CURRENT_USER, "Environment");
    #[expect(clippy::disallowed_methods, reason = "the platform crate reads the environment")]
    let process = |name: &str| std::env::var_os(name);
    environment_path(machine.as_ref(), user.as_ref(), process)
}

/// One `Environment` key of the registry: its string variables, `(name, value, expanded)`, the
/// last saying the value is a `REG_EXPAND_SZ`.
#[cfg(any(windows, test))]
struct RegistryEnvironment {
    variables: Vec<(String, String, bool)>,
}

#[cfg(any(windows, test))]
impl RegistryEnvironment {
    /// Variable `name`, whatever its case (Windows' names have none), and whether it is expanded.
    fn get(&self, name: &str) -> Option<(&str, bool)> {
        self.variables
            .iter()
            .find(|(known, ..)| known.eq_ignore_ascii_case(name))
            .map(|(_, value, expanded)| (value.as_str(), *expanded))
    }
}

/// Windows' `Path` for a new process: the machine's value, then the user's, each `%VARIABLE%` of
/// a `REG_EXPAND_SZ` one replaced as a new process sees it (the user's variables over the
/// machine's over `process`'s, an unknown one kept as written), empty entries left out. `None`
/// without the machine's (every Windows has one: a failed read, never the user's half alone);
/// a user may have none.
#[cfg(any(windows, test))]
fn environment_path(
    machine: Option<&RegistryEnvironment>,
    user: Option<&RegistryEnvironment>,
    process: impl Fn(&str) -> Option<OsString>,
) -> Option<OsString> {
    let machine_path = machine?.get("Path")?;
    // A variable as the new process has it: one level deep, as Windows expands them.
    let var = |name: &str| match user
        .and_then(|user| user.get(name))
        .or_else(|| machine.and_then(|machine| machine.get(name)))
    {
        Some((value, true)) => Some(expand(value, &process)),
        Some((value, false)) => Some(OsString::from(value)),
        None => process(name),
    };
    let mut path = OsString::new();
    for (value, expanded) in std::iter::once(machine_path).chain(user.and_then(|user| user.get("Path"))) {
        for entry in value.split(';').filter(|entry| !entry.trim().is_empty()) {
            if !path.is_empty() {
                path.push(";");
            }
            if expanded {
                path.push(expand(entry, &var));
            } else {
                path.push(entry);
            }
        }
    }
    (!path.is_empty()).then_some(path)
}

/// `text` with each `%NAME%` that `var` knows replaced by its value.
#[cfg(any(windows, test))]
fn expand(text: &str, var: &impl Fn(&str) -> Option<OsString>) -> OsString {
    let mut expanded = OsString::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else { break };
        let name = &after[..end];
        expanded.push(&rest[..start]);
        if let Some(value) = (!name.is_empty()).then(|| var(name)).flatten() {
            expanded.push(value);
            rest = &after[end + 1..];
        } else {
            // Kept as written; its closing `%` may open the next one.
            expanded.push("%");
            rest = after;
        }
    }
    expanded.push(rest);
    expanded
}

/// Stops `child`'s process group: the shell and whatever it started.
#[cfg(unix)]
fn stop_group(child: &std::process::Child) {
    use rustix::process::{Pid, Signal, kill_process_group};

    if let Some(pid) = i32::try_from(child.id()).ok().and_then(Pid::from_raw) {
        let _ = kill_process_group(pid, Signal::KILL);
    }
}

/// Where `program` is, on this process's `PATH`: see [`ProgramPath::find`].
#[must_use]
pub fn find_program(program: &str) -> Option<PathBuf> {
    ProgramPath::from_env().find(program)
}

#[cfg(unix)]
fn is_program(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_program(path: &Path) -> bool {
    path.is_file()
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "gargouille-programs-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        /// A program `name` in the subdirectory `dir`.
        fn program(&self, dir: &str, name: &str) -> PathBuf {
            let dir = self.0.join(dir);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name);
            std::fs::write(&path, "").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// The same path, ignoring case on Windows: an extension from `PATHEXT` comes in its case
    /// (`.EXE`), the file on disk in its own.
    fn same(found: Option<PathBuf>, expected: &Path) -> bool {
        let Some(found) = found else { return false };
        if cfg!(windows) {
            found
                .to_string_lossy()
                .eq_ignore_ascii_case(&expected.to_string_lossy())
        } else {
            found == expected
        }
    }

    fn path_of(dirs: &[PathBuf]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    #[test]
    fn a_name_is_found_in_the_first_directory_that_has_it() {
        let dir = TempDir::new();
        let first = dir.program("b", &program_name("agent"));
        dir.program("c", &program_name("agent"));
        let path = ProgramPath::new(path_of(&[dir.0.join("a"), dir.0.join("b"), dir.0.join("c")]), None);

        assert!(same(path.find("agent"), &first), "{:?}", path.find("agent"));
        assert_eq!(path.find("other"), None);
        assert_eq!(ProgramPath::new("", None).find("agent"), None);
        assert_eq!(path.find(""), None);
    }

    #[test]
    fn a_path_is_taken_as_given() {
        let dir = TempDir::new();
        let program = dir.program("bin", &program_name("agent"));
        let empty = ProgramPath::new("", None);

        assert_eq!(empty.find(program.to_str().unwrap()), Some(program.clone()));
        assert_eq!(empty.find(dir.0.join("bin/missing").to_str().unwrap()), None);
        // A directory is not a program.
        assert_eq!(empty.find(dir.0.join("bin").to_str().unwrap()), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_run_is_not_a_program() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TempDir::new();
        let file = dir.program("bin", "agent");
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();

        assert_eq!(
            ProgramPath::new(path_of(&[dir.0.join("bin")]), None).find("agent"),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn on_windows_a_name_is_tried_with_each_extension_of_pathext() {
        let dir = TempDir::new();
        let cmd = dir.program("bin", "agent.CMD");
        let path = path_of(&[dir.0.join("bin")]);

        assert_eq!(ProgramPath::new(path.clone(), None).find("agent"), Some(cmd.clone()));
        assert_eq!(
            ProgramPath::new(path.clone(), Some(OsStr::new(".EXE;.CMD"))).find("agent"),
            Some(cmd)
        );
        assert_eq!(ProgramPath::new(path, Some(OsStr::new(".EXE"))).find("agent"), None);
    }

    /// Where `PATHEXT` is used (Windows): a name without one of its extensions is never what
    /// runs. npm installs `claude` (a `sh` script for Git Bash) next to `claude.cmd`; only the
    /// `.cmd` starts.
    #[test]
    fn with_pathext_a_program_is_a_file_with_one_of_its_extensions() {
        let dir = TempDir::new();
        let shim = dir.program("bin", "agent");
        let cmd = dir.program("bin", "agent.CMD");
        let only = dir.program("other", "tool");
        let windows = |dirs: &[PathBuf], extensions: &[&str]| ProgramPath {
            path: path_of(dirs),
            extensions: extensions.iter().map(|extension| (*extension).to_owned()).collect(),
        };
        let path = windows(&[dir.0.join("bin")], &[".EXE", ".CMD"]);
        assert_eq!(
            path.find("agent"),
            Some(cmd.clone()),
            "the .cmd, not the shim beside it"
        );
        assert_eq!(
            windows(&[dir.0.join("bin")], &[".exe", ".cmd"]).find("agent.CMD"),
            Some(cmd.clone()),
            "named with its extension, whatever the case `PATHEXT` writes it in"
        );
        assert_eq!(
            path.find(&shim.display().to_string()),
            Some(cmd.clone()),
            "a path without the extension: the program it names"
        );
        // `.js` is in Windows' default PATHEXT, but only `cmd.exe` opens it (through its file
        // association): a process can start only `.com`, `.exe`, `.bat` and `.cmd`.
        let script = dir.program("scripts", "agent.js");
        let exe = dir.program("exes", "agent.exe");
        let with_js = windows(&[dir.0.join("scripts"), dir.0.join("exes")], &[".js", ".exe"]);
        assert_eq!(with_js.find("agent"), Some(exe), "the .exe, not the .js before it");
        assert_eq!(
            with_js.find(&script.display().to_string()),
            None,
            "a .js named is not started"
        );
        assert_eq!(
            windows(&[dir.0.join("other")], &[".EXE", ".CMD"]).find("tool"),
            None,
            "a file without one of the extensions does not run: {}",
            only.display()
        );
    }

    /// `name` as a program file here: `.exe` on Windows.
    fn program_name(name: &str) -> String {
        format!("{name}{}", std::env::consts::EXE_SUFFIX)
    }

    #[cfg(unix)]
    #[test]
    fn the_login_shell_says_its_path_between_marks() {
        let dir = TempDir::new();
        let shell = dir.program("bin", "shell");
        std::fs::write(
            &shell,
            format!("#!/bin/sh\necho 'Welcome!'\nprintf '%s/home/ada/.local/bin:/usr/bin%s' {MARK} {MARK}\n"),
        )
        .unwrap();
        assert_eq!(
            login_shell_path(shell.as_os_str(), LOGIN_SHELL_WAIT),
            Some(OsString::from("/home/ada/.local/bin:/usr/bin"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_login_shell_that_fails_or_hangs_says_nothing() {
        let dir = TempDir::new();
        let failing = dir.program("bin", "failing");
        std::fs::write(&failing, format!("#!/bin/sh\nprintf '%s/x%s' {MARK} {MARK}\nexit 1\n")).unwrap();
        assert_eq!(login_shell_path(failing.as_os_str(), LOGIN_SHELL_WAIT), None);
        let hanging = dir.program("bin", "hanging");
        // A child holding the output after the shell: the whole group is stopped.
        std::fs::write(&hanging, "#!/bin/sh\nsleep 30 &\nsleep 30\n").unwrap();
        let started = std::time::Instant::now();
        assert_eq!(login_shell_path(hanging.as_os_str(), Duration::from_millis(200)), None);
        assert!(started.elapsed() < Duration::from_secs(10), "stopped, not waited for");
        assert_eq!(login_shell_path(dir.0.join("none").as_os_str(), LOGIN_SHELL_WAIT), None);
    }

    #[test]
    fn fixed_programs_stay_as_given_and_never_wait() {
        let dir = TempDir::new();
        let program = dir.program("bin", &program_name("agent"));
        let programs = Programs::fixed(ProgramPath::new(dir.0.join("bin").into_os_string(), None));
        programs.wait_resolved();
        programs.refresh();
        assert!(same(programs.find("agent"), &program));
        assert_eq!(programs.current().path(), dir.0.join("bin").as_os_str());
        let shared = programs.clone();
        assert!(same(shared.find("agent"), &program), "a clone is the same");
    }

    #[cfg(unix)]
    #[test]
    fn a_refresh_takes_what_the_login_shell_says_now() {
        let dir = TempDir::new();
        let shell = dir.program("bin", "shell");
        std::fs::write(&shell, format!("#!/bin/sh\nprintf '%s/first%s' {MARK} {MARK}\n")).unwrap();
        let programs = Programs::asking(ProgramPath::new("/before", None), shell.clone().into_os_string());
        let waiting = programs.clone();
        programs.refresh();
        waiting.wait_resolved();
        assert_eq!(waiting.current().path(), OsStr::new("/first"));
        std::fs::write(&shell, format!("#!/bin/sh\nprintf '%s/second%s' {MARK} {MARK}\n")).unwrap();
        programs.refresh();
        assert_eq!(
            waiting.current().path(),
            OsStr::new("/second"),
            "an install added a directory"
        );
        std::fs::write(&shell, "#!/bin/sh\nexit 1\n").unwrap();
        programs.refresh();
        assert_eq!(
            waiting.current().path(),
            OsStr::new("/second"),
            "a failure keeps what it was"
        );
    }

    /// One `Environment` key of the tests: `(name, value, expanded)` for each variable.
    fn key(variables: &[(&str, &str, bool)]) -> RegistryEnvironment {
        RegistryEnvironment {
            variables: variables
                .iter()
                .map(|(name, value, expanded)| ((*name).to_owned(), (*value).to_owned(), *expanded))
                .collect(),
        }
    }

    /// Windows' `Path`: the machine's, then the user's (`HKLM\…\Session Manager\Environment`,
    /// `HKCU\Environment`), each `REG_EXPAND_SZ` value's `%VARIABLE%` expanded as a new process
    /// sees it: the user's variables over the machine's over this process's, an unknown one kept
    /// as written.
    #[test]
    fn the_environment_s_path_is_the_machine_s_then_the_user_s_expanded() {
        let process = |name: &str| match name {
            "SystemRoot" => Some(OsString::from(r"C:\Windows")),
            "USERPROFILE" => Some(OsString::from(r"C:\Users\ada")),
            _ => None,
        };
        let machine = key(&[("Path", r"%SystemRoot%\system32;C:\Program Files\Git\cmd", true)]);
        // nvm-windows, installed while the app runs: its variables are in the registry only.
        let user = key(&[
            ("NVM_HOME", r"%USERPROFILE%\nvm", true),
            ("NVM_SYMLINK", r"C:\nvm4w\nodejs", false),
            (
                "Path",
                r"%USERPROFILE%\AppData\Roaming\npm;%NVM_HOME%;%NVM_SYMLINK%;%NOT_SET%\bin;",
                true,
            ),
        ]);
        assert_eq!(
            environment_path(Some(&machine), Some(&user), process),
            Some(OsString::from(
                r"C:\Windows\system32;C:\Program Files\Git\cmd;C:\Users\ada\AppData\Roaming\npm;C:\Users\ada\nvm;C:\nvm4w\nodejs;%NOT_SET%\bin"
            ))
        );
        assert_eq!(
            environment_path(Some(&machine), None, process),
            Some(OsString::from(r"C:\Windows\system32;C:\Program Files\Git\cmd")),
            "a user without a Path of their own"
        );
        assert_eq!(
            environment_path(Some(&key(&[("Path", r"%SystemRoot%\x;50%", false)])), None, process),
            Some(OsString::from(r"%SystemRoot%\x;50%")),
            "a REG_SZ value is not expanded"
        );
        assert_eq!(
            environment_path(None, Some(&user), process),
            None,
            "the machine's unread: a failed read, never the user's half alone"
        );
        assert_eq!(
            environment_path(Some(&key(&[("TEMP", "x", false)])), Some(&user), process),
            None,
            "nor a machine without a Path"
        );
    }

    /// A refresh reads the environment again (on Windows, an installer wrote a new `Path` to the
    /// registry, which this process never sees), its extensions kept; a failed read keeps what
    /// it was.
    #[test]
    fn a_refresh_reads_the_environment_again() {
        let dir = TempDir::new();
        let program = dir.program("npm", &program_name("agent"));
        let said: Arc<Mutex<Option<OsString>>> = Arc::default();
        let reading = Arc::clone(&said);
        let programs = Programs::reading(
            ProgramPath::from_env().with_path(dir.0.join("before").into_os_string()),
            Box::new(move || reading.lock().unwrap().clone()),
        );
        assert_eq!(programs.find("agent"), None, "not installed yet");
        *said.lock().unwrap() = Some(dir.0.join("npm").into_os_string());
        programs.refresh();
        assert!(same(programs.find("agent"), &program), "found once installed");
        *said.lock().unwrap() = None;
        programs.refresh();
        assert!(
            same(programs.find("agent"), &program),
            "a failed read keeps what it was"
        );
    }
}
