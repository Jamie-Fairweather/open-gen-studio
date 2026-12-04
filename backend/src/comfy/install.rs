#[path = "install_archive.rs"]
mod install_archive;
#[path = "install_fs.rs"]
mod install_fs;
#[path = "install_placement.rs"]
mod install_placement;

use super::paths::RuntimeStage;
use crate::commands::AppState;
use crate::db::{RuntimeInstall, RuntimeInstallState, RuntimeStatus};
use crate::gpu::{
    self, DetectedBuild, GpuVendor, NvidiaVariant, PortableKind, SETTING_GPU_VENDOR,
    SETTING_NVIDIA_PORTABLE_OVERRIDE, SETTING_NVIDIA_VARIANT, SETTING_NVIDIA_VARIANT_CARD,
};
use crate::pins::{
    self, PinnedFile, COMFY_AMD_PORTABLE, COMFY_INTEL_PORTABLE, COMFY_NVIDIA_CU126_PORTABLE,
    COMFY_NVIDIA_PORTABLE, COMFY_PINNED_VERSION,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Manager};

use install_archive::{check_archive, extract_7z};
use install_fs::{
    backup_custom_nodes, custom_nodes_backup_path, purge_managed_custom_nodes_in_backup,
    remove_dir_retries, restore_custom_nodes,
};
use install_placement::PortableLayout;

/// Held while an extract decides where the portable lives and (re)creates it, so two
/// extracts can never delete or link each other's trees.
static PLACEMENT_LOCK: Mutex<()> = Mutex::new(());

pub fn pinned_version() -> &'static str {
    COMFY_PINNED_VERSION
}

/// Read persisted GPU choice + detection → portable kind for install.
///
/// Saved settings decide first (see [`gpu::choose_gpu`]): an NVIDIA user's build comes from
/// the override or the saved detected build while the card is the same one, so older cards
/// and drivers keep getting cu126 even when nvidia-smi flakes. An unknown build or a new card
/// is picked from detection (once per launch), then saved next to the vendor.
pub fn effective_gpu_choice(app: &AppHandle) -> Result<(GpuVendor, Option<NvidiaVariant>), String> {
    let state = app.state::<AppState>();
    let (vendor_setting, saved_variant, saved_card, nvidia_override) = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        (
            db.get_setting(SETTING_GPU_VENDOR)?,
            db.get_setting(SETTING_NVIDIA_VARIANT)?,
            db.get_setting(SETTING_NVIDIA_VARIANT_CARD)?,
            db.get_setting(SETTING_NVIDIA_PORTABLE_OVERRIDE)?,
        )
    };

    let choice = gpu::choose_gpu(
        vendor_setting.as_deref(),
        saved_variant.as_deref(),
        saved_card.as_deref(),
        nvidia_override.as_deref(),
        gpu::detect_gpus,
    )?;

    if let Some(build) = &choice.save {
        // Only a cache: if saving fails, this install still uses the probed build and the
        // next one probes again.
        if let Err(e) = save_detected_build(&state, vendor_setting.as_deref(), build) {
            log::warn!("could not save the detected NVIDIA build: {e}");
        }
    }
    Ok((choice.vendor, choice.nvidia))
}

/// Save the probed NVIDIA build and its card next to the vendor, unless the vendor changed
/// during the probe.
fn save_detected_build(
    state: &AppState,
    vendor_when_probed: Option<&str>,
    build: &DetectedBuild,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    // The probe can take seconds; don't pin a build to a vendor the user just changed.
    if db.get_setting(SETTING_GPU_VENDOR)?.as_deref() == vendor_when_probed {
        db.set_setting(SETTING_NVIDIA_VARIANT, build.variant.as_str())?;
        db.set_setting(SETTING_NVIDIA_VARIANT_CARD, &build.card)?;
    }
    Ok(())
}

pub fn portable_kind_for_app(app: &AppHandle) -> Result<PortableKind, String> {
    let (vendor, nvidia) = effective_gpu_choice(app)?;
    Ok(PortableKind::from_choice(vendor, nvidia))
}

/// The pinned portable archive (URL and SHA-256) for `kind`.
///
/// # Errors
/// Off Windows, where there is no portable build.
pub fn resolve_portable_download(kind: PortableKind) -> Result<PinnedFile, String> {
    if !cfg!(target_os = "windows") {
        return Err("ComfyUI portable install is Windows-only for now".into());
    }
    Ok(portable_pin(kind))
}

fn portable_pin(kind: PortableKind) -> PinnedFile {
    match kind {
        PortableKind::NvidiaModern => COMFY_NVIDIA_PORTABLE,
        PortableKind::NvidiaCu126 => COMFY_NVIDIA_CU126_PORTABLE,
        PortableKind::Amd => COMFY_AMD_PORTABLE,
        PortableKind::Intel => COMFY_INTEL_PORTABLE,
    }
}

#[cfg(test)]
mod portable_url_tests {
    use super::*;
    use crate::gpu::PortableKind;

    #[test]
    fn urls_match_kind() {
        assert!(portable_pin(PortableKind::NvidiaModern)
            .url
            .ends_with("ComfyUI_windows_portable_nvidia.7z"));
        assert!(portable_pin(PortableKind::NvidiaCu126)
            .url
            .ends_with("ComfyUI_windows_portable_nvidia_cu126.7z"));
        assert!(portable_pin(PortableKind::Amd)
            .url
            .ends_with("ComfyUI_windows_portable_amd.7z"));
        assert!(portable_pin(PortableKind::Intel)
            .url
            .ends_with("ComfyUI_windows_portable_intel.7z"));
    }

    #[test]
    fn every_build_has_its_own_hash() {
        let kinds = [
            PortableKind::NvidiaModern,
            PortableKind::NvidiaCu126,
            PortableKind::Amd,
            PortableKind::Intel,
        ];
        let hashes: std::collections::HashSet<_> =
            kinds.iter().map(|k| portable_pin(*k).sha256).collect();
        assert_eq!(
            hashes.len(),
            kinds.len(),
            "a hash was copied between builds"
        );
    }
}

pub fn portable_archive_path(app: &AppHandle, kind: PortableKind) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?
        .join("downloads")
        .join(format!(
            "ComfyUI_windows_portable_{}_{COMFY_PINNED_VERSION}.7z",
            kind.as_str()
        )))
}

/// The row id and creation time to keep: the existing row's, or a new row keyed by the engine
/// name (the id `Db::begin_runtime_install` gives a first install).
fn runtime_row_ids(existing: Option<&RuntimeInstall>) -> (String, i64) {
    let id = existing
        .map(|r| r.id.clone())
        .unwrap_or_else(|| super::paths::ENGINE.to_string());
    let created_at = existing
        .map(|r| r.created_at)
        .unwrap_or_else(super::paths::now_secs);
    (id, created_at)
}

fn ready_runtime(id: String, created_at: i64, root: &Path) -> RuntimeInstall {
    // The real tree (the short folder when extract placed it there), so pip/Python
    // stay under Windows MAX_PATH.
    let install_path = super::paths::process_portable_root(root)
        .display()
        .to_string();
    RuntimeInstall {
        id,
        engine: super::paths::ENGINE.into(),
        version: COMFY_PINNED_VERSION.into(),
        install_path,
        // Picked per launch, so there is no port until ComfyUI first runs.
        port: None,
        install_state: RuntimeInstallState::Installed,
        status: RuntimeStatus::Stopped,
        error: None,
        last_start_error: None,
        created_at,
        updated_at: super::paths::now_secs(),
    }
}

/// Extract pinned portable (assumes archive already downloaded). No configure.
pub fn extract_portable_core(
    app: &AppHandle,
    _existing: Option<&RuntimeInstall>,
    force: bool,
) -> Result<(), String> {
    let _placement = PLACEMENT_LOCK
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let kind = portable_kind_for_app(app)?;
    let base = super::paths::runtimes_dir(app)?;
    let archive = portable_archive_path(app, kind)?;
    // Exists before the short-folder name is derived from its real path.
    fs::create_dir_all(&base).map_err(|e| format!("failed to create {}: {e}", base.display()))?;
    let layout = PortableLayout::for_runtimes_dir(&base);
    let extract_to = layout.extract_to().to_path_buf();
    let backup_path = custom_nodes_backup_path(&base);
    let mut misplaced = false;
    // Hashing 2 GB takes a few seconds: do it once, and only when the archive is unpacked.
    let check = || {
        super::paths::emit_progress(app, RuntimeStage::Extract, "Checking the ComfyUI download…");
        check_archive(&archive, portable_pin(kind).sha256)
    };
    let mut checked = false;

    if let Ok(root) = super::paths::find_portable_root(&extract_to) {
        if super::paths::portable_ready(&root) {
            let pin_matches = super::paths::portable_pin_matches(&root, kind.as_str());
            // Older installs ran `pip --upgrade` over custom-node requirements, which swapped
            // the CUDA torch for PyPI's CPU build. pip can't get it back; a fresh extract can.
            let cpu_torch = super::pip_guard::torch_replaced_by_cpu_build(&root, kind);
            // Still under a path too deep for pip (an older relocate failed): unpack
            // again into the short folder rather than moving 2 GB around.
            misplaced = layout.misplaced(&root);
            if pin_matches && !force && !cpu_torch && !misplaced {
                super::paths::emit_progress(
                    app,
                    RuntimeStage::Extract,
                    &format!(
                        "ComfyUI {COMFY_PINNED_VERSION} ({}) already extracted",
                        kind.as_str()
                    ),
                );
                return Ok(());
            }
            // Before anything is wiped: a bad download must not cost the working install.
            check()?;
            checked = true;

            super::paths::emit_progress(
                app,
                RuntimeStage::Extract,
                if force {
                    "Reinstalling pinned ComfyUI - backing up custom nodes…"
                } else if pin_matches && cpu_torch {
                    "PyTorch was replaced by a CPU-only build - re-extracting ComfyUI to restore it…"
                } else if pin_matches {
                    "ComfyUI folder path is too long for pip - re-extracting it to a short folder…"
                } else {
                    "Updating ComfyUI to the version required by this app - backing up custom nodes…"
                },
            );
            // Release file locks before wipe (tracked stop happens in enqueue; catch orphans).
            kill_layout_python(&layout, &root);
            if backup_path.exists() {
                let _ = remove_dir_retries(&backup_path, 3);
            }
            if let Some(backup) = backup_custom_nodes(&root, &base)? {
                // Drop managed packs from the backup so restore cannot resurrect a broken pin.
                purge_managed_custom_nodes_in_backup(&backup);
                // Normalize to the stable path configure looks for.
                if backup != backup_path {
                    fs::rename(&backup, &backup_path).map_err(|e| e.to_string())?;
                }
            }
            // `root` may only be a junction to a short tree; the old tree goes too, so
            // the fresh extract can never be swapped for old files.
            layout.clear()?;
        }
    }

    if !checked {
        check()?;
    }

    if layout.has_leftovers() {
        super::paths::emit_progress(app, RuntimeStage::Extract, "Removing incomplete extract…");
        let root = super::paths::find_portable_root(&extract_to).unwrap_or(extract_to.clone());
        kill_layout_python(&layout, &root);
        layout.clear()?;
    }
    // Decided once, here: unpack in place, or straight into the short folder when
    // `{runtimes}/portable` is too deep for pip (leaving a junction behind).
    let short = misplaced || layout.needs_short_path();
    if short {
        super::paths::emit_progress(
            app,
            RuntimeStage::Extract,
            "Data folder path is too long for pip - extracting ComfyUI to a short folder…",
        );
    }
    layout.unpack_fresh(short, |dest| extract_7z(app, &archive, dest))?;

    let root = super::paths::find_portable_root(&extract_to)?;
    if !super::paths::portable_ready(&root) {
        // Common failure: python.exe extracted but python3*.dll missing (truncated archive).
        let detail = match super::paths::portable_python_exe(&root) {
            Err(e) => e,
            Ok(_) => "ComfyUI/main.py missing".into(),
        };
        let _ = layout.clear();
        return Err(format!(
            "extract finished but ComfyUI portable looks incomplete ({detail})"
        ));
    }
    super::paths::unblock_embedded_python(&root);
    Ok(())
}

/// Stop any python.exe running from the extract or a short tree it links to.
fn kill_layout_python(layout: &PortableLayout, root: &Path) {
    super::process::kill_portable_python(root);
    for tree in layout.linked_short_trees() {
        super::process::kill_portable_python(&tree);
    }
}

/// Configure extracted portable: model paths, restore custom nodes, pin.
pub fn configure_portable_core(
    app: &AppHandle,
    existing: Option<&RuntimeInstall>,
    _force: bool,
) -> Result<RuntimeInstall, String> {
    let base = super::paths::runtimes_dir(app)?;
    let extract_to = base.join("portable");
    let models = super::paths::models_dir(app)?;
    let (id, created_at) = runtime_row_ids(existing);
    let backup_path = custom_nodes_backup_path(&base);

    let root = super::paths::find_portable_root(&extract_to)?;
    if !super::paths::portable_ready(&root) {
        return Err("ComfyUI portable extract missing - run extract first".into());
    }

    super::paths::emit_progress(app, RuntimeStage::Configure, "Writing shared model paths…");
    super::paths::write_extra_model_paths(&root, &models)?;
    // pip and the torch constraints are a separate download-manager step (`runtime_python_deps`).

    if backup_path.is_dir() {
        super::paths::emit_progress(app, RuntimeStage::Configure, "Restoring custom nodes…");
        if let Err(err) = restore_custom_nodes(&root, &backup_path) {
            super::paths::emit_progress(
                app,
                RuntimeStage::Configure,
                &format!("Custom nodes restore skipped ({err})"),
            );
            let _ = fs::remove_dir_all(&backup_path);
        }
    }
    let kind = portable_kind_for_app(app)?;
    super::paths::write_pin_marker(&root, kind.as_str())?;
    Ok(ready_runtime(id, created_at, &root))
}

/// The portable at `install_path` can run: Python + ComfyUI present, pinned to `kind`, and
/// still on a GPU torch build. Says nothing about whether ComfyUI starts.
pub fn portable_install_usable(install_path: &str, kind: PortableKind) -> bool {
    if install_path.is_empty() {
        return false;
    }
    let path = Path::new(install_path);
    path.join("ComfyUI").is_dir()
        && super::paths::portable_python_exe(path).is_ok()
        && super::paths::portable_pin_matches(path, kind.as_str())
        // An old `pip --upgrade` swapped the NVIDIA portable's CUDA torch for CPU torch;
        // the install's extract step re-extracts to repair it.
        && !super::pip_guard::torch_replaced_by_cpu_build(path, kind)
}

/// Status for Settings: expected pin vs installed marker / DB version.
pub fn comfy_pin_status(app: &AppHandle, runtime: Option<&RuntimeInstall>) -> pins::PinStatus {
    let expected = portable_kind_for_app(app)
        .map(|k| super::paths::pin_marker_value(k.as_str()))
        .unwrap_or_else(|_| COMFY_PINNED_VERSION.into());
    let installed = runtime.and_then(|r| {
        if r.install_path.is_empty() {
            None
        } else {
            super::paths::read_pin_marker(Path::new(&r.install_path)).or_else(|| {
                let v = r.version.trim();
                if v.is_empty() || v == "portable-latest" {
                    None
                } else {
                    Some(v.to_string())
                }
            })
        }
    });
    let matches = installed.as_deref() == Some(expected.as_str());
    pins::PinStatus {
        id: super::paths::ENGINE.into(),
        expected,
        installed,
        matches,
    }
}
