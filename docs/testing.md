# Testing

| Level | What | Where it runs |
|---|---|---|
| Unit | `#[test]` for logic, run by `cargo test` / `cargo nextest run`, with every feature; on Linux also with the default features (the release update channel), and a release build with `e2e-key` must refuse to compile | Linux, macOS, Windows |
| Agents | `gargouille-agent` and the engine's sessions against `fake-agent` (`crates/agent/src/bin/fake-agent`), an ACP agent whose replies depend on the prompt: in-process through a pipe (the updates and session states in order, cancels, errors, what the client advertises; and a hand-written answer in another protocol version, refused), and as a process (stopping or dropping a connection ends the agent and a process it started; checked in `/proc` on Linux). The engine's test finds the binary next to its own, so it needs a workspace build (`cargo test --workspace`) | Linux, macOS, Windows |
| Interaction | `#[gpui_kit::test]` with gpui-kit's `test-support`: open the real window, find elements by id, check role, label and key bindings (`crates/gargouille/tests/ui.rs`) | Linux, macOS, Windows |
| Visual | Every component story, light and dark, rendered offscreen and compared with a reviewed golden image | Linux (CI job `visual`) |
| Smoke | `cargo xtask smoke`: the app prints `gargouille <version>` for `--version` and its installation for `update --info`, starts, and logs `window opened` within a minute, with no panic or error. With `--packaged`, the app runs from its [package](packaging.md), installed (macOS: `MacApp`, Windows: `WindowsInstaller`) | Linux (the binary, on Xvfb), macOS and Windows (packaged); CI job `smoke` |
| Update | `cargo xtask update-e2e`: version 0.0.1 and 0.0.2 are built, packaged and signed with the test key; 0.0.1 is installed and must refuse a package signed for another file, and one signed as another version than the manifest advertises; then `gargouille update --yes` must leave 0.0.2 installed ([updates](updates.md)) | macOS (CI job `update`, required); Windows (workflow `update-e2e.yml`, nightly and on demand) |
| Flatpak | `cargo xtask flatpak`: the Flatpak builds, passes `flatpak-builder-lint` (manifest and repository), installs, and the installed app reports its version, `install Flatpak` and `updater off` ([packaging](packaging.md#the-flatpak)) | Linux (CI job `flatpak`) |

## Visual tests

`crates/ui/tests/visual.rs` renders each entry of `gargouille_ui::stories::stories()` in both
themes and compares it with `crates/ui/tests/goldens/<story>-<light|dark>.png`.

What makes an image reproducible:

- **The renderer:** Mesa's software Vulkan (lavapipe) from one pinned build, wgpu's
  [`gfx-rs/ci-build` build31](https://github.com/gfx-rs/ci-build/releases/tag/build31)
  (Mesa 26.2.6), checked against its SHA-256 digest. It is the only Vulkan driver the test sees,
  and its vector width is fixed (`LP_NATIVE_VECTOR_WIDTH=256`). It needs `libLLVM.so.22.1`.
- **The font:** Inter Regular, bundled in `crates/ui/assets/fonts` (SIL Open Font License).
- **The rest:** the versions in `Cargo.lock`, no motion, the story's fixed size.

The comparison allows a difference of 2 per colour channel, and up to 16 pixels beyond it
(`TOLERANCE` in `visual.rs`). On a mismatch, the rendered image goes to
`target/tmp/visual/actual/` and the difference, with differing pixels in red, to
`target/tmp/visual/diff/`. CI uploads both as the `visual-images` artifact.

### Changing a component

1. Change it, push, and let the `visual` job fail: it reports which images differ.
2. Look at the `visual-images` artifact of that run (`actual/` and `diff/`).
3. If the new images are right: `cargo xtask bless --from-run <run id>` copies them into
   `tests/goldens/` (it uses the [GitHub CLI](https://cli.github.com)). Commit them: a changed
   golden is reviewed like code.

A new story has no golden: its first run fails the same way, and is blessed the same way.

### Running it locally

`cargo xtask visual` downloads the pinned Mesa build into `target/` and runs the test with it.
It needs a Linux host providing `libLLVM.so.22.1`, like the CI runner (Ubuntu 26.04). Goldens
come from CI only: images rendered by another Mesa or a GPU are not blessed.

Windows has no offscreen renderer in gpui-kit, and macOS draws through Metal: neither renders
goldens.
