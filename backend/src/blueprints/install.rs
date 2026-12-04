use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter};

use crate::comfy;
use crate::download;
use crate::safe_path;

use super::cache::{cached_remote_size, probe_remote_size};
use super::crud::load_manifest;
use super::types::{BlueprintProgress, CustomNodeDep, ModelEntry};

/// Download all models for a Blueprint into the shared models library.
/// Emits `blueprints://progress` (with overall byte totals) and reuses
/// `downloads://progress` per file for live transfer updates.
pub fn install_models(app: &AppHandle, blueprint_id: &str) -> Result<(), String> {
    let (_dir, manifest) = load_manifest(app, blueprint_id)?;
    let models_root = comfy::models_dir(app)?;
    fs::create_dir_all(&models_root).map_err(|e| e.to_string())?;
    // Check every destination before any work, so a bad entry can't stop an install halfway.
    let dests = manifest
        .models
        .iter()
        .map(|model| model_dest(&models_root, model))
        .collect::<Result<Vec<PathBuf>, String>>()?;

    if !manifest.custom_nodes.is_empty() {
        emit_progress(
            app,
            blueprint_id,
            "deps",
            "Installing custom nodes…",
            0,
            manifest.models.len(),
            None,
            None,
            None,
        );
        install_custom_nodes(app, &manifest.custom_nodes)?;
    }

    let total = manifest.models.len();
    if total == 0 {
        emit_progress(
            app,
            blueprint_id,
            "done",
            "No models to download",
            0,
            0,
            Some(0),
            Some(0),
            None,
        );
        return Ok(());
    }

    // Probe with auth available so gated HF sizes are included in the overall total.
    let expected_sizes: Vec<Option<u64>> = manifest
        .models
        .iter()
        .zip(&dests)
        .map(|(model, dest)| {
            if model.url.trim().is_empty() {
                Some(download::local_file_len(dest).unwrap_or(0))
            } else {
                probe_remote_size(&model.url)
            }
        })
        .collect();
    let mut bytes_total: Option<u64> = if expected_sizes.iter().all(|s| s.is_some()) {
        Some(expected_sizes.iter().filter_map(|s| *s).sum())
    } else {
        None
    };

    let mut bytes_done = 0u64;

    for (i, (model, dest)) in manifest.models.iter().zip(&dests).enumerate() {
        download::checkpoint()?;

        // Local-only entries (no URL) - skip download; just report presence.
        if model.url.trim().is_empty() {
            let local = download::local_file_len(dest).unwrap_or(0);
            bytes_done += local;
            emit_progress(
                app,
                blueprint_id,
                if local > 0 { "skip" } else { "missing" },
                if local > 0 {
                    format!("Local model present: {}", model.filename)
                } else {
                    format!(
                        "No URL for {} - place file in models/{}/",
                        model.filename, model.path
                    )
                },
                i + 1,
                total,
                Some(bytes_done),
                bytes_total,
                Some(&model.filename),
            );
            continue;
        }

        let remote = expected_sizes[i].or_else(|| probe_remote_size(&model.url));
        let local = download::local_file_len(dest).unwrap_or(0);

        if let Some(expected) = remote {
            if download::finished_file_matches(dest, Some(expected), model.sha256.as_deref()) {
                bytes_done += local;
                emit_progress(
                    app,
                    blueprint_id,
                    "skip",
                    format!(
                        "Already present: {} ({})",
                        model.filename,
                        format_bytes(expected)
                    ),
                    i + 1,
                    total,
                    Some(bytes_done),
                    bytes_total,
                    Some(&model.filename),
                );
                continue;
            }
            // Anything else (missing, partial, corrupt, wrong hash) is re-downloaded via
            // `.part` and only replaces `dest` once it passes its checks.
            // Offset before this file - UI adds live per-file downloaded on top.
            emit_progress(
                app,
                blueprint_id,
                "download",
                format!("Downloading {}", model.filename),
                i + 1,
                total,
                Some(bytes_done),
                bytes_total,
                Some(&model.filename),
            );
        } else {
            emit_progress(
                app,
                blueprint_id,
                "download",
                format!("Downloading {}", model.filename),
                i + 1,
                total,
                Some(bytes_done),
                bytes_total,
                Some(&model.filename),
            );
        }

        download::download_file(app, &model.url, dest, model.sha256.as_deref())?;

        let after = download::local_file_len(dest).unwrap_or(0);
        if after == 0 {
            return Err(format!("download produced empty file: {}", model.filename));
        }
        if let Some(expected) = remote.or_else(|| probe_remote_size(&model.url)) {
            if after != expected {
                return Err(format!(
                    "size mismatch for {}: local {after} bytes, remote {expected} bytes",
                    model.filename
                ));
            }
        }
        bytes_done += after;
        if let Some(t) = bytes_total.as_mut() {
            *t = (*t).max(bytes_done);
        } else {
            bytes_total = Some(bytes_done);
        }
        emit_progress(
            app,
            blueprint_id,
            "download",
            format!("Downloaded {}", model.filename),
            i + 1,
            total,
            Some(bytes_done),
            bytes_total,
            Some(&model.filename),
        );
    }

    emit_progress(
        app,
        blueprint_id,
        "done",
        format!("Installed {}", manifest.name),
        total,
        total,
        Some(bytes_done),
        bytes_total.or(Some(bytes_done)),
        None,
    );
    Ok(())
}

pub(crate) fn install_custom_nodes(app: &AppHandle, nodes: &[CustomNodeDep]) -> Result<(), String> {
    if nodes.is_empty() {
        return Ok(());
    }
    let portable = comfy::live_portable_root_for_app(app).map_err(|_| {
        "ComfyUI portable not found - install the runtime before custom nodes".to_string()
    })?;
    let custom_dir = portable.join("ComfyUI").join("custom_nodes");
    fs::create_dir_all(&custom_dir).map_err(|e| e.to_string())?;

    for node in nodes {
        download::checkpoint()?;
        let name = node.name.trim();
        let url = node.url.trim();
        if name.is_empty() || url.is_empty() {
            return Err("custom node entries need both name and url".into());
        }
        if name.contains('/') || name.contains('\\') || name.contains("..") {
            return Err(format!("invalid custom node name: {name}"));
        }
        let dest = custom_dir.join(name);
        if dest.is_dir() {
            continue;
        }
        // Killed when the job is paused or cancelled. A half-done clone is removed, or the
        // next attempt would skip it as installed.
        let status = download::run_status(
            crate::process_cmd::new("git")
                .args(["clone", "--depth", "1", url])
                .arg(&dest),
        );
        if !matches!(status, Ok(s) if s.success()) {
            let _ = fs::remove_dir_all(&dest);
        }
        let status =
            status.map_err(|e| format!("git clone failed for {name} (is git installed?): {e}"))?;
        if !status.success() {
            return Err(format!("git clone failed for {name} ({url})"));
        }
    }
    Ok(())
}

/// `model`'s file relative to the models folder, refused when its `path` or `filename`
/// could lead outside it (see [`safe_path::model_file`]).
pub(crate) fn model_rel_path(model: &ModelEntry) -> Result<PathBuf, String> {
    safe_path::model_file(&model.path, &model.filename)
        .map_err(|_| format!("invalid model entry: {}", model.filename))
}

/// Where `model` is written in the models library: [`model_rel_path`] joined under
/// `models_root`, also refused when a link inside the library leads outside it.
pub(crate) fn model_dest(models_root: &Path, model: &ModelEntry) -> Result<PathBuf, String> {
    safe_path::contained_join(models_root, &model_rel_path(model)?)
}

pub(crate) fn model_is_ready(model: &ModelEntry, models_root: &Path) -> bool {
    // An entry that could point outside the library never counts as installed.
    let Ok(rel) = model_rel_path(model) else {
        return false;
    };
    let dest = models_root.join(rel);
    match download::local_file_len(&dest) {
        Some(n) if n > 0 => {
            if model.url.trim().is_empty() {
                true
            } else if let Some(remote) = cached_remote_size(&model.url) {
                n == remote
            } else {
                // Cache miss (cold start / probe in flight): downloads land via `.part`,
                // so a complete file under the final name is a finished one.
                download::local_file_complete(&dest)
            }
        }
        _ => false,
    }
}

pub(crate) fn validate_model_paths(model: &ModelEntry) -> Result<(), String> {
    validate_model_paths_allow_empty_url(model)?;
    if model.url.trim().is_empty() {
        return Err(format!(
            "model '{}' is missing a download url",
            model.filename
        ));
    }
    Ok(())
}

pub(crate) fn validate_model_paths_allow_empty_url(model: &ModelEntry) -> Result<(), String> {
    model_rel_path(model).map(|_| ())
}

/// Human size with 1024-based units, e.g. `1.50 GB`.
pub(crate) fn format_bytes(n: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let n = n as f64;
    if n >= GB {
        format!("{:.2} GB", n / GB)
    } else if n >= MB {
        format!("{:.1} MB", n / MB)
    } else if n >= KB {
        format!("{:.1} KB", n / KB)
    } else {
        format!("{n} B")
    }
}

fn emit_progress(
    app: &AppHandle,
    blueprint_id: &str,
    stage: &str,
    message: impl Into<String>,
    model_index: usize,
    model_total: usize,
    downloaded: Option<u64>,
    total: Option<u64>,
    filename: Option<&str>,
) {
    let _ = app.emit(
        "blueprints://progress",
        BlueprintProgress {
            blueprint_id: blueprint_id.into(),
            stage: stage.into(),
            message: message.into(),
            model_index: model_index as u32,
            model_total: model_total as u32,
            filename: filename.map(|s| s.to_string()),
            downloaded,
            total,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str, filename: &str) -> ModelEntry {
        ModelEntry {
            filename: filename.into(),
            path: path.into(),
            url: "https://example.com/m.safetensors".into(),
            sha256: None,
            gated: false,
            role: "unet".into(),
        }
    }

    #[test]
    fn model_entries_must_stay_inside_the_models_folder() {
        assert!(validate_model_paths(&entry("diffusion_models", "flux.safetensors")).is_ok());
        assert!(validate_model_paths(&entry("loras/flux", "x.safetensors")).is_ok());
        for (path, filename) in [
            ("", "x.safetensors"),
            ("vae", ""),
            (
                "\\Users\\me\\AppData\\Roaming\\Microsoft\\Windows\\Start Menu",
                "x.bat",
            ),
            ("C:vae", "x.safetensors"),
            ("vae", "C:x.safetensors"),
            ("vae", "x.safetensors:hidden"),
            ("../vae", "x.safetensors"),
            ("vae", ".."),
            ("\\\\server\\share", "x.safetensors"),
            ("/etc", "x"),
        ] {
            let model = entry(path, filename);
            assert!(
                validate_model_paths(&model).is_err(),
                "{path:?} + {filename:?}"
            );
            assert!(model_dest(Path::new("."), &model).is_err());
            assert!(!model_is_ready(&model, Path::new(".")));
        }
    }
}
