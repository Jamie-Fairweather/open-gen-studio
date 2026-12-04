use crate::blueprints;
use crate::comfy::{self, RuntimeStage};
use crate::commands::AppState;
use crate::db::{DownloadStatus, DownloadStepKind, DownloadStepRow, RuntimeInstall};
use crate::download::{self, JobControl, StepError};
use crate::gpu_jobs;
use crate::ipc::RuntimeUpdated;
use crate::model_assets;
use crate::prompt_tools;
use crate::upscale;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::api::emit_snapshot;

/// Fill missing `bytes_total` on http steps so overall job % can include waiting files.
pub(crate) fn seed_http_totals(app: &AppHandle, job_id: &str) {
    let steps = {
        let state = app.state::<AppState>();
        let Ok(db) = state.db.lock() else {
            return;
        };
        db.list_download_steps(job_id).unwrap_or_default()
    };
    let mut changed = false;
    for step in steps {
        if step.step_kind != DownloadStepKind::Http || step.bytes_total.is_some() {
            continue;
        }
        let spec: Value = serde_json::from_str(&step.spec_json).unwrap_or(json!({}));
        let Some(url) = spec.get("url").and_then(|v| v.as_str()) else {
            continue;
        };
        // Remote size only: a local file may be a leftover partial, and using its
        // length as the total makes the job jump to ~100% early.
        let Some(total) = blueprints::probe_remote_size(url) else {
            continue;
        };
        let state = app.state::<AppState>();
        if let Ok(db) = state.db.lock() {
            let _ = db.update_download_step_status(
                &step.id,
                step.status,
                None,
                None,
                Some(total as i64),
            );
            changed = true;
        };
    }
    if changed {
        emit_snapshot(app);
    }
}

/// Run one step with `control` as its job control, so its downloads, unpacking, pip and git
/// stop when the job is paused or cancelled.
///
/// # Errors
/// [`StepError::Paused`] / [`StepError::Cancelled`] when the job was stopped (whatever the
/// step itself reported), [`StepError::Failed`] when the step failed on its own.
pub(crate) fn run_step(
    app: &AppHandle,
    job_id: &str,
    step: &DownloadStepRow,
    control: &JobControl,
) -> Result<(), StepError> {
    download::with_control(control, || run_step_inner(app, job_id, step))
        .map_err(|err| control.classify(err.into()))
}

fn run_step_inner(app: &AppHandle, job_id: &str, step: &DownloadStepRow) -> Result<(), String> {
    let spec: Value = serde_json::from_str(&step.spec_json).unwrap_or(json!({}));
    match step.step_kind {
        DownloadStepKind::Http => {
            // Ensure sibling file sizes are known for combined job progress.
            seed_http_totals(app, job_id);

            let url = spec
                .get("url")
                .and_then(|v| v.as_str())
                .ok_or("http step missing url")?;
            let dest = PathBuf::from(
                spec.get("dest")
                    .and_then(|v| v.as_str())
                    .ok_or("http step missing dest")?,
            );
            let sha256 = spec.get("sha256").and_then(|v| v.as_str());
            download::sync_provider_tokens(app);
            // Skip only when the remote size is known and matches (and the hash, when
            // given). Offline, an existing file is re-fetched rather than trusted.
            if download::already_downloaded(url, &dest, sha256) {
                // That fresh check verified the file just as a finished download is, so
                // record it: otherwise this step "finishes" and the file never counts as
                // installed (a file put in place by hand, or a re-upload fetched earlier).
                model_assets::record_download(app, url, &dest, sha256)?;
                let len = dest.metadata().map(|m| m.len()).unwrap_or(0);
                // Already on disk — mark complete so Downloads shows the step as done.
                let state = app.state::<AppState>();
                let db = state.db.lock().map_err(|e| e.to_string())?;
                let _ = db.update_download_step_status(
                    &step.id,
                    DownloadStatus::Done,
                    None,
                    Some(len as i64),
                    Some(len as i64),
                );
                return Ok(());
            }

            // Probe size up front so the UI can show "done / total" and %.
            // Bytes so far live in the `.part` file until the download is verified.
            let part = download::part_path(&dest);
            let existing = part.metadata().map(|m| m.len() as i64).unwrap_or(0);
            let total = download::remote_content_length(url).ok().flatten();
            if let Some(n) = total {
                // A fresh probe replaces an older saved size (e.g. before a re-upload).
                blueprints::remember_remote_size(url, n);
            }
            let total = total.map(|n| n as i64);
            {
                let state = app.state::<AppState>();
                let db = state.db.lock().map_err(|e| e.to_string())?;
                let _ = db.update_download_step_status(
                    &step.id,
                    DownloadStatus::Running,
                    None,
                    Some(existing),
                    total,
                );
            }
            emit_snapshot(app);

            use std::sync::atomic::{AtomicBool, Ordering};
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let stop_t = stop.clone();
            let app_tick = app.clone();
            let sid = step.id.clone();
            let part_tick = part.clone();
            let tick = thread::spawn(move || {
                while !stop_t.load(Ordering::SeqCst) {
                    if let Ok(meta) = std::fs::metadata(&part_tick) {
                        let state = app_tick.state::<AppState>();
                        if let Ok(db) = state.db.lock() {
                            let _ = db.update_download_step_status(
                                &sid,
                                DownloadStatus::Running,
                                None,
                                Some(meta.len() as i64),
                                None, // keep probed bytes_total via COALESCE
                            );
                        };
                    }
                    emit_snapshot(&app_tick);
                    thread::sleep(Duration::from_millis(800));
                }
            });

            // Records the file in the install ledger once it is verified and in place.
            let result = download::download_file(app, url, &dest, sha256);
            stop.store(true, Ordering::SeqCst);
            let _ = tick.join();
            result?;
            if !download::local_file_complete(&dest) {
                return Err("download incomplete".into());
            }
            if let Ok(len) = dest.metadata().map(|m| m.len()) {
                // What the server actually sent is the size to show for this URL from now on.
                blueprints::remember_remote_size(url, len);
                blueprints::save_remote_size_cache(app);
                let len = len as i64;
                let state = app.state::<AppState>();
                let db = state.db.lock().map_err(|e| e.to_string())?;
                let _ = db.update_download_step_status(
                    &step.id,
                    DownloadStatus::Running,
                    None,
                    Some(len),
                    Some(len),
                );
            }
            Ok(())
        }
        DownloadStepKind::GitNode => {
            let pin_id = spec
                .get("pinId")
                .and_then(|v| v.as_str())
                .ok_or("git_node missing pinId")?;
            upscale::ensure_pinned_node(app, pin_id)
        }
        DownloadStepKind::Pip => {
            let action = spec.get("action").and_then(|v| v.as_str()).unwrap_or("");
            match action {
                "qwenvl_deps" => {
                    let _ = prompt_tools::install_qwenvl_python_deps(app)?;
                    Ok(())
                }
                other => Err(format!("unknown pip action: {other}")),
            }
        }
        DownloadStepKind::Action => {
            let action = spec
                .get("action")
                .and_then(|v| v.as_str())
                .ok_or("action step missing action")?;
            match action {
                "blueprint_nodes" => {
                    let id = spec
                        .get("id")
                        .and_then(|v| v.as_str())
                        .ok_or("blueprint id missing")?;
                    let (_dir, manifest) = blueprints::load_manifest(app, id)?;
                    blueprints::install_custom_nodes(app, &manifest.custom_nodes)
                }
                "runtime_extract" => {
                    let engine = spec
                        .get("engine")
                        .and_then(|v| v.as_str())
                        .ok_or("runtime engine missing")?;
                    if engine != comfy::ENGINE {
                        return Err(format!("unknown engine: {engine}"));
                    }
                    let force = spec.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
                    comfy::emit_runtime_progress(app, RuntimeStage::Extract, "Extracting ComfyUI…");
                    let existing = {
                        let state = app.state::<AppState>();
                        let db = state.db.lock().map_err(|e| e.to_string())?;
                        db.get_runtime_by_engine(comfy::ENGINE)?
                    };
                    // The GPU lane is held for this job; let a job already running finish
                    // before ComfyUI is stopped under it.
                    if gpu_jobs::has_running_job() {
                        comfy::emit_runtime_progress(
                            app,
                            RuntimeStage::Extract,
                            "Waiting for the current job to finish…",
                        );
                    }
                    gpu_jobs::wait_for_running_job(|| {
                        download::checkpoint().err().map(String::from)
                    })?;
                    // Stop any running Comfy before wipe/extract (Windows file locks).
                    {
                        let state = app.state::<AppState>();
                        comfy::supervisor::stop(app, &state.db, &state.processes)?;
                    }
                    if let Some(ref rt) = existing {
                        if !rt.install_path.is_empty() {
                            comfy::kill_portable_python(Path::new(&rt.install_path));
                        }
                    }
                    comfy::extract_portable_core(app, existing.as_ref(), force)
                }
                "runtime_configure" => {
                    let engine = spec
                        .get("engine")
                        .and_then(|v| v.as_str())
                        .ok_or("runtime engine missing")?;
                    if engine != comfy::ENGINE {
                        return Err(format!("unknown engine: {engine}"));
                    }
                    let force = spec.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
                    comfy::emit_runtime_progress(
                        app,
                        RuntimeStage::Configure,
                        "Configuring ComfyUI…",
                    );
                    let existing = {
                        let state = app.state::<AppState>();
                        let db = state.db.lock().map_err(|e| e.to_string())?;
                        db.get_runtime_by_engine(comfy::ENGINE)?
                    };
                    let runtime = comfy::configure_portable_core(app, existing.as_ref(), force)?;
                    record_runtime_path(app, &runtime)
                }
                "runtime_python_deps" => {
                    let engine = spec
                        .get("engine")
                        .and_then(|v| v.as_str())
                        .ok_or("runtime engine missing")?;
                    if engine != comfy::ENGINE {
                        return Err(format!("unknown engine: {engine}"));
                    }
                    comfy::emit_runtime_progress(
                        app,
                        RuntimeStage::PythonDeps,
                        "Installing Python packages…",
                    );
                    let root = {
                        let state = app.state::<AppState>();
                        let db = state.db.lock().map_err(|e| e.to_string())?;
                        let rt = db
                            .get_runtime_by_engine(comfy::ENGINE)?
                            .ok_or("ComfyUI runtime missing - configure first")?;
                        if rt.install_path.is_empty() {
                            return Err("ComfyUI install path empty".into());
                        }
                        PathBuf::from(rt.install_path)
                    };
                    comfy::ensure_comfy_manager(app, &root)?;
                    // Fail here, loudly, if the NVIDIA portable's torch can't use CUDA.
                    comfy::emit_runtime_progress(
                        app,
                        RuntimeStage::PythonDeps,
                        "Checking PyTorch can use the GPU…",
                    );
                    comfy::verify_torch_cuda(app, &root)
                }
                "runtime_extensions" => {
                    let engine = spec
                        .get("engine")
                        .and_then(|v| v.as_str())
                        .ok_or("runtime engine missing")?;
                    if engine != comfy::ENGINE {
                        return Err(format!("unknown engine: {engine}"));
                    }
                    comfy::emit_runtime_progress(
                        app,
                        RuntimeStage::Configure,
                        "Installing extensions…",
                    );
                    upscale::ensure_managed_nodes(app)?;
                    // Same as install_portable: reinstall QwenVL pip deps after a wipe/restore.
                    let _ = prompt_tools::install_qwenvl_python_deps(app)?;
                    Ok(())
                }
                other => Err(format!("unknown action: {other}")),
            }
        }
    }
}

/// Save the configured install path / version and emit the stored row. The row keeps
/// reading "installing" until the whole runtime job ends (see `runtime_job`).
fn record_runtime_path(app: &AppHandle, runtime: &RuntimeInstall) -> Result<(), String> {
    let row = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.upsert_runtime(runtime)?;
        db.get_runtime_by_engine(comfy::ENGINE)?
    };
    if let Some(row) = row {
        let _ = RuntimeUpdated(row).emit(app);
    }
    Ok(())
}
