//! The language a changed file's lines are highlighted as, from its path: its extension, or its
//! whole name for the files known by name (`Cargo.lock`, `.bashrc`, `PKGBUILD`). Named as
//! gpui-kit's highlighter names them, only for the languages this build has a grammar for. A
//! file it doesn't know gets no language from the app: gpui-kit's own guess from the path applies
//! (plain when it has none).

/// The language `path`'s lines are highlighted as ("rust", "toml"), when the app knows it; `None`
/// leaves it to gpui-kit's guess from the path. The name is matched whatever its case, after the
/// last `/` or `\`.
pub(crate) fn language(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    by_name(&name).or_else(|| {
        // A name starting with its only dot (`.ts`) has no extension.
        let (stem, extension) = name.rsplit_once('.')?;
        if stem.is_empty() {
            return None;
        }
        by_extension(extension)
    })
}

/// The language of the files known by their whole name (in lower case), whatever (or without)
/// their extension. A name whose format varies (`.eslintrc`: JSON or YAML) is left out.
fn by_name(name: &str) -> Option<&'static str> {
    Some(match name {
        ".bashrc" | ".bash_profile" | ".bash_logout" | ".bash_aliases" | ".profile" | ".zshenv" | ".zprofile"
        | ".zshrc" | ".zlogin" | ".zlogout" | ".envrc" | "pkgbuild" | "apkbuild" => "bash",
        "cargo.lock" | "uv.lock" | "poetry.lock" | "pdm.lock" | "gopkg.lock" | "pipfile" => "toml",
        "flake.lock" | "composer.lock" | "pipfile.lock" | ".babelrc" | ".jshintrc" | ".swcrc" => "json",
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
    fn a_name_is_matched_whatever_its_case_and_separator() {
        assert_eq!(language("packaging/pkgbuild"), Some("bash"));
        assert_eq!(language("CARGO.LOCK"), Some("toml"));
        assert_eq!(language(r"windows\path\Cargo.lock"), Some("toml"));
        assert_eq!(language(r"src\lib.rs"), Some("rust"));
    }

    #[test]
    fn every_zsh_startup_file_is_shell() {
        for name in [".zshenv", ".zprofile", ".zshrc", ".zlogin", ".zlogout"] {
            assert_eq!(language(name), Some("bash"), "{name}");
        }
    }

    #[test]
    fn a_name_that_may_be_json_or_yaml_is_left_to_the_kit() {
        // ESLint's extension-less `.eslintrc` is JSON or YAML: either grammar would be wrong for
        // the other.
        assert_eq!(language(".eslintrc"), None);
    }

    #[test]
    fn a_file_the_app_does_not_know_is_left_to_the_kits_guess() {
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
            // A dot alone is no extension: the app names none, gpui-kit's guess decides.
            "web/.ts",
        ] {
            assert_eq!(language(path), None, "{path:?}");
        }
    }
}
