use crate::comfy;
use crate::commands::AppState;
use crate::db::Db;
use crate::download;
use crate::providers;
use crate::relocating;
use serde_json::json;
use std::sync::{Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};

use super::api::emit_snapshot;
use super::runtime_job;
use super::steps::run_step;
use super::HISTORY_KEEP;

fn parse_lora_job_key(job_key: &str) -> Option<(&str, &str)> {
    let rest = job_key.strip_prefix("lora:")?;
    rest.split_once(':')
}

fn emit_kind_success(app: &AppHandle, kind: &str, job_key: &str) {
    if kind == "lora" {
        if let Some((id, arch)) = parse_lora_job_key(job_key) {
            let _ = app.emit(
                "loras://progress",
                json!({
                    "loraId": id,
                    "arch": arch,
                    "stage": "done",
                    "message": format!("Ready: {id} ({arch})"),
                }),
            );
            let _ = app.emit("loras://updated", id);
        }
    } else if kind == "blueprint" {
        if let Some(id) = job_key.strip_prefix("blueprint:") {
            let _ = app.emit("blueprints://updated", id);
        }
    } else if kind == "upscale" {
        if let Some(id) = job_key.strip_prefix("upscale:") {
            let _ = app.emit(
                "upscale://progress",
                json!({
                    "modelId": id,
                    "stage": "done",
                    "message": format!("Ready: {id}"),
                }),
            );
            let _ = app.emit("upscale://updated", id);
        }
    } else if kind == "runtime" {
        let ver = comfy::pinned_version();
        let _ = app.emit(
            "runtimes://progress",
            comfy::RuntimeProgress {
                engine: comfy::ENGINE.into(),
                stage: "done".into(),
                message: format!("ComfyUI {ver} installed"),
            },
        );
    }
}

fn emit_kind_failure(app: &AppHandle, kind: &str, job_key: &str, err: &str) {
    if kind == "lora" {
        if let Some((id, arch)) = parse_lora_job_key(job_key) {
            let _ = app.emit(
                "loras://progress",
                json!({
                    "loraId": id,
                    "arch": arch,
                    "stage": "error",
                    "message": err,
                }),
            );
        }
    } else if kind == "blueprint" {
        if let Some(id) = job_key.strip_prefix("blueprint:") {
            let _ = app.emit(
                "blueprints://progress",
                json!({
                    "blueprintId": id,
                    "stage": "error",
                    "message": err,
                    "modelIndex": 0,
                    "modelTotal": 0,
                }),
            );
        }
    } else if kind == "upscale" {
        if let Some(id) = job_key.strip_prefix("upscale:") {
            let _ = app.emit(
                "upscale://progress",
                json!({
                    "modelId": id,
                    "stage": "error",
                    "message": err,
                }),
            );
        }
    } else if kind == "runtime" {
        // Closing mid-extract leaves runtimeBusy stuck unless the UI sees this.
        let _ = app.emit(
            "runtimes://progress",
            comfy::RuntimeProgress {
                engine: comfy::ENGINE.into(),
                stage: "error".into(),
                message: err.to_string(),
            },
        );
    }
}

/// Save a failed step's error on the step and its job, then prune history. Secrets
/// (a CivitAI `token=` in a request URL) are removed first, and the redacted message is
/// returned: it is the only form of the error that may be emitted.
fn record_failure(db: &Db, job_id: &str, step_id: &str, err: &str) -> String {
    let err = providers::redact(err);
    let _ = db.update_download_step_status(step_id, "error", Some(&err), None, None);
    let _ = db.update_download_job_status(job_id, "error", Some(&err));
    let _ = db.prune_download_history(HISTORY_KEEP);
    err
}

pub(crate) struct Wake {
    lock: Mutex<bool>,
    cv: Condvar,
}

pub(crate) fn wake() -> &'static Wake {
    static W: OnceLock<Wake> = OnceLock::new();
    W.get_or_init(|| Wake {
        lock: Mutex::new(false),
        cv: Condvar::new(),
    })
}

/// True from the moment the worker takes a job until it returns from it. Checked together with
/// the relocating gate under this lock, so once a move holds the gate either the worker saw it
/// and took nothing, or the move sees the worker busy and waits.
static BUSY: Mutex<bool> = Mutex::new(false);

/// Marks the worker busy until dropped.
struct BusyGuard;

impl BusyGuard {
    /// `None` while a data-folder move holds the gate: queued jobs stay queued.
    fn enter() -> Option<Self> {
        let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if relocating::is_held() {
            return None;
        }
        *busy = true;
        Some(Self)
    }
}

impl Drop for BusyGuard {
    fn drop(&mut self) {
        *BUSY.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
}

/// True while the worker is inside a job (and may hold files open).
pub fn worker_busy() -> bool {
    *BUSY.lock().unwrap_or_else(|e| e.into_inner())
}

pub(crate) fn notify_worker() {
    let w = wake();
    if let Ok(mut g) = w.lock.lock() {
        *g = true;
        w.cv.notify_one();
    }
}

pub fn start_worker(app: AppHandle) {
    thread::spawn(move || {
        {
            let state = app.state::<AppState>();
            if let Ok(db) = state.db.lock() {
                let _ = db.reset_running_downloads_on_startup();
            };
        }
        emit_snapshot(&app);
        loop {
            // Keep combined % accurate for jobs that started before sizes were known.
            // Nothing runs while the data folder moves (the library is closed).
            if !relocating::is_held() {
                let state = app.state::<AppState>();
                if let Ok(db) = state.db.lock() {
                    if let Ok(running) = db.list_download_jobs_by_status(&["running", "paused"]) {
                        drop(db);
                        for job in running {
                            super::steps::seed_http_totals(&app, &job.id);
                        }
                    }
                };
            }
            run_next_job(&app);
            let w = wake();
            let Ok(guard) = w.lock.lock() else {
                thread::sleep(Duration::from_secs(1));
                continue;
            };
            let (mut g, _) =
                w.cv.wait_timeout_while(guard, Duration::from_secs(2), |pending| !*pending)
                    .unwrap_or_else(|e| e.into_inner());
            *g = false;
        }
    });
}

pub(crate) fn run_next_job(app: &AppHandle) {
    let Some(_busy) = BusyGuard::enter() else {
        return;
    };
    let job = {
        let state = app.state::<AppState>();
        let Ok(db) = state.db.lock() else {
            return;
        };
        // Prefer paused? No - only queued. Paused waits for resume.
        let queued = db.list_download_jobs_by_status(&["queued"]).ok();
        queued.and_then(|v| v.into_iter().next())
    };
    let Some(job) = job else {
        return;
    };

    download::clear_transfer_controls();
    {
        let state = app.state::<AppState>();
        let Ok(db) = state.db.lock() else {
            return;
        };
        let _ = db.update_download_job_status(&job.id, "running", None);
    }
    emit_snapshot(app);

    let is_runtime = job.kind == "runtime";
    if is_runtime {
        if let Err(e) = runtime_job::begin(app) {
            log::warn!("runtime install state: {e}");
        }
    }

    let steps = {
        let state = app.state::<AppState>();
        let Ok(db) = state.db.lock() else {
            return;
        };
        db.list_download_steps(&job.id).unwrap_or_default()
    };

    for step in steps {
        if matches!(step.status.as_str(), "done" | "cancelled") {
            continue;
        }
        // If job was paused while queued before this step, stop.
        {
            let state = app.state::<AppState>();
            let Ok(db) = state.db.lock() else {
                return;
            };
            if let Ok(Some(j)) = db.get_download_job(&job.id) {
                if j.status == "paused" || j.status == "cancelled" {
                    drop(db);
                    if is_runtime && j.status == "cancelled" {
                        runtime_job::finish(app, runtime_job::Outcome::Cancelled);
                    }
                    emit_snapshot(app);
                    return;
                }
            }
            let _ = db.update_download_step_status(&step.id, "running", None, None, None);
        }
        emit_snapshot(app);

        // Size probes after the step is visible — HEAD can take tens of seconds
        // and previously left the UI stuck on "Starting…" with every step Waiting.
        if step.step_kind == "http" {
            super::steps::seed_http_totals(app, &job.id);
        }

        let result = run_step(app, &job.id, &step);
        match result {
            Ok(()) => {
                let state = app.state::<AppState>();
                let Ok(db) = state.db.lock() else {
                    return;
                };
                let _ = db.update_download_step_status(&step.id, "done", None, None, None);
            }
            Err(err) if err == "paused" => {
                {
                    let state = app.state::<AppState>();
                    let Ok(db) = state.db.lock() else {
                        return;
                    };
                    let _ = db.update_download_step_status(
                        &step.id,
                        "paused",
                        Some("paused"),
                        None,
                        None,
                    );
                    let _ = db.update_download_job_status(&job.id, "paused", None);
                }
                download::clear_pause();
                emit_snapshot(app);
                return;
            }
            Err(err) if err == "cancelled" => {
                {
                    let state = app.state::<AppState>();
                    let Ok(db) = state.db.lock() else {
                        return;
                    };
                    let _ = db.update_download_step_status(
                        &step.id,
                        "cancelled",
                        Some("cancelled"),
                        None,
                        None,
                    );
                    let _ = db.update_download_job_status(&job.id, "cancelled", Some("cancelled"));
                    let _ = db.prune_download_history(HISTORY_KEEP);
                }
                download::clear_transfer_controls();
                if is_runtime {
                    runtime_job::finish(app, runtime_job::Outcome::Cancelled);
                }
                emit_snapshot(app);
                return;
            }
            Err(err) => {
                let err = {
                    let state = app.state::<AppState>();
                    let Ok(db) = state.db.lock() else {
                        return;
                    };
                    record_failure(&db, &job.id, &step.id, &err)
                };
                download::clear_transfer_controls();
                if is_runtime {
                    runtime_job::finish(app, runtime_job::Outcome::Failed(&err));
                }
                emit_kind_failure(app, &job.kind, &job.job_key, &err);
                emit_snapshot(app);
                return;
            }
        }
        emit_snapshot(app);
    }

    {
        let state = app.state::<AppState>();
        let Ok(db) = state.db.lock() else {
            return;
        };
        let _ = db.update_download_job_status(&job.id, "done", None);
        let _ = db.prune_download_history(HISTORY_KEEP);
    }
    download::clear_transfer_controls();
    // Row reads "installed" only now, after the extensions step (not at configure).
    if is_runtime {
        runtime_job::finish(app, runtime_job::Outcome::Done);
    }
    // Snapshot first so the UI clears the active runtime job before "done".
    // Otherwise maybeAutoStartComfy sees active.kind === "runtime" and skips.
    emit_snapshot(app);
    emit_kind_success(app, &job.kind, &job.job_key);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{DownloadJobRow, DownloadStepRow};
    use crate::download::{fetch_to, DownloadProgress, TransferHooks};
    use crate::providers::{ProviderKind, TEST_CIVITAI_KEY};
    use std::net::TcpListener;

    /// Collects every progress event the transfer would emit.
    struct Recorder(Vec<DownloadProgress>);

    impl TransferHooks for Recorder {
        fn stop_reason(&self) -> Option<&'static str> {
            None
        }

        fn progress(&mut self, progress: DownloadProgress) {
            self.0.push(progress);
        }
    }

    fn insert_job(db: &Db) -> (String, String) {
        let job_id = uuid::Uuid::new_v4().to_string();
        let step_id = uuid::Uuid::new_v4().to_string();
        db.insert_download_job(&DownloadJobRow {
            id: job_id.clone(),
            job_key: "lora:test:flux".into(),
            title: "Test LoRA".into(),
            kind: "lora".into(),
            status: "running".into(),
            error: None,
            sort_order: 1,
            created_at: 0,
            updated_at: 0,
            started_at: None,
            finished_at: None,
        })
        .unwrap();
        db.insert_download_step(&DownloadStepRow {
            id: step_id.clone(),
            job_id: job_id.clone(),
            idx: 0,
            step_kind: "action".into(),
            label: "Download".into(),
            spec_json: "{}".into(),
            status: "running".into(),
            bytes_done: 0,
            bytes_total: None,
            error: None,
            updated_at: 0,
        })
        .unwrap();
        (job_id, step_id)
    }

    #[test]
    fn failed_civitai_download_never_stores_or_emits_the_key() {
        providers::set_stored_token(ProviderKind::CivitAi, Some(TEST_CIVITAI_KEY.into()));

        // A local stand-in for civitai.com that hangs up on every connection.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        thread::spawn(move || {
            for conn in listener.incoming() {
                drop(conn);
            }
        });
        let client = reqwest::blocking::Client::builder()
            .resolve("civitai.com", addr)
            .build()
            .unwrap();
        let url = format!("https://civitai.com:{}/api/download/models/1", addr.port());

        let dir = std::env::temp_dir().join(format!("ogs-worker-{}", uuid::Uuid::new_v4()));
        let mut events = Recorder(Vec::new());
        let raw = fetch_to(
            &client,
            &url,
            &url,
            &dir.join("lora.safetensors"),
            None,
            &mut events,
        )
        .unwrap_err();
        // The key really was sent, and the raw transfer error carries it.
        assert!(raw.contains(TEST_CIVITAI_KEY), "{raw}");

        let mut db = Db::open(&dir.join("db")).unwrap();
        let (job_id, step_id) = insert_job(&db);
        let emitted = record_failure(&db, &job_id, &step_id, &raw);

        let job = db.get_download_job(&job_id).unwrap().unwrap();
        let step = db.list_download_steps(&job_id).unwrap().remove(0);
        assert_eq!(job.status, "error");
        assert_eq!(step.status, "error");
        assert!(
            emitted.contains("civitai.com"),
            "the message still says which URL failed: {emitted}"
        );
        let mut seen = vec![
            emitted,
            job.error.unwrap_or_default(),
            step.error.unwrap_or_default(),
        ];
        for event in events.0 {
            seen.push(event.url);
            seen.extend(event.error);
        }
        for text in &seen {
            assert!(!text.contains("token="), "leaked: {text}");
            assert!(!text.contains(TEST_CIVITAI_KEY), "leaked: {text}");
        }

        let _ = db.close_disk();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
