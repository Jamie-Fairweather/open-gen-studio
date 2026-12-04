use super::types::{
    DownloadJobView, DownloadSnapshot, DownloadSpec, DownloadStepView, EnsureOpts, EnsureResult,
};
use crate::commands::AppState;
use crate::db::{Db, DownloadJobRow};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::control::{self, Requested};
use super::plan::{enqueue_job, is_ready, spec_job_key};
use super::worker::notify_worker;
use super::HISTORY_KEEP;

pub(crate) fn job_view(db: &Db, job: &DownloadJobRow) -> Result<DownloadJobView, String> {
    let steps = db.list_download_steps(&job.id)?;
    let mut downloaded = 0i64;
    let mut total_sum = 0i64;
    let mut total_known = true;
    let mut active_label = None;
    for s in &steps {
        downloaded += s.bytes_done;
        match s.bytes_total {
            Some(t) => total_sum += t,
            None if s.step_kind == "http" && s.status != "done" => total_known = false,
            None => {}
        }
        if matches!(s.status.as_str(), "running" | "paused") && active_label.is_none() {
            active_label = Some(s.label.clone());
        }
    }
    if active_label.is_none() {
        active_label = steps
            .iter()
            .find(|s| s.status == "queued")
            .map(|s| s.label.clone());
    }
    Ok(DownloadJobView {
        id: job.id.clone(),
        job_key: job.job_key.clone(),
        title: job.title.clone(),
        kind: job.kind.clone(),
        status: job.status.clone(),
        error: job.error.clone(),
        created_at: job.created_at,
        updated_at: job.updated_at,
        steps: steps
            .into_iter()
            .map(|s| DownloadStepView {
                id: s.id,
                idx: s.idx,
                step_kind: s.step_kind,
                label: s.label,
                status: s.status,
                bytes_done: s.bytes_done,
                bytes_total: s.bytes_total,
                error: s.error,
            })
            .collect(),
        active_label,
        downloaded,
        total: if total_known && total_sum > 0 {
            Some(total_sum)
        } else {
            None
        },
    })
}

pub fn snapshot(app: &AppHandle) -> Result<DownloadSnapshot, String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let active_rows = db.list_download_jobs_by_status(&["running", "paused"])?;
    let queued_rows = db.list_download_jobs_by_status(&["queued"])?;
    let history_rows = db.list_download_history(HISTORY_KEEP)?;
    let active = active_rows
        .into_iter()
        .next()
        .map(|j| job_view(&db, &j))
        .transpose()?;
    let queued = queued_rows
        .into_iter()
        .map(|j| job_view(&db, &j))
        .collect::<Result<Vec<_>, _>>()?;
    let history = history_rows
        .into_iter()
        .map(|j| job_view(&db, &j))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(DownloadSnapshot {
        active,
        queued,
        history,
    })
}

pub(crate) fn emit_snapshot(app: &AppHandle) {
    if let Ok(snap) = snapshot(app) {
        let _ = snap.emit(app);
    }
}

/// Shared ensure: ready → return; else enqueue and return the job at once. Progress and the
/// outcome arrive as download-manager events.
pub fn ensure(
    app: &AppHandle,
    spec: DownloadSpec,
    opts: EnsureOpts,
) -> Result<EnsureResult, String> {
    if !opts.force && is_ready(app, &spec)? {
        return Ok(EnsureResult {
            status: "ready".into(),
            job_id: None,
            message: Some("Already installed".into()),
        });
    }

    let job_id = {
        let key = spec_job_key(&spec);
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        if let Some(existing) = db.get_download_job_by_key(&key)? {
            if matches!(existing.status.as_str(), "queued" | "running" | "paused") {
                existing.id
            } else {
                drop(db);
                enqueue_job(app, &spec, opts.force)?
            }
        } else {
            drop(db);
            enqueue_job(app, &spec, opts.force)?
        }
    };

    // Re-open path when enqueue_job was skipped above but we need to ensure worker wakes.
    notify_worker();
    emit_snapshot(app);

    let status = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_download_job(&job_id)?
            .map(|j| j.status)
            .unwrap_or_else(|| "queued".into())
    };
    Ok(EnsureResult {
        status,
        job_id: Some(job_id),
        message: None,
    })
}

/// Pause a download job. A running job stops at its next check and keeps what it finished.
///
/// # Errors
/// The job does not exist, or the library could not be read or written.
pub fn pause_job(app: &AppHandle, job_id: &str) -> Result<(), String> {
    let requested = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        control::request_pause(&db, job_id)?
    };
    if matches!(requested, Requested::Settled { .. }) {
        emit_snapshot(app);
    }
    Ok(())
}

/// Queue a paused download job again.
///
/// # Errors
/// The job does not exist, or the library could not be read or written.
pub fn resume_job(app: &AppHandle, job_id: &str) -> Result<(), String> {
    {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        control::request_resume(&db, job_id)?;
    }
    notify_worker();
    emit_snapshot(app);
    Ok(())
}

/// Cancel a download job. A running job stops at its next check, killing any pip or git run.
///
/// # Errors
/// The job does not exist, or the library could not be read or written.
pub fn cancel_job(app: &AppHandle, job_id: &str) -> Result<(), String> {
    let requested = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        control::request_cancel(&db, job_id)?
    };
    // A paused runtime job left the row "installing"; the worker won't see this cancel.
    if matches!(&requested, Requested::Settled { kind } if kind == "runtime") {
        super::runtime_job::finish(app, super::runtime_job::Outcome::Cancelled);
    }
    notify_worker();
    emit_snapshot(app);
    Ok(())
}

/// Job statuses of a download that has not finished.
const UNFINISHED: [&str; 3] = ["queued", "running", "paused"];

/// Cancel every unfinished download whose job key `matches` (before its pack is removed),
/// then wait up to `wait` for any running one to stop.
///
/// # Errors
/// When the library can't be read or written, or a running download has not stopped
/// within `wait` (the cancel stays requested, so trying again shortly works).
pub(crate) fn cancel_matching(
    app: &AppHandle,
    matches: impl Fn(&str) -> bool,
    wait: Duration,
) -> Result<(), String> {
    let mut stopping = Vec::new();
    let mut changed = false;
    {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        for job in db.list_download_jobs_by_status(&UNFINISHED)? {
            if !matches(&job.job_key) {
                continue;
            }
            match control::request_cancel(&db, &job.id)? {
                Requested::Signalled => stopping.push(job.id),
                Requested::Settled { .. } => changed = true,
                Requested::Unchanged => {}
            }
        }
    }
    if stopping.is_empty() && !changed {
        return Ok(());
    }
    notify_worker();
    emit_snapshot(app);

    let deadline = Instant::now() + wait;
    loop {
        let still_running = {
            let state = app.state::<AppState>();
            let db = state.db.lock().map_err(|e| e.to_string())?;
            let mut running = false;
            for id in &stopping {
                running |= db
                    .get_download_job(id)?
                    .is_some_and(|job| job.status == "running");
            }
            running
        };
        if !still_running {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("Its download is still stopping. Try again in a moment.".into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

/// Where every unfinished download writes its files (each http step's `dest`, finished
/// steps included): a pack that is still installing needs all of them.
///
/// # Errors
/// When the library can't be read.
pub(crate) fn unfinished_download_dests(db: &Db) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for job in db.list_download_jobs_by_status(&UNFINISHED)? {
        for step in db.list_download_steps(&job.id)? {
            if step.step_kind != "http" {
                continue;
            }
            let dest = serde_json::from_str::<serde_json::Value>(&step.spec_json)
                .ok()
                .and_then(|spec| spec.get("dest")?.as_str().map(PathBuf::from));
            out.extend(dest);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::job_tests::temp_db;
    use crate::db::DownloadStepRow;

    fn add_job(db: &Db, id: &str, status: &str, steps: &[(&str, &str, &str)]) {
        db.insert_download_job(&DownloadJobRow {
            id: id.into(),
            job_key: format!("blueprint:{id}"),
            title: id.into(),
            kind: "blueprint".into(),
            status: status.into(),
            error: None,
            sort_order: 1,
            created_at: 0,
            updated_at: 0,
            started_at: None,
            finished_at: None,
        })
        .unwrap();
        for (idx, (kind, step_status, spec)) in steps.iter().enumerate() {
            db.insert_download_step(&DownloadStepRow {
                id: format!("{id}-{idx}"),
                job_id: id.into(),
                idx: idx as i64,
                step_kind: (*kind).into(),
                label: format!("step {idx}"),
                spec_json: (*spec).into(),
                status: (*step_status).into(),
                bytes_done: 0,
                bytes_total: None,
                error: None,
                updated_at: 0,
            })
            .unwrap();
        }
    }

    #[test]
    fn unfinished_downloads_list_every_file_they_write() {
        let t = temp_db();
        let spec = |dest: &str| format!(r#"{{"url":"u","dest":"{dest}"}}"#);
        let (a, b, c, d) = (spec("m/vae/a"), spec("m/unet/b"), spec("m/c"), spec("m/d"));
        add_job(
            &t.db,
            "installing",
            "running",
            &[
                ("action", "done", r#"{"action":"blueprint_nodes"}"#),
                // Already finished, but the pack is not installed until the job is.
                ("http", "done", &a),
                ("http", "queued", &b),
            ],
        );
        add_job(&t.db, "paused", "paused", &[("http", "paused", &c)]);
        add_job(&t.db, "finished", "done", &[("http", "done", &d)]);
        add_job(&t.db, "broken", "queued", &[("http", "queued", "not json")]);

        let mut dests = unfinished_download_dests(&t.db).unwrap();
        dests.sort();
        let want: Vec<PathBuf> = ["m/c", "m/unet/b", "m/vae/a"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(dests, want);
    }
}
