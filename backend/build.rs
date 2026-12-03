//! Generate Tauri context (capabilities, icons) before the app crate compiles,
//! and embed the Windows application manifest into every linked target.
//!
//! `tauri_build::build()` embeds its default manifest (Common Controls v6) into
//! binaries only. The lib unit-test binary links the same Tauri code, which
//! imports `TaskDialogIndirect` from comctl32 v6. Without the manifest Windows
//! loads comctl32 v5 and the test binary dies at start with
//! `STATUS_ENTRYPOINT_NOT_FOUND` (0xC0000139). So on MSVC we turn off Tauri's
//! copy and embed the same manifest ourselves for bins, unit tests and doctests.

use std::path::PathBuf;

fn main() {
    let mut attributes = tauri_build::Attributes::new();
    if embed_windows_manifest() {
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
    }
    if let Err(error) = tauri_build::try_build(attributes) {
        panic!("tauri-build failed: {error:#}");
    }
}

/// Ask the MSVC linker to embed `windows-app-manifest.xml` into every artifact.
///
/// Returns `false` (and does nothing) for non-MSVC targets: other platforms need
/// no manifest, and `windows-gnu` keeps Tauri's default bins-only resource.
fn embed_windows_manifest() -> bool {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return false;
    }
    let manifest_dir =
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set"));
    let manifest = manifest_dir.join("windows-app-manifest.xml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    // `rustc-link-arg` (not `-bins`) also reaches the lib test harness and doctests.
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
    true
}
