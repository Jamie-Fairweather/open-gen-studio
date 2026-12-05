use crate::app_paths::{drive_space, space_shortfall, DriveSpace, SpaceNeed};
use crate::blueprints::{self, format_bytes};
use crate::comfy::{self, RuntimeStage};
use crate::commands::AppState;
use crate::db::{DownloadStatus, DownloadStepKind, DownloadStepRow, RuntimeInstall};
use crate::download::{self, JobControl, StepError};
use crate::gpu_jobs;
use crate::ipc::RuntimeUpdated;
use crate::model_assets;
use crate::upscale;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::api::{emit_job_progress, emit_snapshot, set_step_check};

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
    // Remote size only: a local file may be a leftover partial, and using its length as the
    // total makes the job jump to ~100% early.
    for (step, total) in missing_totals(&steps, blueprints::probe_remote_size) {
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

/// The http steps in `steps` with no size yet, each with the size `probe` finds for its URL.
/// Steps whose size can't be probed are left out.
fn missing_totals(
    steps: &[DownloadStepRow],
    probe: impl Fn(&str) -> Option<u64>,
) -> Vec<(&DownloadStepRow, u64)> {
    steps
        .iter()
        .filter(|s| s.step_kind == DownloadStepKind::Http && s.bytes_total.is_none())
        .filter_map(|s| match StepWork::parse(s.step_kind, &s.spec_json) {
            Ok(StepWork::Http { url, .. }) => probe(&url).map(|total| (s, total)),
            _ => None,
        })
        .collect()
}

/// What one download step does, read from its stored kind and spec. Parsed before anything
/// runs, so a step with a broken spec fails before it touches the app.
#[derive(Debug, Clone, PartialEq, Eq)]
enum StepWork {
    /// Download `url` to `dest`, checked against `sha256` when given.
    Http {
        /// Where the file comes from.
        url: String,
        /// Where it goes.
        dest: PathBuf,
        /// Its expected SHA-256 (hex), when the catalog knows it.
        sha256: Option<String>,
    },
    /// Install the pinned custom node `pin_id` (see [`crate::pins`]).
    GitNode {
        /// The node's pin id.
        pin_id: String,
    },
    /// Install the ControlNet preprocessors' Python packages and weights (after their node).
    ControlNetAuxPrepare,
    /// Install the custom nodes Blueprint `id` needs.
    BlueprintNodes {
        /// The Blueprint.
        id: String,
    },
    /// Check that the user accepted, on Hugging Face, each license Blueprint `id`'s files
    /// still to download need (see [`blueprints::check_acceptances`]).
    BlueprintAcceptance {
        /// The Blueprint.
        id: String,
    },
    /// Check that the user accepted, on Hugging Face, each license ControlNet or style
    /// reference row `id`'s files still to download need.
    ControlModelAcceptance {
        /// The catalog row.
        id: String,
    },
    /// Unpack the ComfyUI portable.
    RuntimeExtract {
        /// Replace a working install too.
        force: bool,
    },
    /// Set up the unpacked portable and record it.
    RuntimeConfigure {
        /// Replace a working install too.
        force: bool,
    },
    /// Prepare the portable's Python and check torch can use the GPU.
    RuntimePythonDeps,
    /// A step an older version queued that has nothing left to do.
    Nothing,
}

/// Pin id of the SUPIR custom node older versions installed (see [`StepWork::parse`]).
const OLD_SUPIR_PIN: &str = "supir";

impl StepWork {
    /// Read a step of `kind` from its `spec_json`.
    ///
    /// # Errors
    /// When the spec misses a field the step needs, or names an action or engine this
    /// version doesn't know.
    fn parse(kind: DownloadStepKind, spec_json: &str) -> Result<Self, String> {
        let spec: Value = serde_json::from_str(spec_json).unwrap_or(json!({}));
        let text = |key: &str| spec.get(key).and_then(Value::as_str);
        let force = || spec.get("force").and_then(Value::as_bool).unwrap_or(false);
        match kind {
            DownloadStepKind::Http => Ok(Self::Http {
                url: text("url").ok_or("http step missing url")?.to_string(),
                dest: PathBuf::from(text("dest").ok_or("http step missing dest")?),
                sha256: text("sha256").map(String::from),
            }),
            // A SUPIR job an older version queued still lists the SUPIR custom node and its
            // pip step. SUPIR runs on ComfyUI's own nodes now, so both have nothing left to
            // do and the job goes on to the weights.
            DownloadStepKind::GitNode => match text("pinId").ok_or("git_node missing pinId")? {
                OLD_SUPIR_PIN => Ok(Self::Nothing),
                pin_id => Ok(Self::GitNode {
                    pin_id: pin_id.to_string(),
                }),
            },
            DownloadStepKind::Pip => match text("action").unwrap_or("") {
                "supir_deps" => Ok(Self::Nothing),
                other => Err(format!("unknown pip action: {other}")),
            },
            DownloadStepKind::Action => {
                let action = text("action").ok_or("action step missing action")?;
                let runtime_engine = || match text("engine") {
                    None => Err("runtime engine missing".to_string()),
                    Some(engine) if engine != comfy::ENGINE => {
                        Err(format!("unknown engine: {engine}"))
                    }
                    Some(_) => Ok(()),
                };
                match action {
                    "blueprint_nodes" => Ok(Self::BlueprintNodes {
                        id: text("id").ok_or("blueprint id missing")?.to_string(),
                    }),
                    "blueprint_acceptance" => Ok(Self::BlueprintAcceptance {
                        id: text("id").ok_or("blueprint id missing")?.to_string(),
                    }),
                    "control_model_acceptance" => Ok(Self::ControlModelAcceptance {
                        id: text("id").ok_or("control model id missing")?.to_string(),
                    }),
                    "controlnet_aux_prepare" => Ok(Self::ControlNetAuxPrepare),
                    "runtime_extract" => {
                        runtime_engine().map(|()| Self::RuntimeExtract { force: force() })
                    }
                    "runtime_configure" => {
                        runtime_engine().map(|()| Self::RuntimeConfigure { force: force() })
                    }
                    "runtime_python_deps" => runtime_engine().map(|()| Self::RuntimePythonDeps),
                    // A runtime job queued by an older version still lists this step. Optional
                    // packs now install through their own jobs, so there is nothing left to do.
                    "runtime_extensions" => Ok(Self::Nothing),
                    other => Err(format!("unknown action: {other}")),
                }
            }
        }
    }
}

/// Room kept free on top of what a job downloads, so a job that just fits doesn't leave the
/// drive (and the library database on it) completely full.
const SPACE_HEADROOM_BYTES: u64 = 512 * 1024 * 1024;

/// What each unfinished http step still has to write, and on which drive: its size less what
/// its `.part` already holds. A step whose size isn't known yet, or whose file is already
/// complete on disk, needs nothing here.
pub(crate) fn space_needs(
    steps: &[DownloadStepRow],
    drive_of: impl Fn(&Path) -> DriveSpace,
) -> Vec<SpaceNeed> {
    steps
        .iter()
        .filter(|s| {
            s.step_kind == DownloadStepKind::Http
                && !matches!(s.status, DownloadStatus::Done | DownloadStatus::Cancelled)
        })
        .filter_map(|s| {
            let total = u64::try_from(s.bytes_total?).ok()?;
            let spec: Value = serde_json::from_str(&s.spec_json).ok()?;
            let dest = PathBuf::from(spec.get("dest")?.as_str()?);
            if download::local_file_len(&dest) == Some(total) {
                return None;
            }
            let have = download::local_file_len(&download::part_path(&dest)).unwrap_or(0);
            let bytes = total.saturating_sub(have);
            (bytes > 0).then(|| SpaceNeed {
                drive: drive_of(&dest),
                bytes,
            })
        })
        .collect()
}

/// Why `needs` won't fit, in plain words, or `None` when every drive has room (or can't be
/// measured). Checked before a job starts, so a full drive fails in seconds, not an hour in.
pub(crate) fn space_problem(needs: &[SpaceNeed]) -> Option<String> {
    // The headroom once per drive, not once per file.
    let mut padded = needs.to_vec();
    for need in needs {
        let counted = padded[needs.len()..]
            .iter()
            .any(|p| p.drive.id.is_some() && p.drive.id == need.drive.id);
        if !counted {
            padded.push(SpaceNeed {
                drive: need.drive,
                bytes: SPACE_HEADROOM_BYTES,
            });
        }
    }
    space_shortfall(&padded).map(|(needed, free)| {
        format!(
            "Not enough disk space: this download needs about {} and only {} is free. \
             Free up some space (or move your data folder to a bigger drive in Settings), \
             then press Retry.",
            format_bytes(needed),
            format_bytes(free)
        )
    })
}

/// Refuse to start a job whose downloads can't fit on their drives. Sizes not known yet are
/// probed first.
///
/// # Errors
/// The plain-words reason the job can't start.
pub(crate) fn check_space(app: &AppHandle, job_id: &str) -> Result<(), String> {
    seed_http_totals(app, job_id);
    let steps = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_download_steps(job_id)?
    };
    match space_problem(&space_needs(&steps, drive_space)) {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// Run one step with `control` as its job control, so its downloads, unpacking, pip and git
/// stop when the job is paused or cancelled. A file the step checks against its hash shows
/// on the step as "Checking…" with its own progress while the check runs.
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
    let reporter_app = app.clone();
    let reporter_job = job_id.to_string();
    let reporter_step = step.id.clone();
    let report_check = move |check: Option<&download::FileCheckProgress>| {
        set_step_check(&reporter_step, check);
        // Throttled by the check itself, like a download's progress ticks.
        emit_job_progress(&reporter_app, &reporter_job);
    };
    download::with_control(control, || {
        download::with_check_reporter(report_check, || run_step_inner(app, job_id, step))
    })
    .map_err(|err| control.classify(err.into()))
}

fn run_step_inner(app: &AppHandle, job_id: &str, step: &DownloadStepRow) -> Result<(), String> {
    match StepWork::parse(step.step_kind, &step.spec_json)? {
        StepWork::Http { url, dest, sha256 } => {
            run_http_step(app, job_id, step, &url, &dest, sha256.as_deref())
        }
        StepWork::GitNode { pin_id } => upscale::ensure_pinned_node(app, &pin_id),
        StepWork::ControlNetAuxPrepare => crate::control_models::ensure_preprocessors(app),
        StepWork::BlueprintNodes { id } => {
            // Checked again here: the pack on disk may have changed (or a Mine pack now
            // shadows the Official one) since the job was planned.
            let found = blueprints::locate(app, &id)?;
            let nodes = blueprints::checked_custom_nodes(&id, &found.manifest, found.source)?;
            blueprints::install_custom_nodes(app, nodes)
        }
        StepWork::BlueprintAcceptance { id } => {
            // Read again here, like the nodes: the pack (or what is installed) may have
            // changed since the job was planned. A Mine pack has no gates (`locate`).
            let found = blueprints::locate(app, &id)?;
            let installed = model_assets::InstalledModels::load(app)?;
            let gates = blueprints::pending_acceptances(&found.manifest, &installed);
            blueprints::check_acceptances(&gates, crate::providers::hf_access)
        }
        StepWork::ControlModelAcceptance { id } => {
            // Read again here: what is installed may have changed since the job was planned.
            let entry = crate::control_models::catalog_entry(&id)?;
            let installed = model_assets::InstalledModels::load(app)?;
            let gates = crate::control_models::pending_acceptances(&installed, entry);
            let gates: Vec<&blueprints::LicenseAcceptance> = gates.iter().collect();
            blueprints::check_acceptances(&gates, crate::providers::hf_access)
        }
        StepWork::RuntimeExtract { force } => {
            comfy::emit_runtime_progress(app, RuntimeStage::Extract, "Extracting ComfyUI…");
            let existing = {
                let state = app.state::<AppState>();
                let db = state.db.lock().map_err(|e| e.to_string())?;
                db.get_runtime_by_engine(comfy::ENGINE)?
            };
            // The GPU lane is held for this job; let a job already running finish before
            // ComfyUI is stopped under it.
            if gpu_jobs::has_running_job() {
                comfy::emit_runtime_progress(
                    app,
                    RuntimeStage::Extract,
                    "Waiting for the current job to finish…",
                );
            }
            gpu_jobs::wait_for_running_job(|| download::checkpoint().err().map(String::from))?;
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
        StepWork::RuntimeConfigure { force } => {
            comfy::emit_runtime_progress(app, RuntimeStage::Configure, "Configuring ComfyUI…");
            let existing = {
                let state = app.state::<AppState>();
                let db = state.db.lock().map_err(|e| e.to_string())?;
                db.get_runtime_by_engine(comfy::ENGINE)?
            };
            let runtime = comfy::configure_portable_core(app, existing.as_ref(), force)?;
            record_runtime_path(app, &runtime)
        }
        StepWork::RuntimePythonDeps => {
            comfy::emit_runtime_progress(app, RuntimeStage::PythonDeps, "Preparing Python…");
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
            // No packages: the portable ships ComfyUI's pinned requirements, and each optional
            // pack installs its own through its own job.
            comfy::prepare_portable_python(app, &root)?;
            // Fail here, loudly, if the portable's torch can't use the GPU (CUDA on NVIDIA,
            // ROCm on AMD, XPU on Intel).
            comfy::emit_runtime_progress(
                app,
                RuntimeStage::PythonDeps,
                "Checking PyTorch can use the GPU…",
            );
            comfy::verify_torch_gpu(app, &root)
        }
        StepWork::Nothing => Ok(()),
    }
}

/// Download `url` to `dest` for `step`, keeping the step's byte counts current for the
/// screens.
fn run_http_step(
    app: &AppHandle,
    job_id: &str,
    step: &DownloadStepRow,
    url: &str,
    dest: &Path,
    sha256: Option<&str>,
) -> Result<(), String> {
    // Ensure sibling file sizes are known for combined job progress.
    seed_http_totals(app, job_id);

    download::sync_provider_tokens(app);
    // Skip only when the remote size is known and matches (and the hash, when
    // given). Offline, an existing file is re-fetched rather than trusted.
    if download::already_downloaded(url, dest, sha256) {
        // That fresh check verified the file just as a finished download is, so
        // record it: otherwise this step "finishes" and the file never counts as
        // installed (a file put in place by hand, or a re-upload fetched earlier).
        model_assets::record_download(app, url, dest, sha256)?;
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
    let part = download::part_path(dest);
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
    let job_tick = job_id.to_string();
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
            // Only this job's bytes moved: don't rebuild the whole queue and history.
            emit_job_progress(&app_tick, &job_tick);
            thread::sleep(Duration::from_millis(800));
        }
    });

    // Records the file in the install ledger once it is verified and in place.
    let result = download::download_file(app, url, dest, sha256);
    stop.store(true, Ordering::SeqCst);
    let _ = tick.join();
    result?;
    if !download::local_file_complete(dest) {
        return Err("download incomplete".into());
    }
    if let Ok(len) = dest.metadata().map(|m| m.len()) {
        // What the server actually sent is the size to show for this URL from now on.
        blueprints::remember_remote_size(url, len);
        blueprints::save_probe_caches(app);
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn step(id: &str, status: DownloadStatus, total: Option<i64>, dest: &Path) -> DownloadStepRow {
        DownloadStepRow {
            id: id.into(),
            job_id: "job".into(),
            idx: 0,
            step_kind: DownloadStepKind::Http,
            label: id.into(),
            spec_json: json!({ "url": "https://example.com/f", "dest": dest }).to_string(),
            status,
            bytes_done: 0,
            bytes_total: total,
            error: None,
            updated_at: 0,
        }
    }

    fn drive(id: u64, free: u64) -> DriveSpace {
        DriveSpace {
            id: Some(id),
            free: Some(free),
            total: Some(free * 2),
        }
    }

    #[test]
    fn a_job_needs_what_its_unfinished_files_still_have_to_write() {
        let dir = std::env::temp_dir().join(format!("ogs-space-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let fresh = dir.join("fresh.bin");
        let resumed = dir.join("resumed.bin");
        fs::write(download::part_path(&resumed), vec![0u8; 400]).unwrap();
        let complete = dir.join("complete.bin");
        fs::write(&complete, vec![0u8; 300]).unwrap();

        let mut action = step("action", DownloadStatus::Queued, Some(9_999), &fresh);
        action.step_kind = DownloadStepKind::Action;
        let steps = [
            step("fresh", DownloadStatus::Queued, Some(1_000), &fresh),
            step("resumed", DownloadStatus::Paused, Some(1_000), &resumed),
            step("complete", DownloadStatus::Queued, Some(300), &complete),
            step("unknown", DownloadStatus::Queued, None, &fresh),
            step("done", DownloadStatus::Done, Some(5_000), &fresh),
            action,
        ];
        let needs = space_needs(&steps, |_| drive(1, 10_000));
        let bytes: Vec<u64> = needs.iter().map(|n| n.bytes).collect();
        assert_eq!(
            bytes,
            [1_000, 600],
            "the .part counts; finished files need nothing"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn each_step_kind_reads_its_spec() {
        let parse = |kind, spec: Value| StepWork::parse(kind, &spec.to_string());
        assert_eq!(
            parse(
                DownloadStepKind::Http,
                json!({ "url": "https://x/m.safetensors", "dest": "C:/m/m.safetensors", "sha256": "ab" })
            ),
            Ok(StepWork::Http {
                url: "https://x/m.safetensors".into(),
                dest: PathBuf::from("C:/m/m.safetensors"),
                sha256: Some("ab".into()),
            })
        );
        assert_eq!(
            parse(DownloadStepKind::GitNode, json!({ "pinId": "usdu" })),
            Ok(StepWork::GitNode {
                pin_id: "usdu".into()
            })
        );
        // The old Prompt Tools pip step is gone: a job older builds left reads as unknown.
        assert_eq!(
            parse(DownloadStepKind::Pip, json!({ "action": "qwenvl_deps" })),
            Err("unknown pip action: qwenvl_deps".into())
        );
        // A SUPIR job an older version queued skips the old node and its pip step.
        assert_eq!(
            parse(DownloadStepKind::Pip, json!({ "action": "supir_deps" })),
            Ok(StepWork::Nothing)
        );
        assert_eq!(
            parse(DownloadStepKind::GitNode, json!({ "pinId": "supir" })),
            Ok(StepWork::Nothing)
        );
        assert_eq!(
            parse(
                DownloadStepKind::Action,
                json!({ "action": "blueprint_nodes", "id": "flux-dev" })
            ),
            Ok(StepWork::BlueprintNodes {
                id: "flux-dev".into()
            })
        );
        assert_eq!(
            parse(
                DownloadStepKind::Action,
                json!({ "action": "blueprint_acceptance", "id": "krea2-turbo" })
            ),
            Ok(StepWork::BlueprintAcceptance {
                id: "krea2-turbo".into()
            })
        );
        assert_eq!(
            parse(
                DownloadStepKind::Action,
                json!({ "action": "control_model_acceptance", "id": "style-flux-redux" })
            ),
            Ok(StepWork::ControlModelAcceptance {
                id: "style-flux-redux".into()
            })
        );
        assert_eq!(
            parse(
                DownloadStepKind::Action,
                json!({ "action": "controlnet_aux_prepare" })
            ),
            Ok(StepWork::ControlNetAuxPrepare)
        );
        let runtime = |action: &str, force: Option<bool>| {
            let mut spec = json!({ "action": action, "engine": comfy::ENGINE });
            if let Some(force) = force {
                spec["force"] = json!(force);
            }
            parse(DownloadStepKind::Action, spec)
        };
        assert_eq!(
            runtime("runtime_extract", Some(true)),
            Ok(StepWork::RuntimeExtract { force: true })
        );
        assert_eq!(
            runtime("runtime_configure", None),
            Ok(StepWork::RuntimeConfigure { force: false })
        );
        assert_eq!(
            runtime("runtime_python_deps", None),
            Ok(StepWork::RuntimePythonDeps)
        );
        // Queued by an older version: nothing left to do.
        assert_eq!(runtime("runtime_extensions", None), Ok(StepWork::Nothing));
    }

    #[test]
    fn a_broken_step_spec_is_refused_before_it_runs() {
        let parse = |kind, spec: &str| StepWork::parse(kind, spec).unwrap_err();
        assert_eq!(
            parse(DownloadStepKind::Http, r#"{"dest":"C:/m"}"#),
            "http step missing url"
        );
        assert_eq!(
            parse(DownloadStepKind::Http, r#"{"url":"https://x"}"#),
            "http step missing dest"
        );
        assert_eq!(
            parse(DownloadStepKind::Http, "not json"),
            "http step missing url"
        );
        assert_eq!(
            parse(DownloadStepKind::GitNode, "{}"),
            "git_node missing pinId"
        );
        assert_eq!(
            parse(DownloadStepKind::Pip, r#"{"action":"torch"}"#),
            "unknown pip action: torch"
        );
        assert_eq!(
            parse(DownloadStepKind::Action, "{}"),
            "action step missing action"
        );
        assert_eq!(
            parse(DownloadStepKind::Action, r#"{"action":"blueprint"}"#),
            "unknown action: blueprint"
        );
        assert_eq!(
            parse(DownloadStepKind::Action, r#"{"action":"blueprint_nodes"}"#),
            "blueprint id missing"
        );
        assert_eq!(
            parse(DownloadStepKind::Action, r#"{"action":"runtime_extract"}"#),
            "runtime engine missing"
        );
        assert_eq!(
            parse(
                DownloadStepKind::Action,
                r#"{"action":"runtime_configure","engine":"a1111"}"#
            ),
            "unknown engine: a1111"
        );
    }

    #[test]
    fn only_http_steps_with_no_size_are_probed() {
        let dest = Path::new("C:/m/f.bin");
        let mut sized = step("sized", DownloadStatus::Queued, Some(10), dest);
        sized.spec_json = json!({ "url": "https://x/sized", "dest": dest }).to_string();
        let mut action = step("action", DownloadStatus::Queued, None, dest);
        action.step_kind = DownloadStepKind::Action;
        let mut no_url = step("no-url", DownloadStatus::Queued, None, dest);
        no_url.spec_json = json!({ "dest": dest }).to_string();
        let mut offline = step("offline", DownloadStatus::Queued, None, dest);
        offline.spec_json = json!({ "url": "https://x/offline", "dest": dest }).to_string();
        let steps = [
            step("fresh", DownloadStatus::Queued, None, dest),
            sized,
            action,
            no_url,
            offline,
        ];
        let probed = std::cell::RefCell::new(Vec::new());
        let found = missing_totals(&steps, |url| {
            probed.borrow_mut().push(url.to_string());
            (url != "https://x/offline").then_some(1_234)
        });
        let found: Vec<(&str, u64)> = found.iter().map(|(s, n)| (s.id.as_str(), *n)).collect();
        assert_eq!(found, [("fresh", 1_234)]);
        assert_eq!(
            probed.into_inner(),
            ["https://example.com/f", "https://x/offline"]
        );
    }

    #[test]
    fn a_job_that_wont_fit_is_refused_in_plain_words() {
        let gb = 1024 * 1024 * 1024;
        let need = |drive, bytes| SpaceNeed { drive, bytes };
        assert_eq!(space_problem(&[]), None);
        assert_eq!(space_problem(&[need(drive(1, 20 * gb), 10 * gb)]), None);

        let msg = space_problem(&[need(drive(1, 4 * gb), 10 * gb)]).unwrap();
        assert!(msg.starts_with("Not enough disk space"), "{msg}");
        assert!(msg.contains("4.00 GB is free"), "{msg}");
        assert!(!msg.contains("os error"), "{msg}");

        // Files on one drive add up; the headroom is counted once per drive.
        let c = drive(1, 10 * gb);
        assert!(space_problem(&[need(c, 4 * gb), need(c, 4 * gb)]).is_none());
        assert!(space_problem(&[need(c, 5 * gb), need(c, 5 * gb)]).is_some());
        // Each drive is checked on its own.
        let d = drive(2, 10 * gb);
        assert!(space_problem(&[need(c, 9 * gb), need(d, 9 * gb)]).is_none());
        // A drive the OS can't measure never blocks a download.
        assert!(space_problem(&[need(DriveSpace::default(), u64::MAX / 2)]).is_none());
    }
}
