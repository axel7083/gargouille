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
    // Its whole name kept: two files that differ by their extension only are written apart.
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    std::fs::write(&partial, text)?;
    std::fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_written_whole_its_folder_made_and_nothing_left_beside_it() {
        let folder = std::env::temp_dir().join(format!("gargouille-files-{}", std::process::id()));
        let path = folder.join("made").join("ui.toml");
        // Another file's, of the same stem: not this one's to write over.
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let other = path.with_file_name("ui.json.partial");
        std::fs::write(&other, "other").unwrap();
        write(&path, "one").unwrap();
        write(&path, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "two");
        assert!(!path.with_file_name("ui.toml.partial").exists());
        write(&path.with_file_name("ui.yaml"), "three").unwrap();
        assert_eq!(std::fs::read_to_string(&other).unwrap(), "other");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
