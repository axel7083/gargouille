//! Windows: embeds the app's icon in `gargouille.exe` (docs/packaging.md).

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    // The target's, as Cargo says it: `cfg(windows)` here would be the host's.
    #[expect(
        clippy::disallowed_methods,
        reason = "Cargo tells a build script its target through the environment"
    )]
    let windows = std::env::var_os("CARGO_CFG_WINDOWS").is_some();
    if windows {
        embed_icon();
    }
}

/// The icon is resource 1, which gpui loads for the window (title bar, taskbar, Alt+Tab);
/// Explorer and the installer's shortcuts show an executable's first icon.
fn embed_icon() {
    let resources = "windows/gargouille.rc";
    let icons = "../../assets/icon";
    println!("cargo::rerun-if-changed={resources}");
    println!("cargo::rerun-if-changed={icons}/dev.gargouille.Gargouille.ico");
    // A build without a resource compiler fails rather than ship without an icon.
    embed_resource::compile(resources, embed_resource::ParamsIncludeDirs([icons]))
        .manifest_required()
        .expect("the icon is compiled into the executable");
}
