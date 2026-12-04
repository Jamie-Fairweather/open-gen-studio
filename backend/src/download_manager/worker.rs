use crate::blueprints::BlueprintProgress;
use crate::comfy::{self, RuntimeProgress, RuntimeStage};
use crate::commands::AppState;
use crate::db::{Db, DownloadKind, DownloadStatus, DownloadStepKind, DownloadStepRow};
use crate::download::{JobControl, StepError};
use crate::ipc::{BlueprintsUpdated, InstallStage, LoraProgress, LorasUpdated, UpscaleUpdated};
use crate::prompt_tools;
use crate::providers;
use crate::recipe::RecipeArch;
use crate::relocating;
use crate::upscale::UpscaleProgress;
use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::api::emit_snapshot;
use super::control;
use super::runtime_job;
use super::steps::run_step;
use super::HISTORY_KEEP;

/// The pack id and arch in a LoRA job key (`lora:{id}:{arch}`).
fn parse_lora_job_key(job_key: &str) -> Option<(&str, RecipeArch)> {
    let (id, arch) = job_key.strip_prefix("lora:")?.rsplit_once(':')?;
    Some((id, RecipeArch::parse(arch)?))
}

/// Tell the screens a job finished. The `*://updated` event is what makes them reload a
/// catalog; the `done` progress event only says it is ready.
fn emit_kind_success(app: &AppHandle, kind: DownloadKind, job_key: &str) {
    match kind {
        DownloadKind::Lora => {
            if let Some((id, arch)) = parse_lora_job_key(job_key) {
                let _ = LoraProgress {
                    lora_id: id.into(),
                    arch,
                    stage: InstallStage::Done,
                    message: "Ready".into(),
                }
                .emit(app);
                let _ = LorasUpdated(id.into()).emit(app);
            }
        }
        DownloadKind::Blueprint => {
            if let Some(id) = job_key.strip_prefix("blueprint:") {
                let _ = BlueprintsUpdated(id.into()).emit(app);
            }
        }
        DownloadKind::Upscale => {
            if let Some(id) = job_key.strip_prefix("upscale:") {
                let _ = UpscaleProgress {
                    model_id: id.into(),
                    stage: InstallStage::Done,
                    message: "Ready".into(),
                }
                .emit(app);
                let _ = UpscaleUpdated(id.into()).emit(app);
            }
        }
        DownloadKind::Runtime => {
            let ver = comfy::pinned_version();
            let _ = RuntimeProgress {
                engine: comfy::ENGINE.into(),
                stage: RuntimeStage::Done,
                message: format!("ComfyUI {ver} installed"),
            }
            .emit(app);
        }
        // The job's steps install the node, its deps and the weights directly, so nothing
        // else sends `done` for it (a tool run only checks that the install is there).
        DownloadKind::PromptTools => prompt_tools::emit_install_done(app),
    }
}

/// Tell the screens a job failed, so each card can show its own error.
fn emit_kind_failure(app: &AppHandle, kind: DownloadKind, job_key: &str, err: &str) {
    match kind {
        DownloadKind::Lora => {
            if let Some((id, arch)) = parse_lora_job_key(job_key) {
                let _ = LoraProgress {
                    lora_id: id.into(),
                    arch,
                    stage: InstallStage::Error,
                    message: err.into(),
                }
                .emit(app);
            }
        }
        DownloadKind::Blueprint => {
            if let Some(id) = job_key.strip_prefix("blueprint:") {
                let _ = BlueprintProgress {
                    blueprint_id: id.into(),
                    stage: InstallStage::Error,
                    message: err.into(),
                }
                .emit(app);
            }
        }
        DownloadKind::Upscale => {
            if let Some(id) = job_key.strip_prefix("upscale:") {
                let _ = UpscaleProgress {
                    model_id: id.into(),
                    stage: InstallStage::Error,
                    message: err.into(),
                }
                .emit(app);
            }
        }
        DownloadKind::PromptTools => prompt_tools::emit_install_error(app, err),
        DownloadKind::Runtime => {
            // Closing mid-extract leaves runtimeBusy stuck unless the UI sees this.
            let _ = RuntimeProgress {
                engine: comfy::ENGINE.into(),
                stage: RuntimeStage::Error,
                message: err.into(),
            }
            .emit(app);
        }
    }
}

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
            // A panic outside a step (a step's own panic fails just its job) must not end the
            // thread: every later download would sit queued until the app restarts.
            if panic::catch_unwind(AssertUnwindSafe(|| worker_pass(&app))).is_err() {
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

fn worker_pass(app: &AppHandle) {
    // Keep combined % accurate for jobs that started before sizes were known.
    // Nothing runs while the data folder moves (the library is closed).
    if !relocating::is_held() {
        let state = app.state::<AppState>();
        if let Ok(db) = state.db.lock() {
            if let Ok(running) =
                db.list_download_jobs_by_status(&[DownloadStatus::Running, DownloadStatus::Paused])
            {
                drop(db);
                for job in running {
                    super::steps::seed_http_totals(app, &job.id);
                }
            }
        };
    }
    run_next_job(app);
}

pub(crate) fn run_next_job(app: &AppHandle) {
    let Some(_busy) = BusyGuard::enter() else {
        return;
    };
    let state = app.state::<AppState>();
    let job = {
        let Ok(db) = state.db.lock() else {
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
    if !claim(&state.db, &job.id) {
        // Paused or cancelled between the pick and the claim: that request wins.
        return;
    }
    let _settle = FailIfUnwinding {
        db: &state.db,
        job_id: &job.id,
    };
    emit_snapshot(app);

    let is_runtime = job.kind == DownloadKind::Runtime;
    if is_runtime {
        if let Err(e) = runtime_job::begin(app) {
            log::warn!("runtime install state: {e}");
        }
    }

    let end = drive_job(
        &state.db,
        &job.id,
        &job_control,
        &mut AppSteps {
            app,
            job_id: &job.id,
            control: &job_control,
        },
    );
    match end {
        JobEnd::Done => {
            // Row reads "installed" only now, after the extensions step (not at configure).
            if is_runtime {
                runtime_job::finish(app, runtime_job::Outcome::Done);
            }
            // Snapshot first so the UI clears the active runtime job before "done".
            // Otherwise maybeAutoStartComfy sees active.kind === "runtime" and skips.
            emit_snapshot(app);
            emit_kind_success(app, job.kind, &job.job_key);
        }
        // A paused job has not ended: a runtime install keeps reading "installing".
        JobEnd::Paused => emit_snapshot(app),
        JobEnd::Cancelled => {
            if is_runtime {
                runtime_job::finish(app, runtime_job::Outcome::Cancelled);
            }
            emit_snapshot(app);
        }
        JobEnd::Failed(err) => {
            if is_runtime {
                runtime_job::finish(app, runtime_job::Outcome::Failed(&err));
            }
            emit_kind_failure(app, job.kind, &job.job_key, &err);
            emit_snapshot(app);
        }
    }
}

/// Fails a claimed job that is still `running` when the worker unwinds from a panic outside
/// its steps, so it doesn't read "running" with nobody running it until the next launch.
struct FailIfUnwinding<'a> {
    db: &'a Mutex<Db>,
    job_id: &'a str,
}

impl Drop for FailIfUnwinding<'_> {
    fn drop(&mut self) {
        if !thread::panicking() {
            return;
        }
        let db = lock_db(self.db);
        let running = db
            .get_download_job(self.job_id)
            .ok()
            .flatten()
            .is_some_and(|job| job.status == DownloadStatus::Running);
        if running {
            let _ = db.update_download_job_status(
                self.job_id,
                DownloadStatus::Error,
                Some("The download worker crashed (see the log)"),
            );
        }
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
    use crate::providers::{ProviderKind, TEST_CIVITAI_KEY};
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
                kind: DownloadKind::Lora,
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
    fn lora_job_keys_give_the_pack_and_a_typed_arch() {
        assert_eq!(
            parse_lora_job_key("lora:film-grain:flux"),
            Some(("film-grain", RecipeArch::Flux))
        );
        assert_eq!(
            parse_lora_job_key("lora:a:b:flux"),
            Some(("a:b", RecipeArch::Flux))
        );
        assert_eq!(parse_lora_job_key("lora:x:not-an-arch"), None);
        assert_eq!(parse_lora_job_key("upscale:x"), None);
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

    #[test]
    fn a_panic_outside_the_steps_does_not_leave_the_job_running() {
        let t = TestDb::new();
        let job = t.job("queued", &["a"]);
        assert!(claim(&t.db, &job));
        let caught = panic::catch_unwind(AssertUnwindSafe(|| {
            let _settle = FailIfUnwinding {
                db: &t.db,
                job_id: &job,
            };
            panic!("emit failed");
        }));
        assert!(caught.is_err());
        assert_eq!(t.job_status(&job), "error");

        // Without a panic the guard leaves the row alone.
        let other = t.job("queued", &["a"]);
        assert!(claim(&t.db, &other));
        drop(FailIfUnwinding {
            db: &t.db,
            job_id: &other,
        });
        assert_eq!(t.job_status(&other), "running");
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
        let client = reqwest::blocking::Client::builder()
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
}
