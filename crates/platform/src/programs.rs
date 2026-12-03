//! Finding a program the way a shell would: a path as given, a name on `PATH` (on Windows, with
//! the extensions of `PATHEXT`).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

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

    /// Where `program` is: `program` itself when it is a path (made absolute), else the first
    /// match in the directories. `None` when it is not there, or not executable.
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

    /// `path` if it is a program; on Windows, also `path` with each extension.
    fn candidate(&self, path: &Path) -> Option<PathBuf> {
        if is_program(path) {
            return Some(path.to_owned());
        }
        self.extensions.iter().find_map(|extension| {
            let mut with = path.as_os_str().to_owned();
            with.push(extension);
            let with = PathBuf::from(with);
            is_program(&with).then_some(with)
        })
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

    /// `name` as a program file here: `.exe` on Windows.
    fn program_name(name: &str) -> String {
        format!("{name}{}", std::env::consts::EXE_SUFFIX)
    }
}
