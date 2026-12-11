#[path = "install_archive.rs"]
mod install_archive;
#[path = "install_fs.rs"]
mod install_fs;
#[path = "install_placement.rs"]
mod install_placement;

use super::paths::RuntimeStage;
use crate::app_paths::{drive_space, space_shortfall, SpaceNeed};
use crate::blueprints::format_bytes;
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
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use tauri::{AppHandle, Manager};

use install_archive::{check_archive, extract_7z, unpacked_size};
use install_fs::{
    backup_custom_nodes, pending_backup, remove_dir_retries, restore_pending_custom_nodes,
    undo_backup, Backup, Restore,
};
use install_placement::PortableLayout;

pub(crate) use install_fs::move_tree;

/// Held while an extract decides where the portable lives and (re)creates it, so two
/// extracts can never delete or link each other's trees.
static PLACEMENT_LOCK: Mutex<()> = Mutex::new(());

/// Set when an extract swapped a fresh tree in, until the runtime job ends: from then on the
/// old ComfyUI is gone, so a failure leaves nothing that runs.
static REPLACED_THIS_JOB: AtomicBool = AtomicBool::new(false);

/// File names of the downloaded portable archives (`{prefix}{kind}_{version}.7z`).
const ARCHIVE_PREFIX: &str = "ComfyUI_windows_portable_";

/// Room a fresh tree needs beyond its unpacked size: the first start's Python caches and the
/// custom-nodes backup when it has to be copied to another drive.
const UNPACK_HEADROOM_BYTES: u64 = 1 << 30;

/// What one portable download takes on disk before it has arrived (the pinned builds are
/// 1.48–2.05 GB).
const DOWNLOAD_ESTIMATE_BYTES: u64 = 2_200_000_000;

/// A low guess at a portable's unpacked size for when its archive isn't here yet to say. The
/// extract step checks the real size before it unpacks anything. Rounded down from the
/// v0.48.0 archives: NVIDIA 4.59 GB, NVIDIA cu126 5.77 GB, AMD 6.34 GB, Intel 5.50 GB.
fn unpacked_estimate_bytes(kind: PortableKind) -> u64 {
    match kind {
        PortableKind::NvidiaModern => 4_500_000_000,
        PortableKind::NvidiaCu126 => 5_700_000_000,
        PortableKind::Amd => 6_300_000_000,
        PortableKind::Intel => 5_400_000_000,
    }
}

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

/// `%USERPROFILE%\.ogs`, where installs too deep for pip keep their ComfyUI (`None` off
/// Windows).
pub fn short_tree_home() -> Option<PathBuf> {
    install_placement::os_short_home()
}

/// ComfyUI trees the install in `runtimes_dir` keeps outside the library, in short folders
/// under `short_home` ([`short_tree_home`]).
pub fn external_portable_trees(runtimes_dir: &Path, short_home: Option<PathBuf>) -> Vec<PathBuf> {
    PortableLayout::new(runtimes_dir, short_home).own_short_trees()
}

/// The ComfyUI archive kept after an install so Reinstall needn't download it again
/// (`None` when it isn't on disk).
pub fn kept_portable_archive(app: &AppHandle) -> Option<PathBuf> {
    portable_kind_for_app(app)
        .and_then(|kind| portable_archive_path(app, kind))
        .ok()
        .filter(|p| p.is_file())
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
///
/// The fresh tree unpacks next to the live one and is checked before anything is replaced, so
/// until the swap a failure (bad download, full disk, antivirus, a cancel) leaves the current
/// ComfyUI as it was. Just before the swap the user's custom nodes move to a timestamped
/// backup, which the configure step moves into the new tree.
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
    // A swap the app never finished puts the old tree back before anything looks at it. A
    // leftover it can't delete (still locked) only matters once a new tree has to go in, so
    // it never fails an install that is already current.
    let tidied = layout.tidy();
    let mut misplaced = false;

    let live = super::paths::find_portable_root(layout.extract_to())
        .ok()
        .filter(|root| super::paths::portable_ready(root));
    if let Some(root) = live {
        let pin_matches = super::paths::portable_pin_matches(&root, kind.as_str());
        // Older installs ran `pip --upgrade` over custom-node requirements, which swapped
        // the GPU torch (CUDA, ROCm or XPU) for PyPI's CPU build. pip can't get it back; a
        // fresh extract can.
        let wrong_torch = super::pip_guard::torch_build_mismatch(&root, kind);
        // Still under a path too deep for pip (an older relocate failed): unpack
        // again into the short folder rather than moving 2 GB around.
        misplaced = layout.misplaced(&root);
        if pin_matches && !force && !wrong_torch && !misplaced {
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
        super::paths::emit_progress(
            app,
            RuntimeStage::Extract,
            if force {
                "Reinstalling pinned ComfyUI - your current copy stays until the new one is ready…"
            } else if pin_matches && wrong_torch {
                "PyTorch is no longer the GPU build ComfyUI came with - re-extracting ComfyUI to restore it…"
            } else if pin_matches {
                "ComfyUI folder path is too long for pip - re-extracting it to a short folder…"
            } else {
                "Updating ComfyUI to the version required by this app - your current copy stays until the new one is ready…"
            },
        );
    }

    tidied?;
    // Hashing 2 GB takes a few seconds: once, and only when the archive is unpacked.
    super::paths::emit_progress(app, RuntimeStage::Extract, "Checking the ComfyUI download…");
    check_archive(&archive, portable_pin(kind).sha256)?;

    // Decided once, here: unpack in place, or into the short folder when
    // `{runtimes}/portable` is too deep for pip (leaving a junction behind).
    let short = misplaced || layout.needs_short_path();
    check_unpack_space(&archive, &layout.staging_dir(short))?;
    if short {
        super::paths::emit_progress(
            app,
            RuntimeStage::Extract,
            "Data folder path is too long for pip - extracting ComfyUI to a short folder…",
        );
    }
    let root = replace_portable(
        &base,
        &layout,
        short,
        |dest| extract_7z(app, &archive, dest),
        // Release file locks before the swap (tracked stop happens in the step; catch orphans).
        |old| kill_layout_python(&layout, old),
        &|message: &str| super::paths::emit_progress(app, RuntimeStage::Extract, message),
    )?;
    REPLACED_THIS_JOB.store(true, Ordering::SeqCst);
    super::paths::unblock_embedded_python(&root);
    Ok(())
}

/// Unpack a fresh portable via `unpack`, check it, and swap it in for the live tree, moving the
/// user's custom nodes to a backup for configure. `stop_old` runs on the live tree just before
/// the swap (Windows won't rename a folder a running Python holds open).
///
/// Nothing live changes until the new tree has been checked, and a failed swap puts the old
/// tree and its custom nodes back. Returns the new live root.
fn replace_portable(
    base: &Path,
    layout: &PortableLayout,
    short: bool,
    unpack: impl FnOnce(&Path) -> Result<(), String>,
    stop_old: impl FnOnce(&Path),
    progress: &dyn Fn(&str),
) -> Result<PathBuf, String> {
    let staged = layout.stage(short, unpack)?;
    let checked = check_staged(&staged).and_then(|()| {
        let live = super::paths::find_portable_root(layout.extract_to()).ok();
        if let Some(root) = &live {
            stop_old(root);
        }
        let backup = match &live {
            Some(root) => keep_custom_nodes(base, root, progress)?,
            None => None,
        };
        Ok((live, backup))
    });
    let (live, backup) = match checked {
        Ok(found) => found,
        Err(e) => {
            let _ = remove_dir_retries(&staged, 3);
            return Err(e);
        }
    };

    progress("Switching to the new ComfyUI…");
    if let Err(e) = layout.swap_in(&staged, short) {
        let _ = remove_dir_retries(&staged, 3);
        if let (Some(root), Some(backup)) = (&live, &backup) {
            if let Err(undo) = undo_backup(root, base, backup) {
                log::warn!("custom nodes not moved back after a failed swap: {undo}");
                return Err(format!(
                    "{e} Your current ComfyUI was kept; your custom nodes are safe in {} \
                     and go back in on the next install that finishes.",
                    backup.path.display()
                ));
            }
        }
        return Err(e);
    }
    super::paths::find_portable_root(layout.extract_to())
}

/// The unpacked tree at `staged` can run: Python with its exact DLL, and ComfyUI's `main.py`.
fn check_staged(staged: &Path) -> Result<(), String> {
    let root = super::paths::find_portable_root(staged);
    let detail = match &root {
        Ok(root) if super::paths::portable_ready(root) => return Ok(()),
        Ok(root) => match super::paths::portable_python_exe(root) {
            // Common failure: python.exe extracted but python3*.dll missing (truncated archive).
            Err(e) => e,
            Ok(_) => "ComfyUI/main.py missing".into(),
        },
        Err(e) => e.clone(),
    };
    Err(format!(
        "extract finished but ComfyUI portable looks incomplete ({detail}). \
         Your current ComfyUI was not changed."
    ))
}

/// Back up the custom nodes of the live tree at `root` before it is replaced.
///
/// Skipped when an install's configure step never finished on this tree: it still has the
/// stock folder, and the user's own nodes already wait in a backup that a backup of stock
/// files must not stand in for (the retry after a failed configure).
fn keep_custom_nodes(
    base: &Path,
    root: &Path,
    progress: &dyn Fn(&str),
) -> Result<Option<Backup>, String> {
    if super::paths::read_pin_marker(root).is_none() {
        if let Some(waiting) = pending_backup(base) {
            log::info!(
                "custom nodes already backed up at {}; not backing up an unconfigured tree",
                waiting.display()
            );
            return Ok(None);
        }
    }
    progress("Backing up your custom nodes…");
    backup_custom_nodes(root, base)
}

fn space_message((needed, free): (u64, u64)) -> String {
    format!(
        "There isn't enough free space for ComfyUI: it needs about {} and only {} is free. \
         Free up some space, then try again. Your current ComfyUI was not changed.",
        format_bytes(needed),
        format_bytes(free)
    )
}

/// Refuse before unpacking when the drive of `staging` can't hold the whole tree next to the
/// live one (both exist until the swap).
fn check_unpack_space(archive: &Path, staging: &Path) -> Result<(), String> {
    let need = SpaceNeed {
        drive: drive_space(staging),
        bytes: unpacked_size(archive)? + UNPACK_HEADROOM_BYTES,
    };
    match space_shortfall(&[need]) {
        Some(short) => Err(space_message(short)),
        None => Ok(()),
    }
}

/// Why the drives can't hold a ComfyUI install right now, if they can't: the download (unless
/// it is already here) and the unpacked tree next to the live one. Checked before an install
/// is queued, so a full drive is found before a 2 GB download rather than after it.
pub fn install_space_problem(app: &AppHandle) -> Option<String> {
    let kind = portable_kind_for_app(app).ok()?;
    let archive = portable_archive_path(app, kind).ok()?;
    let layout = PortableLayout::for_runtimes_dir(&super::paths::runtimes_dir(app).ok()?);
    let staging = layout.staging_dir(layout.needs_short_path());
    let cached = archive.is_file();
    let unpacked = cached
        .then(|| unpacked_size(&archive).ok())
        .flatten()
        .unwrap_or_else(|| unpacked_estimate_bytes(kind));
    let mut needs = vec![SpaceNeed {
        drive: drive_space(&staging),
        bytes: unpacked + UNPACK_HEADROOM_BYTES,
    }];
    if !cached {
        needs.push(SpaceNeed {
            drive: drive_space(&archive),
            bytes: DOWNLOAD_ESTIMATE_BYTES,
        });
    }
    space_shortfall(&needs).map(space_message)
}

/// True once if an extract swapped a fresh tree in since the last call; the runtime job asks
/// when it ends.
pub fn take_replaced_flag() -> bool {
    REPLACED_THIS_JOB.swap(false, Ordering::SeqCst)
}

/// Delete the portable archives this install no longer needs: other versions and other GPU
/// builds (2 GB each), and their partial downloads. The one just installed stays, so Reinstall
/// doesn't download it again. Called once an install has finished.
pub fn remove_stale_portable_archives(app: &AppHandle) {
    let Ok(keep) = portable_kind_for_app(app).and_then(|kind| portable_archive_path(app, kind))
    else {
        return;
    };
    for stale in stale_portable_archives(&keep) {
        match fs::remove_file(&stale) {
            Ok(()) => log::info!("removed old ComfyUI download {}", stale.display()),
            Err(e) => log::warn!("could not remove {}: {e}", stale.display()),
        }
    }
}

/// Portable archives (and partial downloads of them) next to `keep`, other than `keep` and its
/// own partial files.
fn stale_portable_archives(keep: &Path) -> Vec<PathBuf> {
    let (Some(dir), Some(keep_name)) = (keep.parent(), keep.file_name().and_then(|n| n.to_str()))
    else {
        return Vec::new();
    };
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let archive = name.starts_with(ARCHIVE_PREFIX)
                && [".7z", ".7z.part", ".7z.part.json"]
                    .iter()
                    .any(|ext| name.ends_with(ext));
            let ours = name == keep_name || name.starts_with(&format!("{keep_name}."));
            (archive && !ours).then(|| e.path())
        })
        .collect()
}

/// Stop any python.exe running from the extract or a short tree it links to.
fn kill_layout_python(layout: &PortableLayout, root: &Path) {
    super::process::kill_portable_python(root);
    for tree in layout.linked_short_trees() {
        super::process::kill_portable_python(&tree);
    }
}

/// Configure extracted portable: model paths, restore custom nodes, pin.
///
/// Custom nodes that can't be put back stay in their backup; the user is told where, and the
/// install goes on.
pub fn configure_portable_core(
    app: &AppHandle,
    existing: Option<&RuntimeInstall>,
    _force: bool,
) -> Result<RuntimeInstall, String> {
    let base = super::paths::runtimes_dir(app)?;
    let extract_to = base.join("portable");
    let models = super::paths::models_dir(app)?;
    let (id, created_at) = runtime_row_ids(existing);

    let root = super::paths::find_portable_root(&extract_to)?;
    if !super::paths::portable_ready(&root) {
        return Err("ComfyUI portable extract missing - run extract first".into());
    }

    super::paths::emit_progress(app, RuntimeStage::Configure, "Writing shared model paths…");
    super::paths::write_extra_model_paths(&root, &models)?;
    // pip and the torch constraints are a separate download-manager step (`runtime_python_deps`).

    if pending_backup(&base).is_some() {
        super::paths::emit_progress(app, RuntimeStage::Configure, "Restoring custom nodes…");
    }
    if let Restore::Kept { backup, error } = restore_pending_custom_nodes(&base, &root) {
        log::warn!(
            "custom nodes not restored from {}: {error}",
            backup.display()
        );
        super::paths::emit_progress(
            app,
            RuntimeStage::Warning,
            &format!(
                "Your custom nodes could not be put back ({error}). They are safe in {}. \
                 Copy them into {} to use them again.",
                backup.display(),
                root.join("ComfyUI").join("custom_nodes").display()
            ),
        );
    }
    let kind = portable_kind_for_app(app)?;
    super::paths::write_pin_marker(&root, kind.as_str())?;
    Ok(ready_runtime(id, created_at, &root))
}

/// True when the portable at `install_path` can start at all: Python with its DLL, and
/// ComfyUI. Says nothing about its version or GPU build.
pub fn portable_runs(install_path: &str) -> bool {
    !install_path.is_empty() && super::paths::portable_ready(Path::new(install_path))
}

/// True when the portable at `install_path` was installed and configured by an earlier job and
/// still runs, and this job never replaced it: a failed or cancelled reinstall left the old
/// ComfyUI working.
pub fn old_install_survived(install_path: &str, replaced: bool) -> bool {
    !replaced
        && portable_runs(install_path)
        && super::paths::read_pin_marker(Path::new(install_path)).is_some()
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
        // An old `pip --upgrade` swapped the portable's GPU torch (CUDA, ROCm or XPU) for
        // CPU torch; the install's extract step re-extracts to repair it.
        && !super::pip_guard::torch_build_mismatch(path, kind)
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
        label: "ComfyUI".into(),
        expected,
        installed,
        matches,
    }
}

#[cfg(test)]
mod replace_tests {
    use super::*;
    use std::io::Write;

    fn tmp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "ogs-replace-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A portable that passes `portable_ready`, as the archive unpacks it (stock custom nodes,
    /// no pin marker).
    fn fake_unpack(dest: &Path, version: &str) -> Result<(), String> {
        let root = dest.join("ComfyUI_windows_portable");
        let embed = root.join("python_embeded");
        fs::create_dir_all(&embed).unwrap();
        let mut exe = vec![0u8; 20_000];
        exe.extend_from_slice(b"python313.dll");
        fs::write(embed.join("python.exe"), &exe).unwrap();
        let mut dll = fs::File::create(embed.join("python313.dll")).unwrap();
        dll.write_all(&vec![0u8; 1_100_000]).unwrap();
        let nodes = root.join("ComfyUI").join("custom_nodes");
        fs::create_dir_all(&nodes).unwrap();
        fs::write(root.join("ComfyUI").join("main.py"), b"#").unwrap();
        fs::write(nodes.join("websocket_image_save.py"), b"stock").unwrap();
        fs::write(root.join("version.txt"), version).unwrap();
        Ok(())
    }

    struct Fixture {
        dir: PathBuf,
        base: PathBuf,
        layout: PortableLayout,
    }

    impl Fixture {
        fn new(name: &str) -> Self {
            let dir = tmp(name);
            let base = dir.join("runtimes").join("comfyui");
            fs::create_dir_all(&base).unwrap();
            let layout = PortableLayout::new(&base, None);
            Self { dir, base, layout }
        }

        /// The extract step's file work, with `unpack` standing in for the archive.
        fn extract(
            &self,
            unpack: impl FnOnce(&Path) -> Result<(), String>,
        ) -> Result<PathBuf, String> {
            self.layout.tidy()?;
            replace_portable(&self.base, &self.layout, false, unpack, |_| {}, &|_| {})
        }

        /// The configure step's file work: restore custom nodes, then write the pin.
        fn configure(&self) -> Restore {
            let root = self.live();
            let restored = restore_pending_custom_nodes(&self.base, &root);
            super::super::paths::write_pin_marker(&root, "nvidia").unwrap();
            restored
        }

        fn live(&self) -> PathBuf {
            super::super::paths::find_portable_root(self.layout.extract_to()).unwrap()
        }

        fn live_version(&self) -> String {
            fs::read_to_string(self.live().join("version.txt")).unwrap()
        }

        fn nodes(&self) -> PathBuf {
            self.live().join("ComfyUI").join("custom_nodes")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn a_runtime_whose_torch_is_not_its_gpu_build_is_not_usable() {
        let dir = tmp("torch-build");
        fake_unpack(&dir, "v1").unwrap();
        let root = dir.join("ComfyUI_windows_portable");
        let install_path = root.to_str().unwrap();
        let version_py = super::super::pip_guard::site_packages(&root)
            .join("torch")
            .join("version.py");
        fs::create_dir_all(version_py.parent().unwrap()).unwrap();

        for (kind, gpu_build) in [
            (
                PortableKind::Amd,
                "__version__ = '2.9.1+rocmsdk20260116'\nhip: Optional[str] = '7.2.26015'\n",
            ),
            (
                PortableKind::Intel,
                "__version__ = '2.9.0+xpu'\nxpu: Optional[str] = '20250101'\n",
            ),
            (
                PortableKind::NvidiaModern,
                "__version__ = '2.9.0+cu130'\ncuda: Optional[str] = '13.0'\n",
            ),
        ] {
            super::super::paths::write_pin_marker(&root, kind.as_str()).unwrap();
            fs::write(&version_py, gpu_build).unwrap();
            assert!(portable_install_usable(install_path, kind), "{kind:?}");
            // pip swapped in PyPI's CPU torch: launch and the catalog see it as not installed.
            fs::write(&version_py, "__version__ = '2.9.1+cpu'\ncuda = None\n").unwrap();
            assert!(!portable_install_usable(install_path, kind), "{kind:?}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// v1 installed and configured, with the user's own node in it.
    fn installed_with_my_node(name: &str) -> Fixture {
        let f = Fixture::new(name);
        f.extract(|d| fake_unpack(d, "v1")).unwrap();
        assert_eq!(f.configure(), Restore::Nothing);
        fs::create_dir_all(f.nodes().join("my_node")).unwrap();
        fs::write(f.nodes().join("my_node").join("__init__.py"), b"mine").unwrap();
        f
    }

    #[test]
    fn retry_after_a_failed_configure_keeps_the_users_nodes() {
        let f = installed_with_my_node("retry");

        // Update: extract swaps v2 in and backs the user's node up...
        f.extract(|d| fake_unpack(d, "v2")).unwrap();
        assert_eq!(f.live_version(), "v2");
        assert!(!f.nodes().join("my_node").exists());
        let waiting = pending_backup(&f.base).expect("backup waits for configure");
        // ...then configure fails before it restores anything (no pin written).

        // Retry: extract runs again over the unconfigured v2 tree.
        f.extract(|d| fake_unpack(d, "v2")).unwrap();
        assert_eq!(
            pending_backup(&f.base).as_deref(),
            Some(waiting.as_path()),
            "the stock folder must not replace the user's backup"
        );
        assert!(waiting.join("my_node").join("__init__.py").is_file());

        // Configure succeeds this time and puts the user's node back.
        assert_eq!(f.configure(), Restore::Restored);
        assert_eq!(
            fs::read(f.nodes().join("my_node").join("__init__.py")).unwrap(),
            b"mine"
        );
        assert_eq!(pending_backup(&f.base), None);
        assert!(!waiting.exists());
    }

    #[test]
    fn a_failed_unpack_leaves_the_old_comfyui_and_its_nodes() {
        let f = installed_with_my_node("failed-unpack");

        let err = f
            .extract(|d| {
                // Truncated archive: some files, but no Python.
                fs::create_dir_all(d.join("ComfyUI_windows_portable").join("ComfyUI")).unwrap();
                Ok(())
            })
            .unwrap_err();
        assert!(err.contains("not changed"), "{err}");
        assert_eq!(f.live_version(), "v1");
        assert!(f.nodes().join("my_node").join("__init__.py").is_file());
        assert_eq!(pending_backup(&f.base), None, "nothing was backed up");

        let err = f.extract(|_| Err("disk full".into())).unwrap_err();
        assert_eq!(err, "disk full");
        assert_eq!(f.live_version(), "v1");
        assert!(f.nodes().join("my_node").is_dir());
    }

    #[test]
    fn space_message_says_the_old_install_was_kept() {
        let msg = space_message((7_000, 6_000));
        assert!(msg.contains("not changed"), "{msg}");
    }

    #[test]
    fn only_the_archive_just_installed_is_kept() {
        let dir = tmp("archives");
        let keep = dir.join("ComfyUI_windows_portable_nvidia_v0.28.0.7z");
        for name in [
            "ComfyUI_windows_portable_nvidia_v0.28.0.7z",
            "ComfyUI_windows_portable_nvidia_v0.27.0.7z",
            "ComfyUI_windows_portable_amd_v0.28.0.7z",
            "ComfyUI_windows_portable_amd_v0.28.0.7z.part",
            "ComfyUI_windows_portable_amd_v0.28.0.7z.part.json",
            "flux1-dev.safetensors",
            "vc_redist.x64.exe",
        ] {
            fs::write(dir.join(name), b"x").unwrap();
        }
        let mut stale: Vec<String> = stale_portable_archives(&keep)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        stale.sort();
        assert_eq!(
            stale,
            [
                "ComfyUI_windows_portable_amd_v0.28.0.7z",
                "ComfyUI_windows_portable_amd_v0.28.0.7z.part",
                "ComfyUI_windows_portable_amd_v0.28.0.7z.part.json",
                "ComfyUI_windows_portable_nvidia_v0.27.0.7z",
            ]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_configured_install_counts_as_surviving_until_replaced() {
        let f = installed_with_my_node("survived");
        let path = f.live().display().to_string();
        assert!(old_install_survived(&path, false));
        assert!(!old_install_survived(&path, true));
        f.extract(|d| fake_unpack(d, "v2")).unwrap();
        // The fresh tree has no pin until configure: a failure now leaves nothing configured.
        assert!(!old_install_survived(
            &f.live().display().to_string(),
            false
        ));
    }
}
