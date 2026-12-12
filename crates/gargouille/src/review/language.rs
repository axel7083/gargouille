//! The language a changed file's lines are highlighted as, from its path: its extension, or its
//! whole name for the files known by name (`Cargo.lock`, `.bashrc`, `PKGBUILD`). Named as
//! gpui-kit's highlighter names them, only for the languages this build has a grammar for; any
//! other file is drawn plain.

/// The language `path`'s lines are highlighted as ("rust", "toml"), when this build can
/// highlight it; `None` draws them plain. `path` is `/`-separated, as a forge gives it.
pub(crate) fn language(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or_default();
    by_name(name).or_else(|| {
        // A name starting with its only dot (`.ts`) has no extension.
        let (stem, extension) = name.rsplit_once('.')?;
        if stem.is_empty() {
            return None;
        }
        by_extension(&extension.to_ascii_lowercase())
    })
}

/// The language of the files known by their whole name, whatever (or without) their extension.
fn by_name(name: &str) -> Option<&'static str> {
    Some(match name {
        ".bashrc" | ".bash_profile" | ".bash_logout" | ".bash_aliases" | ".profile" | ".zshrc" | ".zprofile"
        | ".zshenv" | ".zlogin" | ".envrc" | "PKGBUILD" | "APKBUILD" => "bash",
        "Cargo.lock" | "uv.lock" | "poetry.lock" | "pdm.lock" | "Gopkg.lock" | "Pipfile" => "toml",
        "flake.lock" | "composer.lock" | "Pipfile.lock" | ".babelrc" | ".eslintrc" | ".jshintrc" | ".swcrc" => "json",
        ".clang-format" | ".clang-tidy" | ".clangd" | ".yamllint" => "yaml",
        _ => return None,
    })
}

/// The language of the files with `extension`, in lower case.
fn by_extension(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" | "jsx" => "javascript",
        "go" => "go",
        "py" | "pyi" | "pyw" => "python",
        "java" => "java",
        "yml" | "yaml" => "yaml",
        "json" | "jsonc" | "ipynb" | "geojson" | "webmanifest" | "code-workspace" => "json",
        "toml" => "toml",
        "md" | "markdown" | "mdx" | "mkd" | "mdown" => "markdown",
        "sh" | "bash" | "zsh" | "ksh" | "bats" | "ebuild" => "bash",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A path of each kind, and the language it is highlighted as.
    const PATHS: &[(&str, &str)] = &[
        ("src/lib.rs", "rust"),
        ("web/app.ts", "typescript"),
        ("web/vite.config.mts", "typescript"),
        ("web/env.d.cts", "typescript"),
        ("web/App.tsx", "tsx"),
        ("web/index.js", "javascript"),
        ("web/Button.jsx", "javascript"),
        ("web/server.mjs", "javascript"),
        ("web/.eslintrc.cjs", "javascript"),
        ("cmd/main.go", "go"),
        ("tools/run.py", "python"),
        ("typings/api.pyi", "python"),
        ("src/Main.java", "java"),
        (".github/workflows/ci.yml", "yaml"),
        ("deploy/chart.yaml", "yaml"),
        (".clang-format", "yaml"),
        ("package.json", "json"),
        (".vscode/settings.jsonc", "json"),
        ("flake.lock", "json"),
        (".babelrc", "json"),
        ("notebooks/report.ipynb", "json"),
        ("Cargo.toml", "toml"),
        ("Cargo.lock", "toml"),
        ("uv.lock", "toml"),
        ("Pipfile", "toml"),
        ("README.md", "markdown"),
        ("docs/guide.markdown", "markdown"),
        ("docs/page.mdx", "markdown"),
        ("scripts/release.sh", "bash"),
        ("scripts/setup.bash", "bash"),
        ("dotfiles/aliases.zsh", "bash"),
        ("dotfiles/.bashrc", "bash"),
        ("dotfiles/.zshrc", "bash"),
        (".envrc", "bash"),
        ("packaging/PKGBUILD", "bash"),
    ];

    #[test]
    fn a_files_language_comes_from_its_extension_or_its_name() {
        for (path, expected) in PATHS {
            assert_eq!(language(path), Some(*expected), "{path}");
        }
    }

    #[test]
    fn an_extension_in_capitals_is_the_same_language() {
        assert_eq!(language("src/LIB.RS"), Some("rust"));
        assert_eq!(language("docs/NOTES.MD"), Some("markdown"));
    }

    #[test]
    fn a_file_this_build_cannot_highlight_is_plain() {
        for path in [
            "Dockerfile",
            "LICENSE",
            "Makefile",
            "src/main.c",
            "web/App.svelte",
            "assets/logo.png",
            "notes.txt",
            "archive.tar.gz",
            "src/",
            "",
            // A dot alone is no extension: the name is what is left.
            "web/.ts",
        ] {
            assert_eq!(language(path), None, "{path:?}");
        }
    }
}
