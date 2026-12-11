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
        // `VISUAL_SHARD=k/n` (CI, `cargo xtask visual --shard k/n`): every n-th story from the k-th,
        // light and dark together, so n jobs draw every story once between them.
        let (shard, shards) = match std::env::var("VISUAL_SHARD") {
            Err(_) => (1, 1),
            Ok(value) => match shard(&value) {
                Some(shard) => shard,
                None => {
                    println!("VISUAL_SHARD={value:?}: expected k/n, with 1 <= k <= n.");
                    return ExitCode::FAILURE;
                }
            },
        };
        // A filter that names no story is a typo: say so rather than draw the others only.
        let all = stories();
        if let Some(filter) = filters
            .iter()
            .find(|filter| !all.iter().any(|story| story.name.contains(filter.as_str())))
        {
            let error = format!("No story's name holds {filter:?}.");
            println!("{error}");
            // `cargo xtask bless` then refuses with this, rather than finding nothing to bless.
            let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("visual");
            if let Err(written) =
                std::fs::create_dir_all(&out).and_then(|()| std::fs::write(out.join("errors.txt"), error + "\n"))
            {
                println!("could not write {}: {written}", out.join("errors.txt").display());
            }
            return ExitCode::FAILURE;
        }
        let chosen: Vec<_> = stories()
            .into_iter()
            .enumerate()
            .filter(|(index, _)| index % shards == shard - 1)
            .map(|(_, story)| story)
            .filter(|story| filters.is_empty() || filters.iter().any(|filter| story.name.contains(filter.as_str())))
            .collect();
        if chosen.is_empty() {
            println!("No story's name holds {filters:?} in shard {shard}/{shards}.");
            return ExitCode::FAILURE;
        }
        let mut cx = headless_app();
        let mut failures = 0;
        // What blessing cannot fix: a story that failed to draw, a golden no story draws.
        let mut errors = Vec::new();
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
                        errors.push(format!("ERROR    {name}: {error:#}"));
                    }
                }
            }
        }
        // Orphan goldens (a story renamed or removed) are found from the story names, so whatever
        // was drawn; with shards, the first one looks.
        if shard == 1 {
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
                    errors.push(format!("ORPHAN   {name}: no story draws it, delete it"));
                }
            }
        }
        if failures == 0 {
            return ExitCode::SUCCESS;
        }
        let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("visual");
        if !errors.is_empty() {
            // `cargo xtask bless` refuses to bless while this file is there.
            let written = std::fs::create_dir_all(&out)
                .and_then(|()| std::fs::write(out.join("errors.txt"), errors.join("\n") + "\n"));
            if let Err(error) = written {
                println!("could not write {}: {error}", out.join("errors.txt").display());
            }
        }
        println!(
            "\n{failures} image(s) differ. Rendered images and differences are in {}.\n\
             To accept them: cargo xtask bless --container (docs/testing.md).",
            out.display()
        );
        ExitCode::FAILURE
    }

    /// `k/n` with 1 <= k <= n.
    fn shard(value: &str) -> Option<(usize, usize)> {
        let (shard, shards) = value.split_once('/')?;
        let (shard, shards) = (shard.parse().ok()?, shards.parse().ok()?);
        (1 <= shard && shard <= shards).then_some((shard, shards))
    }
}
