//! Writing the app's files.

use std::path::Path;

/// Writes `text` to `path` whole: to a file beside it first, then renamed over it.
///
/// # Errors
///
/// When the directory cannot be created or the file written.
pub(crate) fn write(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("toml.partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, path)
}
