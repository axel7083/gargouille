//! Every story, in light and dark, against its golden image (docs/testing.md).
//!
//! Linux only: gpui-kit has no offscreen renderer on Windows, and the goldens are rendered by
//! Mesa's lavapipe. Run with `cargo xtask visual`, which sets up the pinned Mesa.

use std::process::ExitCode;

fn main() -> ExitCode {
    #[cfg(target_os = "linux")]
    return linux::run();
    #[cfg(not(target_os = "linux"))]
    {
        println!("visual: skipped, golden images are rendered on Linux only");
        ExitCode::SUCCESS
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::Path;
    use std::process::ExitCode;

    use gargouille_ui::stories::stories;
    use gargouille_ui::test_support::{Goldens, Tolerance, headless_app, render_story};
    use gpui_kit::component::theme::ThemeMode;

    /// Software rendering of the same Mesa build is deterministic; the slack absorbs rounding
    /// differences between CPUs.
    const TOLERANCE: Tolerance = Tolerance {
        per_channel: 2,
        max_pixels: 16,
    };

    pub fn run() -> ExitCode {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let goldens = Goldens::new(
            manifest.join("tests/goldens"),
            Path::new(env!("CARGO_TARGET_TMPDIR")).join("visual"),
            TOLERANCE,
        );
        // `-- <filter>…`: only the stories whose name holds one of them, to look at a few locally.
        // Flags, and a number (a flag's value: `--test-threads 2`), are not filters.
        let filters: Vec<String> = std::env::args()
            .skip(1)
            .filter(|arg| !arg.starts_with('-') && !arg.chars().all(|character| character.is_ascii_digit()))
            .collect();
        let chosen: Vec<_> = stories()
            .into_iter()
            .filter(|story| filters.is_empty() || filters.iter().any(|filter| story.name.contains(filter.as_str())))
            .collect();
        if chosen.is_empty() {
            println!("No story's name holds {filters:?}.");
            return ExitCode::FAILURE;
        }
        let mut cx = headless_app();
        let mut failures = 0;
        for story in chosen {
            for (mode, suffix) in [(ThemeMode::Light, "light"), (ThemeMode::Dark, "dark")] {
                let name = format!("{}-{suffix}", story.name);
                let outcome = render_story(&mut cx, &story, mode).and_then(|image| goldens.check(&name, &image));
                match outcome {
                    Ok(Ok(())) => println!("ok       {name}"),
                    Ok(Err(mismatch)) => {
                        failures += 1;
                        println!("MISMATCH {name}: {mismatch}");
                    }
                    Err(error) => {
                        failures += 1;
                        println!("ERROR    {name}: {error:#}");
                    }
                }
            }
        }
        // Orphan goldens only show when every story was drawn.
        if filters.is_empty() {
            let expected: Vec<String> = stories()
                .iter()
                .flat_map(|story| ["light", "dark"].map(|suffix| format!("{}-{suffix}.png", story.name)))
                .collect();
            let entries = std::fs::read_dir(manifest.join("tests/goldens")).expect("the goldens are readable");
            for entry in entries {
                let name = entry.expect("the goldens are readable").file_name();
                let name = name.to_string_lossy();
                if !name.ends_with(".png") {
                    continue;
                }
                if !expected.iter().any(|expected| *expected == name) {
                    failures += 1;
                    println!("ORPHAN   {name}: no story draws it, delete it");
                }
            }
        }
        if failures == 0 {
            return ExitCode::SUCCESS;
        }
        println!(
            "\n{failures} image(s) differ. Rendered images and differences are in {}.\n\
             To accept them: cargo xtask bless --from-run <CI run id> (docs/testing.md).",
            Path::new(env!("CARGO_TARGET_TMPDIR")).join("visual").display()
        );
        ExitCode::FAILURE
    }
}
