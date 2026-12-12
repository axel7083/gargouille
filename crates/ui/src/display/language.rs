//! The language a diff highlights a file as, from its path, where gpui-kit's own guess misses it.
//! Upstream, gpui-kit's guess could know these and guess each side of a rename on its own (#665).

/// Whole names (lower-cased) of files whose language their extension does not say.
const NAMES: &[(&str, &str)] = &[
    // Shell start-up files and build recipes.
    (".bashrc", "bash"),
    (".bash_profile", "bash"),
    (".bash_logout", "bash"),
    (".bash_aliases", "bash"),
    (".profile", "bash"),
    (".zshenv", "bash"),
    (".zprofile", "bash"),
    (".zshrc", "bash"),
    (".zlogin", "bash"),
    (".zlogout", "bash"),
    (".envrc", "bash"),
    ("pkgbuild", "bash"),
    ("apkbuild", "bash"),
    ("bsdmakefile", "make"),
    // Lock files and manifests written in TOML.
    ("cargo.lock", "toml"),
    ("uv.lock", "toml"),
    ("poetry.lock", "toml"),
    ("pdm.lock", "toml"),
    ("gopkg.lock", "toml"),
    ("pipfile", "toml"),
    // ... in JSON.
    ("flake.lock", "json"),
    ("composer.lock", "json"),
    ("pipfile.lock", "json"),
    (".babelrc", "json"),
    (".jshintrc", "json"),
    (".swcrc", "json"),
    // ... in YAML.
    (".clang-format", "yaml"),
    (".clang-tidy", "yaml"),
    (".clangd", "yaml"),
    (".yamllint", "yaml"),
];

/// Extensions (lower-cased) gpui-kit does not know.
const EXTENSIONS: &[(&str, &str)] = &[
    ("zsh", "bash"),
    ("ksh", "bash"),
    ("bats", "bash"),
    ("ebuild", "bash"),
    ("mk", "make"),
    // C++ headers and template bodies.
    ("hh", "cpp"),
    ("h++", "cpp"),
    ("c++", "cpp"),
    ("ipp", "cpp"),
    ("tpp", "cpp"),
    ("inl", "cpp"),
    ("tcc", "cpp"),
    // C++20 modules.
    ("cppm", "cpp"),
    ("ixx", "cpp"),
    ("xhtml", "html"),
    ("pyw", "python"),
    ("markdown", "markdown"),
    ("mkd", "markdown"),
    ("mdown", "markdown"),
    ("ipynb", "json"),
    ("geojson", "json"),
    ("webmanifest", "json"),
    ("code-workspace", "json"),
];

/// The language (gpui-kit's name) a file at `path` is highlighted as, when its whole name or its
/// extension says one gpui-kit's guess misses; otherwise `None`, and gpui-kit guesses. A name
/// whose format varies (`.eslintrc`: JSON or YAML; `yarn.lock`) says nothing.
///
/// Its whole name first, after the last `/` or `\`, in any case; then its extension. A name
/// starting with its only dot (`.zsh`) has no extension.
pub(crate) fn language(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_lowercase();
    let named = NAMES.iter().find(|(known, _)| *known == name);
    let extension = || {
        let (stem, extension) = name.rsplit_once('.')?;
        let found = EXTENSIONS.iter().find(|(known, _)| *known == extension);
        found.filter(|_| !stem.is_empty())
    };
    named.or_else(extension).map(|(_, language)| *language)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use gpui_kit::component::highlighter::LanguageRegistry;

    use super::{EXTENSIONS, NAMES, language};

    /// The language a diff of a one-line file at `path` ends up highlighting it as.
    fn highlighted_as(file: &str) -> String {
        let patch = format!("diff --git a/{file} b/{file}\n--- a/{file}\n+++ b/{file}\n@@ -1 +1 @@\n-a\n+b\n");
        crate::display::parse_patch(&patch)
            .first()
            .map_or_default(|parsed| parsed.language().to_string())
    }

    fn has_grammar(language: &str) -> bool {
        LanguageRegistry::singleton()
            .language(language)
            .is_some_and(|grammar| grammar.has_grammar())
    }

    #[test]
    fn every_language_it_names_has_a_grammar() {
        for (said, language) in NAMES.iter().chain(EXTENSIONS) {
            assert!(has_grammar(language), "{said} names {language}, which has no grammar");
        }
    }

    #[test]
    fn a_name_comes_first_then_an_extension_in_any_case() {
        assert_eq!(language("Cargo.lock"), Some("toml"));
        assert_eq!(language("home/me/.ZSHRC"), Some("bash"));
        assert_eq!(language(r"dir\PKGBUILD"), Some("bash"));
        assert_eq!(language("notes.Markdown"), Some("markdown"));
        assert_eq!(language("app.ebuild"), Some("bash"));
        assert_eq!(language("build/rules.mk"), Some("make"));
        assert_eq!(language("include/Ring.HH"), Some("cpp"));
        // Its only dot first: a name, not an extension.
        assert_eq!(language(".zsh"), None);
        // A format that varies, and what gpui-kit knows: its own guess.
        assert_eq!(language(".eslintrc"), None);
        assert_eq!(language("yarn.lock"), None);
        assert_eq!(language("src/lib.rs"), None);
    }

    #[test]
    fn a_diff_highlights_each_file_as_its_path_says() {
        assert_eq!(highlighted_as("src/lib.rs"), "rust");
        assert_eq!(highlighted_as("Cargo.lock"), "toml");
        assert_eq!(highlighted_as("home/.zshrc"), "bash");
        assert_eq!(highlighted_as("build/flags.mk"), "make");
        assert_eq!(highlighted_as("include/ring.hh"), "cpp");
        assert_eq!(highlighted_as("BSDmakefile"), "make");
        assert_eq!(highlighted_as("notes.unknown"), "text");
    }

    /// The language a diff of `old` renamed to `new` highlights it as.
    fn renamed_highlighted_as(old: &str, new: &str) -> String {
        let patch = format!(
            "diff --git a/{old} b/{new}\nsimilarity index 50%\nrename from {old}\nrename to {new}\n--- a/{old}\n+++ b/{new}\n@@ -1 +1 @@\n-a\n+b\n"
        );
        crate::display::parse_patch(&patch)
            .first()
            .map_or_default(|parsed| parsed.language().to_string())
    }

    #[test]
    fn a_file_renamed_between_formats_is_left_to_gpui_kit() {
        // Same language both sides: the name says it.
        assert_eq!(renamed_highlighted_as(".bashrc", ".zshrc"), "bash");
        // JSON renamed to a YAML name: one language would be wrong on a side, so none is given
        // and gpui-kit guesses each side from its own path.
        assert_eq!(
            renamed_highlighted_as("tooling/clang-format.json", ".clang-format"),
            "text"
        );
        // The same language both sides, the old path one gpui-kit knows: the table can't say
        // the old side's language, so none is given and the new side, which only the table
        // knows, stays plain. gpui-kit guessing each side (#665) would highlight it.
        assert_eq!(renamed_highlighted_as("Makefile", "build/rules.mk"), "text");
    }

    #[test]
    fn every_grammar_of_the_build_is_reached_by_some_path() {
        // The paths a review reads: those named here, and gpui-kit's extensions.
        let kit = [
            "a.rs",
            "a.ts",
            "a.tsx",
            "a.js",
            "a.go",
            "a.py",
            "a.java",
            "a.yaml",
            "a.json",
            "a.toml",
            "a.md",
            "a.sh",
            "a.c",
            "a.cpp",
            "a.html",
            "a.css",
            "Makefile",
            "CMakeLists.txt",
        ];
        let reached: BTreeSet<String> = NAMES
            .iter()
            .map(|(name, _)| (*name).to_owned())
            .chain(EXTENSIONS.iter().map(|(extension, _)| format!("a.{extension}")))
            .chain(kit.iter().map(|path| (*path).to_owned()))
            .map(|path| highlighted_as(&path))
            .collect();
        for grammar in LanguageRegistry::singleton().languages() {
            if grammar == "markdown_inline" || grammar == "text" || !has_grammar(&grammar) {
                continue;
            }
            assert!(
                reached.contains(grammar.as_ref()),
                "{grammar} has a grammar no path reaches: name its files here"
            );
        }
    }
}
