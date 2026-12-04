use crate::commands::AppState;
use crate::db::{Db, DownloadStatus, DownloadStepKind, DownloadStepRow};
use crate::download::{JobControl, StepError};
use crate::notify;
use crate::providers;
use crate::relocating;
use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Manager};

use super::api::emit_snapshot;
use super::catalog::{self, CatalogRow};
use super::control;
use super::steps::run_step;
use super::HISTORY_KEEP;

/// Save a failed step's error on the step and its job, then prune history. Secrets
/// (a CivitAI `token=` in a request URL) are removed first, and the redacted message is
/// returned: it is the only form of the error that may be emitted.
fn record_failure(db: &Db, job_id: &str, step_id: &str, err: &str) -> String {
    let err = providers::redact(err);
    let _ = db.update_download_step_status(step_id, DownloadStatus::Error, Some(&err), None, None);
    let _ = db.update_download_job_status(job_id, DownloadStatus::Error, Some(&err));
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
    fn enter(host: &dyn WorkerHost) -> Option<Self> {
        let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if host.gate_held() {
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

/// What the download worker needs from the app: the library, the screens, each row's hooks
/// and the real steps. The app passes [`AppWorker`]; tests pass a fake, so picking, running
/// and finishing a job is checked without a Tauri app.
pub(crate) trait WorkerHost {
    /// The library.
    fn db(&self) -> &Mutex<Db>;

    /// True while a data-folder move holds the relocating gate: the worker takes no job.
    fn gate_held(&self) -> bool;

    /// Send the download queue to the screens.
    fn snapshot(&self);

    /// Probe the sizes of a started job's downloads, so its combined % is right.
    fn seed_totals(&self, job_id: &str);

    /// The steps that run job `job_id`, stopping when `control` asks.
    fn steps<'a>(&'a self, job_id: &'a str, control: &'a JobControl) -> Box<dyn StepRunner + 'a>;

    /// [`CatalogRow::on_start`].
    fn row_started(&self, row: &dyn CatalogRow);

    /// [`CatalogRow::on_end`].
    fn row_ended(&self, row: &dyn CatalogRow, end: &JobEnd);

    /// [`catalog::report_end`]: the row's `catalog://progress`, then its own done hook.
    fn row_done(&self, row: &dyn CatalogRow, end: &JobEnd);

    /// [`notify::install_ended`].
    fn install_ended(&self, ended: Option<(&str, bool)>, queue_empty: bool);
}

/// The real [`WorkerHost`].
struct AppWorker {
    app: AppHandle,
}

impl WorkerHost for AppWorker {
    fn db(&self) -> &Mutex<Db> {
        &self.app.state::<AppState>().inner().db
    }

    fn gate_held(&self) -> bool {
        relocating::is_held()
    }

    fn snapshot(&self) {
        emit_snapshot(&self.app);
    }

    fn seed_totals(&self, job_id: &str) {
        super::steps::seed_http_totals(&self.app, job_id);
    }

    fn steps<'a>(&'a self, job_id: &'a str, control: &'a JobControl) -> Box<dyn StepRunner + 'a> {
        Box::new(AppSteps {
            app: &self.app,
            job_id,
            control,
        })
    }

    fn row_started(&self, row: &dyn CatalogRow) {
        row.on_start(&self.app);
    }

    fn row_ended(&self, row: &dyn CatalogRow, end: &JobEnd) {
        row.on_end(&self.app, end);
    }

    fn row_done(&self, row: &dyn CatalogRow, end: &JobEnd) {
        catalog::report_end(&self.app, row, end);
    }

    fn install_ended(&self, ended: Option<(&str, bool)>, queue_empty: bool) {
        notify::install_ended(&self.app, ended, queue_empty);
    }
}

pub fn start_worker(app: AppHandle) {
    let host = AppWorker { app };
    thread::spawn(move || {
        if let Ok(db) = host.db().lock() {
            let _ = db.reset_running_downloads_on_startup();
        };
        host.snapshot();
        loop {
            // A panic outside a step (a step's own panic fails just its job) must not end the
            // thread: every later download would sit queued until the app restarts.
            if panic::catch_unwind(AssertUnwindSafe(|| worker_pass(&host))).is_err() {
                log::error!("download worker recovered from a panic; carrying on");
            }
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

fn worker_pass(host: &dyn WorkerHost) {
    // Keep combined % accurate for jobs that started before sizes were known.
    // Nothing runs while the data folder moves (the library is closed).
    if !host.gate_held() {
        if let Ok(db) = host.db().lock() {
            if let Ok(running) =
                db.list_download_jobs_by_status(&[DownloadStatus::Running, DownloadStatus::Paused])
            {
                drop(db);
                for job in running {
                    host.seed_totals(&job.id);
                }
            }
        };
    }
    run_next_job(host);
}

/// Take the first queued job (unless a data-folder move holds the gate), run it, and tell its
/// row, the screens and the install notification how it ended.
pub(crate) fn run_next_job(host: &dyn WorkerHost) {
    let Some(_busy) = BusyGuard::enter(host) else {
        return;
    };
    let db = host.db();
    let job = {
        let Ok(db) = db.lock() else {
            return;
        };
        // Only queued jobs; a paused one waits for Resume.
        let queued = db
            .list_download_jobs_by_status(&[DownloadStatus::Queued])
            .ok();
        queued.and_then(|v| v.into_iter().next())
    };
    let Some(job) = job else {
        return;
    };

    // Registered before the claim, so once the row reads "running" a pause or cancel
    // always finds the control (see `control`).
    let job_control = JobControl::new();
    let _registered = control::register(&job.id, &job_control);
    if !claim(db, &job.id) {
        // Paused or cancelled between the pick and the claim: that request wins.
        return;
    }

    // Every stored spec came from a row, so this only fails for a row a later build dropped:
    // its steps still run, with nobody told how they went.
    let row = catalog::row(&job.spec)
        .inspect_err(|e| log::warn!("download {}: {e}", job.id))
        .ok();

    run_claimed(
        db,
        &job.id,
        || {
            host.snapshot();
            if let Some(row) = &row {
                host.row_started(row.as_ref());
            }
            drive_job(
                db,
                &job.id,
                &job_control,
                host.steps(&job.id, &job_control).as_mut(),
            )
        },
        |end| {
            finish_job(host, row.as_deref(), end);
            notify_install_end(host, &job.title, end);
        },
    );
}

/// Count a done or failed install toward the next "Install finished" notification, which is
/// posted once nothing is left queued. Paused and cancelled jobs don't count, but can still be
/// the last of a run.
fn notify_install_end(host: &dyn WorkerHost, title: &str, end: &JobEnd) {
    let ended = match end {
        JobEnd::Done => Some((title, true)),
        JobEnd::Failed(_) => Some((title, false)),
        JobEnd::Paused | JobEnd::Cancelled => None,
    };
    let queue_empty = lock_db(host.db())
        .list_download_jobs_by_status(&[DownloadStatus::Queued])
        .map(|queued| queued.is_empty())
        .unwrap_or(true);
    host.install_ended(ended, queue_empty);
}

/// Run a claimed job: `work` (the row's start hook, then the steps), then `finish` with how it
/// ended. `finish` runs even when `work` panics outside the steps (a step's own panic already
/// fails just that step): the job is failed, and `finish` hears [`JobEnd::Failed`]. So the
/// row always learns how its job ended, and lets go of what its start took: the runtime row
/// releases the GPU-lane hold it took at the start (a pause keeps it, as the job has not ended).
fn run_claimed(
    db: &Mutex<Db>,
    job_id: &str,
    work: impl FnOnce() -> JobEnd,
    finish: impl FnOnce(&JobEnd),
) {
    let end = panic::catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|payload| {
        let detail = panic_text(payload.as_ref());
        log::error!("download worker crashed running {job_id}: {detail}");
        end_after_crash(db, job_id, &detail)
    });
    finish(&end);
}

/// How a job ended when the worker crashed outside its steps. A job still `running` (or
/// `queued`) is failed, with the step it was on, so it doesn't read "running" with nobody
/// running it until the next launch. A job whose end was already recorded keeps it.
fn end_after_crash(db: &Mutex<Db>, job_id: &str, detail: &str) -> JobEnd {
    let (job, running_step) = {
        let db = lock_db(db);
        let job = db.get_download_job(job_id).ok().flatten();
        let running_step = db.list_download_steps(job_id).ok().and_then(|steps| {
            steps
                .into_iter()
                .find(|s| s.status == DownloadStatus::Running)
                .map(|s| s.id)
        });
        (job, running_step)
    };
    match job.map(|job| (job.status, job.error)) {
        Some((DownloadStatus::Done, _)) => JobEnd::Done,
        Some((DownloadStatus::Paused, _)) => JobEnd::Paused,
        Some((DownloadStatus::Cancelled, _)) => JobEnd::Cancelled,
        Some((DownloadStatus::Error, error)) => JobEnd::Failed(error.unwrap_or_default()),
        _ => fail_job(
            db,
            job_id,
            running_step.as_deref(),
            &format!("The download worker crashed: {detail}"),
        ),
    }
}

/// Tell the row and the screens how its job ended.
fn finish_job(host: &dyn WorkerHost, row: Option<&dyn CatalogRow>, end: &JobEnd) {
    // A paused job has not ended: a runtime install keeps reading "installing".
    if *end == JobEnd::Paused {
        host.snapshot();
        return;
    }
    if let Some(row) = row {
        host.row_ended(row, end);
    }
    if *end == JobEnd::Done {
        // Snapshot first so the UI clears the active runtime job before "done".
        // Otherwise maybeAutoStartComfy sees active.kind === "runtime" and skips.
        host.snapshot();
        if let Some(row) = row {
            host.row_done(row, end);
        }
    } else {
        if let Some(row) = row {
            host.row_done(row, end);
        }
        host.snapshot();
    }
}

/// Mark `job_id` running if it is still queued.
fn claim(db: &Mutex<Db>, job_id: &str) -> bool {
    match lock_db(db).claim_download_job(job_id) {
        Ok(claimed) => claimed,
        Err(e) => {
            log::warn!("could not start download {job_id}: {e}");
            false
        }
    }
}

/// The library for the worker's own bookkeeping. A step that panicked while holding the lock
/// poisons it; the panic was caught, so the worker clears that and carries on rather than
/// leaving every later download (and the rest of the app) locked out.
fn lock_db(db: &Mutex<Db>) -> MutexGuard<'_, Db> {
    db.lock().unwrap_or_else(|poisoned| {
        db.clear_poison();
        poisoned.into_inner()
    })
}

/// How a claimed job ended this time round.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum JobEnd {
    /// Every step finished.
    Done,
    /// Paused; finished steps stay done and the rest wait for Resume.
    Paused,
    /// Cancelled; unfinished steps are marked cancelled.
    Cancelled,
    /// A step failed (or panicked). Carries the message as stored, secrets removed.
    Failed(String),
}

/// What [`drive_job`] needs from the app for each step.
pub(crate) trait StepRunner {
    /// Run one step to the end. Called with the step already marked `running`.
    ///
    /// # Errors
    /// Why the step stopped early.
    fn run(&mut self, step: &DownloadStepRow) -> Result<(), StepError>;

    /// A step or the job changed in the library (the app re-sends the queue snapshot).
    fn changed(&mut self);

    /// Checks made each time the job starts (or resumes), before its next step runs.
    ///
    /// # Errors
    /// Why the job can't start, in plain words; the job fails with it.
    fn preflight(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// The real steps: downloads, unpacking, pip and git, reporting to the app.
struct AppSteps<'a> {
    app: &'a AppHandle,
    job_id: &'a str,
    control: &'a JobControl,
}

impl StepRunner for AppSteps<'_> {
    fn run(&mut self, step: &DownloadStepRow) -> Result<(), StepError> {
        // Size probes after the step is visible — HEAD can take tens of seconds
        // and previously left the UI stuck on "Starting…" with every step Waiting.
        if step.step_kind == DownloadStepKind::Http {
            super::steps::seed_http_totals(self.app, self.job_id);
        }
        run_step(self.app, self.job_id, step, self.control)
    }

    fn changed(&mut self) {
        emit_snapshot(self.app);
    }

    fn preflight(&mut self) -> Result<(), String> {
        // A full drive fails now with a plain message, not an hour in with an OS error.
        super::steps::check_space(self.app, self.job_id)
    }
}

/// Run the unfinished steps of a claimed job in order and record how it ends.
///
/// `control` is checked before every step, so a pause or cancel asked for while a step that
/// can't stop part-way (configure) was running lands as soon as it finishes. A step that
/// fails while the job is being paused or cancelled counts as paused or cancelled. A step that
/// panics fails the job; the worker keeps running.
pub(crate) fn drive_job(
    db: &Mutex<Db>,
    job_id: &str,
    control: &JobControl,
    steps: &mut dyn StepRunner,
) -> JobEnd {
    let pending = lock_db(db).list_download_steps(job_id);
    let pending = match pending {
        Ok(rows) => rows,
        Err(e) => return fail_job(db, job_id, None, &e),
    };
    if let Err(stop) = control.check() {
        return stop_job(db, job_id, None, &stop);
    }
    if let Err(e) = steps.preflight() {
        return fail_job(db, job_id, None, &e);
    }

    for step in pending {
        if matches!(
            step.status,
            DownloadStatus::Done | DownloadStatus::Cancelled
        ) {
            continue;
        }
        if let Err(stop) = control.check() {
            return stop_job(db, job_id, None, &stop);
        }
        let _ = lock_db(db).update_download_step_status(
            &step.id,
            DownloadStatus::Running,
            None,
            None,
            None,
        );
        steps.changed();

        let result =
            panic::catch_unwind(AssertUnwindSafe(|| steps.run(&step))).unwrap_or_else(|payload| {
                Err(StepError::Failed(format!(
                    "{} crashed: {}",
                    step.label,
                    panic_text(payload.as_ref())
                )))
            });
        match result.map_err(|err| control.classify(err)) {
            Ok(()) => {
                let _ = lock_db(db).update_download_step_status(
                    &step.id,
                    DownloadStatus::Done,
                    None,
                    None,
                    None,
                );
                steps.changed();
            }
            Err(StepError::Failed(err)) => return fail_job(db, job_id, Some(&step.id), &err),
            Err(stop) => return stop_job(db, job_id, Some(&step.id), &stop),
        }
    }

    {
        let db = lock_db(db);
        let _ = db.update_download_job_status(job_id, DownloadStatus::Done, None);
        let _ = db.prune_download_history(HISTORY_KEEP);
    }
    JobEnd::Done
}

/// Record a pause or cancel. `step_id` is the step it interrupted, if any (between steps
/// there is none: the next step simply stays queued).
fn stop_job(db: &Mutex<Db>, job_id: &str, step_id: Option<&str>, stop: &StepError) -> JobEnd {
    let db = lock_db(db);
    if *stop == StepError::Paused {
        if let Some(step_id) = step_id {
            let _ = db.update_download_step_status(
                step_id,
                DownloadStatus::Paused,
                Some("paused"),
                None,
                None,
            );
        }
        let _ = db.update_download_job_status(job_id, DownloadStatus::Paused, None);
        JobEnd::Paused
    } else {
        let _ = control::mark_cancelled(&db, job_id);
        JobEnd::Cancelled
    }
}

fn fail_job(db: &Mutex<Db>, job_id: &str, step_id: Option<&str>, err: &str) -> JobEnd {
    let db = lock_db(db);
    let err = match step_id {
        Some(step_id) => record_failure(&db, job_id, step_id, err),
        None => {
            let err = providers::redact(err);
            let _ = db.update_download_job_status(job_id, DownloadStatus::Error, Some(&err));
            let _ = db.prune_download_history(HISTORY_KEEP);
            err
        }
    };
    JobEnd::Failed(err)
}

fn panic_text(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unexpected error (see the log)".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DownloadJobRow;
    use crate::download::{fetch_to, DownloadProgress, RetryPolicy, TransferHooks};
    use crate::download_manager::DownloadSpec;
    use crate::providers::{ProviderKind, TEST_CIVITAI_KEY};
    use crate::recipe::RecipeArch;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::Arc;

    /// Collects every progress event the transfer would emit.
    struct Recorder(Vec<DownloadProgress>);

    impl TransferHooks for Recorder {
        fn check(&self) -> Result<(), StepError> {
            Ok(())
        }

        fn progress(&mut self, progress: DownloadProgress) {
            self.0.push(progress);
        }
    }

    /// A library in a temp folder, removed on drop.
    struct TestDb {
        dir: PathBuf,
        db: Arc<Mutex<Db>>,
    }

    impl TestDb {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("ogs-worker-{}", uuid::Uuid::new_v4()));
            let db = Arc::new(Mutex::new(Db::open(&dir.join("db")).unwrap()));
            Self { dir, db }
        }

        fn db(&self) -> MutexGuard<'_, Db> {
            self.db.lock().unwrap()
        }

        /// A job with one step per label, all in `status`.
        fn job(&self, status: &str, labels: &[&str]) -> String {
            let job_id = uuid::Uuid::new_v4().to_string();
            let status = DownloadStatus::parse(status);
            let db = self.db();
            db.insert_download_job(&DownloadJobRow {
                id: job_id.clone(),
                job_key: format!("lora:{job_id}:flux"),
                title: "Test LoRA".into(),
                spec: DownloadSpec::Lora {
                    id: job_id.clone(),
                    arch: RecipeArch::Flux,
                },
                status,
                error: None,
                sort_order: 1,
                created_at: 0,
                updated_at: 0,
                started_at: None,
                finished_at: None,
            })
            .unwrap();
            for (idx, label) in labels.iter().enumerate() {
                db.insert_download_step(&DownloadStepRow {
                    id: format!("{job_id}-{label}"),
                    job_id: job_id.clone(),
                    idx: idx as i64,
                    step_kind: DownloadStepKind::Action,
                    label: (*label).into(),
                    spec_json: "{}".into(),
                    status: if status == DownloadStatus::Running {
                        DownloadStatus::Queued
                    } else {
                        status
                    },
                    bytes_done: 0,
                    bytes_total: None,
                    error: None,
                    updated_at: 0,
                })
                .unwrap();
            }
            job_id
        }

        fn job_status(&self, job_id: &str) -> &'static str {
            self.db()
                .get_download_job(job_id)
                .unwrap()
                .unwrap()
                .status
                .as_str()
        }

        /// `label → status` for every step of the job.
        fn steps(&self, job_id: &str) -> HashMap<String, &'static str> {
            self.db()
                .list_download_steps(job_id)
                .unwrap()
                .into_iter()
                .map(|s| (s.label, s.status.as_str()))
                .collect()
        }
    }

    impl Drop for TestDb {
        fn drop(&mut self) {
            if let Ok(mut db) = self.db.lock() {
                let _ = db.close_disk();
            }
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    type Script = Box<dyn FnMut(&JobControl) -> Result<(), StepError>>;

    /// Runs each step by its label from a script, and remembers what ran.
    struct Scripted {
        control: JobControl,
        script: HashMap<&'static str, Script>,
        ran: Vec<String>,
        /// What the start-of-job check says (e.g. the disk is full).
        refuse: Option<&'static str>,
    }

    impl Scripted {
        fn new(control: &JobControl) -> Self {
            Self {
                control: control.clone(),
                script: HashMap::new(),
                ran: Vec::new(),
                refuse: None,
            }
        }

        fn on(
            mut self,
            label: &'static str,
            f: impl FnMut(&JobControl) -> Result<(), StepError> + 'static,
        ) -> Self {
            self.script.insert(label, Box::new(f));
            self
        }
    }

    impl StepRunner for Scripted {
        fn run(&mut self, step: &DownloadStepRow) -> Result<(), StepError> {
            assert_eq!(
                step.status,
                DownloadStatus::Queued,
                "rows are read before the run"
            );
            self.ran.push(step.label.clone());
            match self.script.get_mut(step.label.as_str()) {
                Some(f) => f(&self.control),
                None => Ok(()),
            }
        }

        fn changed(&mut self) {}

        fn preflight(&mut self) -> Result<(), String> {
            self.refuse.map_or(Ok(()), |why| Err(why.into()))
        }
    }

    /// Claim and drive a job like the worker does.
    fn work(t: &TestDb, job_id: &str, runner: &mut Scripted) -> Option<JobEnd> {
        let control = runner.control.clone();
        let _registered = control::register(job_id, &control);
        if !claim(&t.db, job_id) {
            return None;
        }
        Some(drive_job(&t.db, job_id, &control, runner))
    }

    #[test]
    fn every_step_runs_in_order_and_the_job_is_done() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b", "c"]);
        let mut steps = Scripted::new(&JobControl::new());
        assert_eq!(work(&t, &job, &mut steps), Some(JobEnd::Done));
        assert_eq!(steps.ran, ["a", "b", "c"]);
        assert_eq!(t.job_status(&job), "done");
        assert!(t.steps(&job).values().all(|s| *s == "done"));
    }

    #[test]
    fn pause_mid_step_keeps_finished_steps_and_resume_carries_on() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b", "c"]);
        let control = JobControl::new();
        // The step notices the pause and stops, as a transfer or pip run does.
        let mut steps = Scripted::new(&control).on("b", |c| {
            c.pause();
            c.check()
        });
        assert_eq!(work(&t, &job, &mut steps), Some(JobEnd::Paused));
        assert_eq!(steps.ran, ["a", "b"]);
        assert_eq!(t.job_status(&job), "paused");
        let s = t.steps(&job);
        assert_eq!((s["a"], s["b"], s["c"]), ("done", "paused", "queued"));

        // Paused jobs are not picked up again on their own.
        assert_eq!(work(&t, &job, &mut Scripted::new(&JobControl::new())), None);

        control::request_resume(&t.db(), &job).unwrap();
        assert_eq!(t.job_status(&job), "queued");
        // A fresh control: the old pause doesn't follow the job into its next run.
        let mut steps = Scripted::new(&JobControl::new());
        assert_eq!(work(&t, &job, &mut steps), Some(JobEnd::Done));
        assert_eq!(steps.ran, ["b", "c"], "the finished step is not run again");
        assert_eq!(t.job_status(&job), "done");
    }

    #[test]
    fn pause_during_a_step_that_cannot_stop_lands_before_the_next_step() {
        let t = TestDb::new();
        let job = t.job("queued", &["configure", "pip"]);
        let mut steps = Scripted::new(&JobControl::new()).on("configure", |c| {
            c.pause();
            Ok(())
        });
        assert_eq!(work(&t, &job, &mut steps), Some(JobEnd::Paused));
        assert_eq!(steps.ran, ["configure"]);
        let s = t.steps(&job);
        assert_eq!((s["configure"], s["pip"]), ("done", "queued"));
    }

    #[test]
    fn a_failure_while_paused_or_cancelled_is_not_an_error() {
        // e.g. the zip download stopped and its caller only saw "my download failed".
        for (stop, want, step_status) in [
            (
                JobControl::pause as fn(&JobControl),
                JobEnd::Paused,
                "paused",
            ),
            (JobControl::cancel, JobEnd::Cancelled, "cancelled"),
        ] {
            let t = TestDb::new();
            let job = t.job("queued", &["node", "after"]);
            let mut steps = Scripted::new(&JobControl::new()).on("node", move |c| {
                stop(c);
                Err("zip: paused".into())
            });
            assert_eq!(work(&t, &job, &mut steps), Some(want));
            assert_eq!(steps.ran, ["node"], "no fallback, no next step");
            let s = t.steps(&job);
            assert_eq!(s["node"], step_status);
            assert_ne!(t.job_status(&job), "error");
        }
    }

    #[test]
    fn cancel_mid_step_cancels_every_unfinished_step() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b", "c"]);
        let mut steps = Scripted::new(&JobControl::new()).on("b", |c| {
            c.cancel();
            c.check()
        });
        assert_eq!(work(&t, &job, &mut steps), Some(JobEnd::Cancelled));
        assert_eq!(t.job_status(&job), "cancelled");
        let s = t.steps(&job);
        assert_eq!((s["a"], s["b"], s["c"]), ("done", "cancelled", "cancelled"));
    }

    #[test]
    fn a_failed_step_fails_the_job_and_stops() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b"]);
        let mut steps = Scripted::new(&JobControl::new()).on("a", |_| {
            Err("HTTP 500 https://civitai.com/api/download/models/1?token=sekrit".into())
        });
        let end = work(&t, &job, &mut steps).unwrap();
        let JobEnd::Failed(err) = end else {
            panic!("expected a failure, got {end:?}");
        };
        assert!(!err.contains("sekrit"), "stored errors are redacted: {err}");
        assert_eq!(steps.ran, ["a"]);
        assert_eq!(t.job_status(&job), "error");
        assert_eq!(t.steps(&job)["b"], "queued");
    }

    #[test]
    fn a_job_that_wont_fit_fails_before_any_step_runs() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b"]);
        let mut steps = Scripted::new(&JobControl::new());
        steps.refuse = Some("Not enough disk space: this download needs about 9 GB");
        let end = work(&t, &job, &mut steps).unwrap();
        assert_eq!(
            end,
            JobEnd::Failed("Not enough disk space: this download needs about 9 GB".into())
        );
        assert!(steps.ran.is_empty(), "nothing was downloaded");
        assert_eq!(t.job_status(&job), "error");
        let error = t.db().get_download_job(&job).unwrap().unwrap().error;
        assert!(error.unwrap().contains("disk space"));
    }

    #[test]
    fn a_panicking_step_fails_its_job_and_the_next_job_still_runs() {
        let t = TestDb::new();
        let first = t.job("queued", &["boom"]);
        let mut steps = Scripted::new(&JobControl::new()).on("boom", |_| {
            panic!("index out of bounds");
        });
        let end = work(&t, &first, &mut steps).unwrap();
        assert!(
            matches!(&end, JobEnd::Failed(e) if e.contains("index out of bounds")),
            "{end:?}"
        );
        assert_eq!(t.job_status(&first), "error");
        assert_eq!(t.steps(&first)["boom"], "error");

        let second = t.job("queued", &["a"]);
        assert_eq!(
            work(&t, &second, &mut Scripted::new(&JobControl::new())),
            Some(JobEnd::Done)
        );
    }

    #[test]
    fn a_step_that_panics_holding_the_library_does_not_lock_it_for_good() {
        let t = TestDb::new();
        let job = t.job("queued", &["boom"]);
        let db = t.db.clone();
        let mut steps = Scripted::new(&JobControl::new()).on("boom", move |_| {
            let _held = db.lock().unwrap();
            panic!("panicked holding the lock");
        });
        assert!(matches!(
            work(&t, &job, &mut steps),
            Some(JobEnd::Failed(_))
        ));
        assert!(
            !t.db.is_poisoned(),
            "the worker clears the poison it caused"
        );
        assert_eq!(t.job_status(&job), "error");
    }

    /// A stand-in for the runtime row's GPU-lane hold: taken by its start hook, released by
    /// its end hook unless the job only paused (as `finish_job` does).
    #[derive(Default)]
    struct LaneHold {
        held: Cell<bool>,
        ends: RefCell<Vec<JobEnd>>,
    }

    impl LaneHold {
        fn take(&self) {
            self.held.set(true);
        }

        fn finish(&self, end: &JobEnd) {
            if *end != JobEnd::Paused {
                self.held.set(false);
            }
            self.ends.borrow_mut().push(end.clone());
        }
    }

    #[test]
    fn a_panic_outside_the_steps_fails_the_job_and_still_releases_its_hold() {
        // e.g. sending the queue snapshot panics after the runtime row took the lane.
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        assert!(claim(&t.db, &job));
        let hold = LaneHold::default();
        run_claimed(
            &t.db,
            &job,
            || {
                hold.take();
                panic!("emit failed");
            },
            |end| hold.finish(end),
        );
        assert!(!hold.held.get(), "the lane is free again without a restart");
        let ends = hold.ends.take();
        assert!(
            matches!(ends.as_slice(), [JobEnd::Failed(e)] if e.contains("emit failed")),
            "{ends:?}"
        );
        assert_eq!(t.job_status(&job), "error");
    }

    #[test]
    fn a_crash_between_steps_fails_the_step_it_was_on() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b"]);
        assert!(claim(&t.db, &job));
        let hold = LaneHold::default();
        run_claimed(
            &t.db,
            &job,
            || {
                hold.take();
                // The step was marked running, then telling the screens panicked.
                t.db()
                    .update_download_step_status(
                        &format!("{job}-a"),
                        DownloadStatus::Running,
                        None,
                        None,
                        None,
                    )
                    .unwrap();
                panic!("snapshot failed");
            },
            |end| hold.finish(end),
        );
        assert!(!hold.held.get());
        assert_eq!(t.job_status(&job), "error");
        let s = t.steps(&job);
        assert_eq!((s["a"], s["b"]), ("error", "queued"));
    }

    #[test]
    fn a_crash_after_the_end_was_recorded_keeps_that_end() {
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        assert!(claim(&t.db, &job));
        let control = JobControl::new();
        let hold = LaneHold::default();
        run_claimed(
            &t.db,
            &job,
            || {
                hold.take();
                drive_job(&t.db, &job, &control, &mut Scripted::new(&control));
                panic!("late panic");
            },
            |end| hold.finish(end),
        );
        assert_eq!(hold.ends.take(), [JobEnd::Done]);
        assert!(!hold.held.get());
        assert_eq!(t.job_status(&job), "done");
    }

    #[test]
    fn a_paused_job_keeps_its_hold_until_it_ends() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b"]);
        let control = JobControl::new();
        let _registered = control::register(&job, &control);
        assert!(claim(&t.db, &job));
        let hold = LaneHold::default();
        let mut steps = Scripted::new(&control).on("a", |c| {
            c.pause();
            c.check()
        });
        run_claimed(
            &t.db,
            &job,
            || {
                hold.take();
                drive_job(&t.db, &job, &control, &mut steps)
            },
            |end| hold.finish(end),
        );
        assert_eq!(hold.ends.take(), [JobEnd::Paused]);
        assert!(
            hold.held.get(),
            "a paused runtime install still holds the lane"
        );
    }

    #[test]
    fn cancel_before_the_claim_wins_and_nothing_runs() {
        // DL-9: the worker picked the job, then Cancel landed before it was marked running.
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        let control = JobControl::new();
        let _registered = control::register(&job, &control);
        assert!(matches!(
            control::request_cancel(&t.db(), &job).unwrap(),
            control::Requested::Settled { .. }
        ));
        assert!(!claim(&t.db, &job), "the cancel wins");
        assert_eq!(t.job_status(&job), "cancelled");
        assert_eq!(t.steps(&job)["a"], "cancelled");
    }

    #[test]
    fn cancel_after_the_claim_reaches_the_worker() {
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        let control = JobControl::new();
        let _registered = control::register(&job, &control);
        assert!(claim(&t.db, &job));
        assert_eq!(
            control::request_cancel(&t.db(), &job).unwrap(),
            control::Requested::Signalled
        );
        let mut steps = Scripted::new(&control);
        assert_eq!(
            drive_job(&t.db, &job, &control, &mut steps),
            JobEnd::Cancelled
        );
        assert!(steps.ran.is_empty(), "stopped before the first step");
        assert_eq!(t.job_status(&job), "cancelled");
        assert_eq!(t.steps(&job)["a"], "cancelled");
    }

    #[test]
    fn pause_before_the_claim_parks_the_job() {
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        control::request_pause(&t.db(), &job).unwrap();
        assert_eq!(work(&t, &job, &mut Scripted::new(&JobControl::new())), None);
        assert_eq!(t.job_status(&job), "paused");
    }

    #[test]
    fn a_request_only_reaches_its_own_job() {
        let t = TestDb::new();
        let a = t.job("queued", &["x"]);
        let b = t.job("queued", &["x"]);
        let (ca, cb) = (JobControl::new(), JobControl::new());
        let _ra = control::register(&a, &ca);
        let _rb = control::register(&b, &cb);
        assert!(claim(&t.db, &a) && claim(&t.db, &b));
        control::request_pause(&t.db(), &a).unwrap();
        control::request_cancel(&t.db(), &b).unwrap();
        // Resuming B must not clear the pause meant for A.
        control::request_resume(&t.db(), &b).unwrap();
        assert_eq!(ca.check(), Err(StepError::Paused));
        assert_eq!(cb.check(), Err(StepError::Cancelled));
    }

    #[test]
    fn a_finished_job_is_not_reopened_by_late_requests() {
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        assert_eq!(
            work(&t, &job, &mut Scripted::new(&JobControl::new())),
            Some(JobEnd::Done)
        );
        for request in [
            control::request_pause,
            control::request_cancel,
            control::request_resume,
        ] {
            assert_eq!(
                request(&t.db(), &job).unwrap(),
                control::Requested::Unchanged
            );
        }
        assert_eq!(t.job_status(&job), "done");
        assert!(control::request_pause(&t.db(), "no-such-job").is_err());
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
        let client = crate::http_client::blocking_builder()
            .resolve("civitai.com", addr)
            .build()
            .unwrap();
        let url = format!("https://civitai.com:{}/api/download/models/1", addr.port());

        let t = TestDb::new();
        let mut events = Recorder(Vec::new());
        let raw = fetch_to(
            &client,
            &url,
            &url,
            &t.dir.join("lora.safetensors"),
            None,
            &mut events,
            RetryPolicy::NEVER,
        )
        .unwrap_err()
        .to_string();
        // The key really was sent, and the raw transfer error carries it.
        assert!(raw.contains(TEST_CIVITAI_KEY), "{raw}");

        let job_id = t.job("running", &["Download"]);
        let step_id = format!("{job_id}-Download");
        let emitted = record_failure(&t.db(), &job_id, &step_id, &raw);

        let job = t.db().get_download_job(&job_id).unwrap().unwrap();
        let step = t.db().list_download_steps(&job_id).unwrap().remove(0);
        assert_eq!(job.status, DownloadStatus::Error);
        assert_eq!(step.status, DownloadStatus::Error);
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
    }

    /// A worker host that records what the worker told the app, in order.
    struct FakeWorker {
        db: Arc<Mutex<Db>>,
        gate_held: bool,
        log: RefCell<Vec<String>>,
        /// The step that fails, and the one that notices a pause.
        fail_at: Option<&'static str>,
        pause_at: Option<&'static str>,
        /// The row's start hook panics.
        start_panics: bool,
    }

    impl FakeWorker {
        fn new(t: &TestDb) -> Self {
            Self {
                db: t.db.clone(),
                gate_held: false,
                log: RefCell::new(Vec::new()),
                fail_at: None,
                pause_at: None,
                start_panics: false,
            }
        }

        fn note(&self, what: impl Into<String>) {
            self.log.borrow_mut().push(what.into());
        }

        fn log(&self) -> Vec<String> {
            self.log.take()
        }
    }

    /// Steps that log each run and fail or pause where the fake host says.
    struct FakeSteps<'a> {
        host: &'a FakeWorker,
        control: &'a JobControl,
    }

    impl StepRunner for FakeSteps<'_> {
        fn run(&mut self, step: &DownloadStepRow) -> Result<(), StepError> {
            self.host.note(format!("run {}", step.label));
            if self.host.pause_at == Some(step.label.as_str()) {
                self.control.pause();
                return self.control.check();
            }
            if self.host.fail_at == Some(step.label.as_str()) {
                return Err("HTTP 404".into());
            }
            Ok(())
        }

        fn changed(&mut self) {}
    }

    impl WorkerHost for FakeWorker {
        fn db(&self) -> &Mutex<Db> {
            &self.db
        }

        fn gate_held(&self) -> bool {
            self.gate_held
        }

        fn snapshot(&self) {
            self.note("snapshot");
        }

        fn seed_totals(&self, job_id: &str) {
            self.note(format!("sizes {job_id}"));
        }

        fn steps<'a>(
            &'a self,
            _job_id: &'a str,
            control: &'a JobControl,
        ) -> Box<dyn StepRunner + 'a> {
            Box::new(FakeSteps {
                host: self,
                control,
            })
        }

        fn row_started(&self, row: &dyn CatalogRow) {
            self.note(format!("start {}", row.key()));
            if self.start_panics {
                panic!("the row's start hook broke");
            }
        }

        fn row_ended(&self, row: &dyn CatalogRow, end: &JobEnd) {
            self.note(format!("end {} {end:?}", row.key()));
        }

        fn row_done(&self, row: &dyn CatalogRow, end: &JobEnd) {
            self.note(format!("done {} {end:?}", row.key()));
        }

        fn install_ended(&self, ended: Option<(&str, bool)>, queue_empty: bool) {
            self.note(format!("installs {ended:?} queue_empty={queue_empty}"));
        }
    }

    #[test]
    fn the_worker_runs_a_queued_job_and_tells_the_row_and_screens_in_order() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b"]);
        let host = FakeWorker::new(&t);
        run_next_job(&host);
        let key = format!("lora:{job}:flux");
        assert_eq!(
            host.log(),
            [
                "snapshot".to_string(),
                format!("start {key}"),
                "run a".into(),
                "run b".into(),
                format!("end {key} Done"),
                // The queue goes out before "done", so the screens drop the active job first.
                "snapshot".into(),
                format!("done {key} Done"),
                "installs Some((\"Test LoRA\", true)) queue_empty=true".into(),
            ]
        );
        assert_eq!(t.job_status(&job), "done");
    }

    #[test]
    fn a_failed_job_tells_the_row_before_the_queue_goes_out() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b"]);
        let host = FakeWorker {
            fail_at: Some("a"),
            ..FakeWorker::new(&t)
        };
        run_next_job(&host);
        let key = format!("lora:{job}:flux");
        let failed = "Failed(\"HTTP 404\")";
        assert_eq!(
            host.log()[3..],
            [
                format!("end {key} {failed}"),
                format!("done {key} {failed}"),
                "snapshot".into(),
                "installs Some((\"Test LoRA\", false)) queue_empty=true".into(),
            ]
        );
        assert_eq!(t.job_status(&job), "error");
    }

    #[test]
    fn a_paused_job_has_not_ended() {
        let t = TestDb::new();
        let job = t.job("queued", &["a", "b"]);
        let host = FakeWorker {
            pause_at: Some("a"),
            ..FakeWorker::new(&t)
        };
        run_next_job(&host);
        assert_eq!(
            host.log()[2..],
            [
                "run a",
                // No end or done hook: a runtime install keeps reading "installing".
                "snapshot",
                "installs None queue_empty=true",
            ]
        );
        assert_eq!(t.job_status(&job), "paused");
    }

    #[test]
    fn nothing_is_taken_while_the_data_folder_moves() {
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        let running = t.job("running", &["a"]);
        let host = FakeWorker {
            gate_held: true,
            ..FakeWorker::new(&t)
        };
        worker_pass(&host);
        assert!(host.log().is_empty(), "no size probes, no job");
        assert_eq!(t.job_status(&job), "queued");

        let host = FakeWorker::new(&t);
        worker_pass(&host);
        let log = host.log();
        assert_eq!(log[0], format!("sizes {running}"));
        assert!(log.contains(&"run a".to_string()));
        assert_eq!(t.job_status(&job), "done");
    }

    #[test]
    fn the_install_notice_waits_until_the_queue_is_empty() {
        let t = TestDb::new();
        t.job("queued", &["a"]);
        t.job("queued", &["a"]);
        let host = FakeWorker::new(&t);
        run_next_job(&host);
        assert!(host
            .log()
            .ends_with(&["installs Some((\"Test LoRA\", true)) queue_empty=false".to_string()]));
        run_next_job(&host);
        assert!(host
            .log()
            .ends_with(&["installs Some((\"Test LoRA\", true)) queue_empty=true".to_string()]));
        run_next_job(&host);
        assert!(host.log().is_empty(), "nothing left to take");
    }

    #[test]
    fn a_crash_in_the_rows_start_hook_still_ends_the_job_for_its_row() {
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        let host = FakeWorker {
            start_panics: true,
            ..FakeWorker::new(&t)
        };
        run_next_job(&host);
        let log = host.log();
        assert!(!log.contains(&"run a".to_string()), "{log:?}");
        assert!(
            log.iter()
                .any(|l| l.starts_with("end ") && l.contains("start hook broke")),
            "the row hears the failure and lets go of what it took: {log:?}"
        );
        assert_eq!(t.job_status(&job), "error");
    }
}
