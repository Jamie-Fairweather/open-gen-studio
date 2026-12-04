use super::types::{
    DownloadJobView, DownloadSnapshot, DownloadSpec, DownloadStepView, EnsureOpts, EnsureResult,
    EnsureStatus,
};
use crate::blueprints::UninstallSummary;
use crate::commands::AppState;
use crate::db::{Db, DownloadJobRow, DownloadStatus, DownloadStepKind, DownloadStepRow};
use crate::download::FileCheckProgress;
use crate::providers::{self, ProviderKind};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::catalog;
use super::control::{self, Requested};
use super::plan::enqueue_job;
use super::worker::{notify_worker, JobEnd};
use super::HISTORY_KEEP;

/// Hosts an http step downloads from that take an API key; `None` for any other step.
fn step_provider(step: &DownloadStepRow) -> Option<ProviderKind> {
    if step.step_kind != DownloadStepKind::Http {
        return None;
    }
    let spec: serde_json::Value = serde_json::from_str(&step.spec_json).ok()?;
    providers::detect(spec.get("url")?.as_str()?)
}

/// The hash checks running now, by step id. Only in memory: a check never outlives the step
/// that runs it, so nothing about it needs to survive a restart.
static STEP_CHECKS: Mutex<BTreeMap<String, FileCheckProgress>> = Mutex::new(BTreeMap::new());

fn step_checks() -> std::sync::MutexGuard<'static, BTreeMap<String, FileCheckProgress>> {
    STEP_CHECKS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Record how the hash check in step `step_id` stands, or that it ended (`None`), for the
/// next snapshot.
pub(crate) fn set_step_check(step_id: &str, check: Option<&FileCheckProgress>) {
    let mut checks = step_checks();
    match check {
        Some(check) => checks.insert(step_id.to_string(), check.clone()),
        None => checks.remove(step_id),
    };
}

/// The hash check step `step_id` is running, if any.
fn step_check(step_id: &str) -> Option<FileCheckProgress> {
    step_checks().get(step_id).cloned()
}

/// The screens' view of one job, from its row and its steps (in step order).
fn job_view(job: &DownloadJobRow, steps: Vec<DownloadStepRow>) -> DownloadJobView {
    let mut downloaded = 0i64;
    let mut total_sum = 0i64;
    let mut total_known = true;
    let mut active_label = None;
    let mut job_providers = Vec::new();
    for s in &steps {
        downloaded += s.bytes_done;
        match s.bytes_total {
            Some(t) => total_sum += t,
            None if s.step_kind == DownloadStepKind::Http && s.status != DownloadStatus::Done => {
                total_known = false
            }
            None => {}
        }
        if matches!(s.status, DownloadStatus::Running | DownloadStatus::Paused)
            && active_label.is_none()
        {
            active_label = Some(s.label.clone());
        }
        if s.status != DownloadStatus::Done {
            if let Some(p) = step_provider(s).filter(|p| !job_providers.contains(p)) {
                job_providers.push(p);
            }
        }
    }
    if active_label.is_none() {
        active_label = steps
            .iter()
            .find(|s| s.status == DownloadStatus::Queued)
            .map(|s| s.label.clone());
    }
    DownloadJobView {
        id: job.id.clone(),
        spec: job.spec.clone(),
        title: job.title.clone(),
        kind: job.spec.kind(),
        status: job.status,
        error: job.error.clone(),
        created_at: job.created_at,
        updated_at: job.updated_at,
        steps: steps
            .into_iter()
            .map(|s| DownloadStepView {
                checking: step_check(&s.id),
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
        providers: job_providers,
    }
}

/// The whole queue from the library: the running job, every paused and queued job in queue
/// order, and recent history. Reads every job's steps in one query.
fn build_snapshot(db: &Db) -> Result<DownloadSnapshot, String> {
    let unfinished = db.list_download_jobs_by_status(&[
        DownloadStatus::Running,
        DownloadStatus::Paused,
        DownloadStatus::Queued,
    ])?;
    let history = db.list_download_history(HISTORY_KEEP)?;
    let ids: Vec<&str> = unfinished
        .iter()
        .chain(&history)
        .map(|job| job.id.as_str())
        .collect();
    let mut steps = db.list_download_steps_for_jobs(&ids)?;
    let mut view = |job: &DownloadJobRow| job_view(job, steps.remove(&job.id).unwrap_or_default());

    let mut snap = DownloadSnapshot::default();
    for job in &unfinished {
        let v = view(job);
        match job.status {
            // One worker runs one job; a second "running" row can't happen, but if it did it
            // would still be listed rather than hidden.
            DownloadStatus::Running if snap.active.is_none() => snap.active = Some(v),
            DownloadStatus::Paused => snap.paused.push(v),
            _ => snap.queued.push(v),
        }
    }
    snap.history = history.iter().map(&mut view).collect();
    Ok(snap)
}

/// Rebuild only the running job `job_id` inside `snap`, the last snapshot sent. Returns
/// false (and leaves `snap` alone) when that job is not the one `snap` shows running, or
/// has stopped running since: the queue itself changed, so the caller rebuilds it all.
fn refresh_running(db: &Db, snap: &mut DownloadSnapshot, job_id: &str) -> Result<bool, String> {
    if snap.active.as_ref().is_none_or(|a| a.id != job_id) {
        return Ok(false);
    }
    let Some(job) = db
        .get_download_job(job_id)?
        .filter(|job| job.status == DownloadStatus::Running)
    else {
        return Ok(false);
    };
    snap.active = Some(job_view(&job, db.list_download_steps(job_id)?));
    Ok(true)
}

/// The snapshot last built, so a progress tick (every 800 ms while bytes arrive) rebuilds
/// just the running job instead of the whole queue and history.
static LAST_SNAPSHOT: Mutex<Option<DownloadSnapshot>> = Mutex::new(None);

fn last_snapshot() -> std::sync::MutexGuard<'static, Option<DownloadSnapshot>> {
    LAST_SNAPSHOT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Build the whole snapshot and remember it. Takes the library lock while `last` is held, so
/// the snapshot lock always comes first.
fn rebuild(
    app: &AppHandle,
    last: &mut Option<DownloadSnapshot>,
) -> Result<DownloadSnapshot, String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let snap = build_snapshot(&db)?;
    *last = Some(snap.clone());
    Ok(snap)
}

/// The whole download queue (`list_downloads`).
///
/// # Errors
/// The library could not be read.
pub fn snapshot(app: &AppHandle) -> Result<DownloadSnapshot, String> {
    rebuild(app, &mut last_snapshot())
}

/// Send the whole queue to the screens after it changed (a job queued, started, paused or
/// ended, or a step moved on).
pub(crate) fn emit_snapshot(app: &AppHandle) {
    let mut last = last_snapshot();
    if let Ok(snap) = rebuild(app, &mut last) {
        let _ = snap.emit(app);
    }
}

/// Send the queue after the running job `job_id` made progress. Only that job is read again;
/// anything else that changed meanwhile has already sent a whole snapshot of its own.
pub(crate) fn emit_job_progress(app: &AppHandle, job_id: &str) {
    let mut last = last_snapshot();
    let patched = match last.as_mut() {
        Some(snap) => {
            let state = app.state::<AppState>();
            let Ok(db) = state.db.lock() else {
                return;
            };
            refresh_running(&db, snap, job_id).unwrap_or(false)
        }
        None => false,
    };
    let snap = if patched {
        last.clone()
    } else {
        rebuild(app, &mut last).ok()
    };
    if let Some(snap) = snap {
        let _ = snap.emit(app);
    }
}

/// True when a job for `spec` is queued, running or paused: [`ensure`] would join it rather
/// than start a new one.
///
/// # Errors
/// `spec` names no Catalog row, or the library could not be read.
pub(crate) fn job_unfinished(app: &AppHandle, spec: &DownloadSpec) -> Result<bool, String> {
    let key = catalog::row(spec)?.key();
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    Ok(db
        .get_download_job_by_key(&key)?
        .is_some_and(|job| !job.status.is_finished()))
}

/// The unfinished job for `job_key`, if there is one. A paused one goes back in the queue:
/// Install on a paused item means "carry on".
fn join_unfinished(db: &Db, job_key: &str) -> Result<Option<String>, String> {
    let Some(job) = db
        .get_download_job_by_key(job_key)?
        .filter(|job| !job.status.is_finished())
    else {
        return Ok(None);
    };
    control::request_resume(db, &job.id)?;
    Ok(Some(job.id))
}

/// Shared ensure: ready → return; else enqueue and return the job at once. A job already
/// under way for `spec` is joined, and resumed if it was paused. Progress and the outcome
/// arrive as download-manager events.
///
/// # Errors
/// `spec` names no Catalog row, the row can't be read or planned, or the library could not
/// be read or written.
pub fn ensure(
    app: &AppHandle,
    spec: DownloadSpec,
    opts: EnsureOpts,
) -> Result<EnsureResult, String> {
    let row = catalog::row(&spec)?;
    if !opts.force && row.is_ready(app)? {
        return Ok(EnsureResult {
            status: EnsureStatus::Ready,
            job_id: None,
            message: Some("Already installed".into()),
        });
    }

    let joined = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        join_unfinished(&db, &row.key())?
    };
    let job_id = match joined {
        Some(id) => id,
        None => enqueue_job(app, row.as_ref(), opts.force)?,
    };

    // Re-open path when enqueue_job was skipped above but we need to ensure worker wakes.
    notify_worker();
    emit_snapshot(app);

    Ok(EnsureResult {
        status: EnsureStatus::Queued,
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
    if let Requested::Settled { spec } = requested {
        settle_cancelled(app, &spec);
    }
    notify_worker();
    emit_snapshot(app);
    Ok(())
}

/// Tell the row of a queued or paused job that was just cancelled that its job ended, as
/// the worker does for a job it was running. The worker never sees this cancel, so without
/// it a paused runtime job would leave its row "installing", and no card would hear its
/// install ended.
fn settle_cancelled(app: &AppHandle, spec: &DownloadSpec) {
    if let Ok(row) = catalog::row(spec) {
        row.on_end(app, &JobEnd::Cancelled);
        catalog::report_end(app, row.as_ref(), &JobEnd::Cancelled);
    }
}

/// Drop every finished job from Downloads history. Installed files are untouched.
///
/// # Errors
/// The library could not be written.
pub fn clear_history(app: &AppHandle) -> Result<(), String> {
    {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.clear_download_history()?;
    }
    emit_snapshot(app);
    Ok(())
}

/// Job statuses of a download that has not finished.
const UNFINISHED: [DownloadStatus; 3] = [
    DownloadStatus::Queued,
    DownloadStatus::Running,
    DownloadStatus::Paused,
];

/// Remove what the Catalog row `spec` installed that nothing else needs.
///
/// # Errors
/// `spec` names no Catalog row, the row can't be uninstalled, or removal is refused.
pub fn uninstall(app: &AppHandle, spec: &DownloadSpec) -> Result<UninstallSummary, String> {
    catalog::row(spec)?.uninstall(app)
}

/// Cancel every unfinished download whose spec `matches` (before its pack is removed),
/// then wait up to `wait` for any running one to stop.
///
/// # Errors
/// When the library can't be read or written, or a running download has not stopped
/// within `wait` (the cancel stays requested, so trying again shortly works).
pub(crate) fn cancel_matching(
    app: &AppHandle,
    matches: impl Fn(&DownloadSpec) -> bool,
    wait: Duration,
) -> Result<(), String> {
    let mut stopping = Vec::new();
    let mut settled = Vec::new();
    {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        for job in db.list_download_jobs_by_status(&UNFINISHED)? {
            if !matches(&job.spec) {
                continue;
            }
            match control::request_cancel(&db, &job.id)? {
                Requested::Signalled => stopping.push(job.id),
                Requested::Settled { spec } => settled.push(spec),
                Requested::Unchanged => {}
            }
        }
    }
    if stopping.is_empty() && settled.is_empty() {
        return Ok(());
    }
    // After the library lock is let go: a row's end may need it (the runtime's does).
    for spec in &settled {
        settle_cancelled(app, spec);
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
                    .is_some_and(|job| job.status == DownloadStatus::Running);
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

/// The Catalog row of every unfinished download (queued, running or paused).
///
/// # Errors
/// When the library can't be read.
pub(crate) fn unfinished_specs(db: &Db) -> Result<Vec<DownloadSpec>, String> {
    Ok(db
        .list_download_jobs_by_status(&UNFINISHED)?
        .into_iter()
        .map(|job| job.spec)
        .collect())
}

/// Where every unfinished download writes its files (each http step's `dest`, finished
/// steps included): a pack that is still installing needs all of them.
///
/// # Errors
/// When the library can't be read.
pub(crate) fn unfinished_download_dests(db: &Db) -> Result<Vec<PathBuf>, String> {
    download_dests(db, &UNFINISHED)
}

/// Where every download job with one of `statuses` writes its files (each http step's
/// `dest`).
///
/// # Errors
/// When the library can't be read.
pub(crate) fn download_dests(db: &Db, statuses: &[DownloadStatus]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for job in db.list_download_jobs_by_status(statuses)? {
        for step in db.list_download_steps(&job.id)? {
            if step.step_kind != DownloadStepKind::Http {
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

    fn add_job(
        db: &Db,
        id: &str,
        status: DownloadStatus,
        steps: &[(DownloadStepKind, DownloadStatus, &str)],
    ) {
        db.insert_download_job(&DownloadJobRow {
            id: id.into(),
            job_key: format!("blueprint:{id}"),
            title: id.into(),
            spec: DownloadSpec::Blueprint { id: id.into() },
            status,
            error: None,
            // Queue order is the order the test adds them in.
            sort_order: db.next_download_sort_order().unwrap(),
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
                step_kind: *kind,
                label: format!("step {idx}"),
                spec_json: (*spec).into(),
                status: *step_status,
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
        use DownloadStatus::{Done, Paused, Queued, Running};
        use DownloadStepKind::{Action, Http};
        let t = temp_db();
        let spec = |dest: &str| format!(r#"{{"url":"u","dest":"{dest}"}}"#);
        let (a, b, c, d) = (
            spec("D:/lib/m/vae/a"),
            spec("D:/lib/m/unet/b"),
            spec("D:/lib/m/c"),
            spec("D:/lib/m/d"),
        );
        add_job(
            &t.db,
            "installing",
            Running,
            &[
                (Action, Done, r#"{"action":"blueprint_nodes"}"#),
                // Already finished, but the pack is not installed until the job is.
                (Http, Done, &a),
                (Http, Queued, &b),
            ],
        );
        add_job(&t.db, "paused", Paused, &[(Http, Paused, &c)]);
        add_job(&t.db, "finished", Done, &[(Http, Done, &d)]);
        add_job(&t.db, "broken", Queued, &[(Http, Queued, "not json")]);

        let mut dests = unfinished_download_dests(&t.db).unwrap();
        dests.sort();
        let want: Vec<PathBuf> = ["D:/lib/m/c", "D:/lib/m/unet/b", "D:/lib/m/vae/a"]
            .iter()
            .map(PathBuf::from)
            .collect();
        assert_eq!(dests, want);
    }

    fn ids(jobs: &[DownloadJobView]) -> Vec<&str> {
        jobs.iter().map(|j| j.id.as_str()).collect()
    }

    #[test]
    fn snapshot_shows_the_running_job_and_every_paused_one() {
        use DownloadStatus::{Cancelled, Done, Error, Paused, Queued, Running};
        use DownloadStepKind::Action;
        let t = temp_db();
        // DL-4: A was paused, so B started; C was paused too. Both must stay visible.
        add_job(
            &t.db,
            "a",
            Paused,
            &[(Action, Done, "{}"), (Action, Paused, "{}")],
        );
        add_job(&t.db, "b", Running, &[(Action, Running, "{}")]);
        add_job(&t.db, "c", Paused, &[(Action, Paused, "{}")]);
        add_job(&t.db, "d", Queued, &[(Action, Queued, "{}")]);
        add_job(&t.db, "e", Queued, &[(Action, Queued, "{}")]);
        add_job(&t.db, "f", Done, &[(Action, Done, "{}")]);
        add_job(&t.db, "g", Error, &[(Action, Error, "{}")]);
        add_job(&t.db, "h", Cancelled, &[]);

        let snap = build_snapshot(&t.db).unwrap();
        assert_eq!(snap.active.as_ref().map(|j| j.id.as_str()), Some("b"));
        // Each job tells the screens which row it installs, typed.
        let b = snap.active.as_ref().unwrap();
        assert_eq!(b.spec, DownloadSpec::Blueprint { id: "b".into() });
        assert_eq!(b.kind, crate::db::DownloadKind::Blueprint);
        assert_eq!(ids(&snap.paused), ["a", "c"]);
        assert_eq!(ids(&snap.queued), ["d", "e"]);
        let mut history = ids(&snap.history);
        history.sort();
        assert_eq!(history, ["f", "g", "h"]);
        // Each job carries its own steps, in order.
        let a = &snap.paused[0];
        assert_eq!(a.steps.len(), 2);
        assert_eq!(a.steps[1].status, Paused);
        assert_eq!(a.active_label.as_deref(), Some("step 1"));
        assert!(snap
            .history
            .iter()
            .find(|j| j.id == "h")
            .unwrap()
            .steps
            .is_empty());

        // Nothing running: no active job, the paused ones still listed.
        t.db.update_download_job_status("b", Done, None).unwrap();
        let snap = build_snapshot(&t.db).unwrap();
        assert!(snap.active.is_none());
        assert_eq!(ids(&snap.paused), ["a", "c"]);
    }

    #[test]
    fn a_progress_tick_rebuilds_only_the_running_job() {
        use DownloadStatus::{Done, Queued, Running};
        use DownloadStepKind::Http;
        let t = temp_db();
        let spec = r#"{"url":"https://example.com/a","dest":"m/a"}"#;
        add_job(&t.db, "run", Running, &[(Http, Running, spec)]);
        add_job(&t.db, "next", Queued, &[(Http, Queued, spec)]);
        let mut snap = build_snapshot(&t.db).unwrap();

        t.db.update_download_step_status("run-0", Running, None, Some(500), Some(1000))
            .unwrap();
        // A change elsewhere is not picked up by a tick: only the running job is read.
        t.db.update_download_job_status("next", Done, None).unwrap();
        assert!(refresh_running(&t.db, &mut snap, "run").unwrap());
        let run = snap.active.as_ref().unwrap();
        assert_eq!((run.downloaded, run.total), (500, Some(1000)));
        assert_eq!(ids(&snap.queued), ["next"]);

        // Another job's tick, or a job that stopped running, needs a full rebuild.
        assert!(!refresh_running(&t.db, &mut snap, "next").unwrap());
        t.db.update_download_job_status("run", Done, None).unwrap();
        assert!(!refresh_running(&t.db, &mut snap, "run").unwrap());
        assert_eq!(snap.active.as_ref().unwrap().downloaded, 500, "left alone");
    }

    #[test]
    fn a_step_shows_its_running_check_until_it_ends() {
        use DownloadStatus::Running;
        use DownloadStepKind::Http;
        let t = temp_db();
        let spec = r#"{"url":"https://example.com/a","dest":"m/a"}"#;
        // Step ids are unique to this test: the checks live in one map for the whole app.
        add_job(&t.db, "checking", Running, &[(Http, Running, spec)]);
        let check = FileCheckProgress {
            file: "a.safetensors".into(),
            checked: 300,
            size: 1000,
        };
        set_step_check("checking-0", Some(&check));
        let snap = build_snapshot(&t.db).unwrap();
        assert_eq!(snap.active.unwrap().steps[0].checking, Some(check));

        set_step_check("checking-0", None);
        let snap = build_snapshot(&t.db).unwrap();
        assert_eq!(snap.active.unwrap().steps[0].checking, None);
    }

    #[test]
    fn jobs_list_the_key_hosts_their_unfinished_files_come_from() {
        use DownloadStatus::{Done, Queued};
        use DownloadStepKind::{Action, Http};
        use ProviderKind::{CivitAi, HuggingFace};
        let t = temp_db();
        let hf = r#"{"url":"https://huggingface.co/o/r/resolve/main/a.safetensors","dest":"m/a"}"#;
        let hf2 = r#"{"url":"https://huggingface.co/o/r/resolve/main/b.safetensors","dest":"m/b"}"#;
        let civ = r#"{"url":"https://civitai.com/api/download/models/1","dest":"m/c"}"#;
        let direct = r#"{"url":"https://example.com/d.bin","dest":"m/d"}"#;
        add_job(
            &t.db,
            "mixed",
            Queued,
            &[
                (Action, Queued, r#"{"url":"https://civitai.com/x"}"#),
                (Http, Queued, hf),
                (Http, Queued, hf2),
                (Http, Queued, civ),
                (Http, Queued, direct),
            ],
        );
        add_job(
            &t.db,
            "fetched",
            Queued,
            &[(Http, Done, civ), (Http, Queued, direct)],
        );
        let snap = build_snapshot(&t.db).unwrap();
        assert_eq!(snap.queued[0].providers, [HuggingFace, CivitAi]);
        assert!(
            snap.queued[1].providers.is_empty(),
            "its CivitAI file is done"
        );
    }

    #[test]
    fn install_on_a_paused_job_resumes_it() {
        use DownloadStatus::{Done, Paused, Queued, Running};
        use DownloadStepKind::Http;
        let t = temp_db();
        let spec = r#"{"url":"u","dest":"m/a"}"#;
        add_job(
            &t.db,
            "p",
            Paused,
            &[(Http, Done, spec), (Http, Paused, spec)],
        );
        assert_eq!(
            join_unfinished(&t.db, "blueprint:p").unwrap().as_deref(),
            Some("p")
        );
        let job = t.db.get_download_job("p").unwrap().unwrap();
        assert_eq!(job.status, Queued);
        let steps = t.db.list_download_steps("p").unwrap();
        assert_eq!((steps[0].status, steps[1].status), (Done, Queued));

        // A running job is joined as it is; a finished one is not joined at all.
        add_job(&t.db, "r", Running, &[]);
        assert_eq!(
            join_unfinished(&t.db, "blueprint:r").unwrap().as_deref(),
            Some("r")
        );
        assert_eq!(t.db.get_download_job("r").unwrap().unwrap().status, Running);
        add_job(&t.db, "f", Done, &[]);
        assert_eq!(join_unfinished(&t.db, "blueprint:f").unwrap(), None);
        assert_eq!(join_unfinished(&t.db, "blueprint:none").unwrap(), None);
    }

    #[test]
    fn clearing_history_keeps_unfinished_jobs() {
        use DownloadStatus::{Cancelled, Done, Error, Paused, Queued};
        use DownloadStepKind::Action;
        let t = temp_db();
        add_job(&t.db, "q", Queued, &[(Action, Queued, "{}")]);
        add_job(&t.db, "p", Paused, &[(Action, Paused, "{}")]);
        add_job(&t.db, "d", Done, &[(Action, Done, "{}")]);
        add_job(&t.db, "e", Error, &[(Action, Error, "{}")]);
        add_job(&t.db, "c", Cancelled, &[(Action, Cancelled, "{}")]);
        assert_eq!(t.db.clear_download_history().unwrap(), 3);
        let snap = build_snapshot(&t.db).unwrap();
        assert!(snap.history.is_empty());
        assert_eq!(
            (ids(&snap.queued), ids(&snap.paused)),
            (vec!["q"], vec!["p"])
        );
        assert!(
            t.db.list_download_steps("d").unwrap().is_empty(),
            "steps go too"
        );
    }
}
