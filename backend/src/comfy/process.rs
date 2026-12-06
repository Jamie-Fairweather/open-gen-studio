use super::launch::{self, LaunchOptions};
use super::os_process::{self, ComfyJob};
use crate::comfy::paths::{ComfyInstance, ProcessState};
use crate::comfy::RuntimeStage;
use crate::commands::AppState;
use crate::db::RuntimeInstall;
use crate::gpu::CudaCards;
use crate::process_cmd;
use serde_json::Value;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// ComfyUI stdout/stderr log, written in the portable root on every spawn.
pub const LOG_FILE_NAME: &str = "oga-comfyui.log";

/// The log of the spawn before the current one. Each spawn moves the old log here instead of
/// wiping it, so a crash log survives the restart that follows.
pub const PREVIOUS_LOG_FILE_NAME: &str = "oga-comfyui.previous.log";

/// PID of the running ComfyUI, in the portable root while it runs. If the app dies in a way
/// the Job Object can't cover, the next launch finds the orphan by it.
const PID_FILE_NAME: &str = "oga-comfyui.pid";

/// Held for a whole start, preflight and spawn. Overlapping starts (the launch auto-start, a
/// Generate, the Creator) queue here and then reuse the child the first one spawned, so the
/// slow preflight runs once.
static START_LOCK: Mutex<()> = Mutex::new(());

/// Error from [`start_unless_stopped`] when a Stop landed before ComfyUI was spawned.
pub const START_STOPPED: &str = "ComfyUI was stopped before it started";

/// Bumped every time a custom node or the Python packages it needs change on disk. Each spawn
/// records the value it started with (`ProcessState::nodes_seen`).
static NODE_CHANGES: AtomicU64 = AtomicU64::new(0);

/// Record that a custom node (or its Python packages) was installed, replaced or patched.
/// ComfyUI loads custom nodes only when it starts, so the running one no longer matches the
/// disk: [`needs_reload`] is true until the next spawn.
pub fn mark_nodes_changed() {
    NODE_CHANGES.fetch_add(1, Ordering::SeqCst);
}

/// True while our ComfyUI is running but custom nodes changed after it was spawned, so it
/// must restart before it can run a graph that uses them.
///
/// # Errors
/// The process lock is poisoned, or the OS can't report the child's state.
pub fn needs_reload(processes: &Mutex<ProcessState>) -> Result<bool, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    Ok(child_alive_locked(&mut guard)? && guard.nodes_seen != NODE_CHANGES.load(Ordering::SeqCst))
}

/// True while a start holds [`START_LOCK`] (its preflight may be installing into the runtime
/// folder). The data-folder move waits for this to clear.
pub fn start_in_progress() -> bool {
    matches!(START_LOCK.try_lock(), Err(TryLockError::WouldBlock))
}

/// How many times ComfyUI has been stopped this session. Read it before handing a start to a
/// background thread, then pass it to [`start_unless_stopped`] and [`stopped_since`].
pub fn stop_count(processes: &Mutex<ProcessState>) -> Result<u64, String> {
    Ok(processes.lock().map_err(|e| e.to_string())?.stops)
}

/// True when ComfyUI was stopped after the caller read `stops_seen` from [`stop_count`].
pub fn stopped_since(processes: &Mutex<ProcessState>, stops_seen: u64) -> bool {
    processes
        .lock()
        .map(|g| g.stops != stops_seen)
        .unwrap_or(true)
}

/// What a ComfyUI start needs from the app: the slow install checks, the saved settings and
/// a way to tell the screens how it goes. The app passes [`AppStart`]; tests pass a fake, so
/// the start runs without a Tauri app.
pub trait StartHost {
    /// Make sure the VC++ runtime the portable Python loads is installed (may ask the user).
    ///
    /// # Errors
    /// The runtime is missing and couldn't be installed.
    fn ensure_vc_runtime(&self, root: &Path) -> Result<(), String>;

    /// Finish the portable Python's setup (pip, the torch constraints) for installs that
    /// never got that far.
    ///
    /// # Errors
    /// The setup failed; the message says what to do.
    fn prepare_python(&self, root: &Path) -> Result<(), String>;

    /// The shared models folder ComfyUI is pointed at.
    ///
    /// # Errors
    /// The data folder can't be resolved.
    fn models_dir(&self) -> Result<PathBuf, String>;

    /// Check that `import torch` works (once per install, again after a failed start).
    ///
    /// # Errors
    /// PyTorch won't import; the message says what to do for this GPU vendor.
    fn ensure_torch(&self, root: &Path) -> Result<(), String>;

    /// The launch options saved in Settings.
    ///
    /// # Errors
    /// The settings can't be read.
    fn launch_options(&self) -> Result<LaunchOptions, String>;

    /// The NVIDIA cards this launch's GPU detection found (waits for it). Only asked for an
    /// NVIDIA build.
    fn cuda_cards(&self) -> CudaCards;

    /// Tell the screens where the start is.
    fn progress(&self, stage: RuntimeStage, message: &str);
}

/// The real [`StartHost`]: the app's installers, library and events.
pub struct AppStart<'a> {
    app: &'a AppHandle,
}

impl<'a> AppStart<'a> {
    /// Start ComfyUI for `app`.
    pub fn new(app: &'a AppHandle) -> Self {
        Self { app }
    }
}

impl StartHost for AppStart<'_> {
    fn ensure_vc_runtime(&self, root: &Path) -> Result<(), String> {
        super::vc_redist::ensure_vc_runtime(self.app, root)
    }

    fn prepare_python(&self, root: &Path) -> Result<(), String> {
        super::python_setup::prepare_portable_python(self.app, root)
    }

    fn models_dir(&self) -> Result<PathBuf, String> {
        super::paths::models_dir(self.app)
    }

    fn ensure_torch(&self, root: &Path) -> Result<(), String> {
        super::torch_probe::ensure_torch_imports_once(self.app, root)
    }

    fn launch_options(&self) -> Result<LaunchOptions, String> {
        let state = self.app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        LaunchOptions::load(&db)
    }

    fn cuda_cards(&self) -> CudaCards {
        crate::gpu::detected_cuda_cards()
    }

    fn progress(&self, stage: RuntimeStage, message: &str) {
        super::paths::emit_progress(self.app, stage, message);
    }
}

/// [`start`] that gives up with [`START_STOPPED`] when ComfyUI was stopped after the caller
/// read `stops_seen`, so a Stop pressed while the preflight runs is not undone by the spawn.
/// Returns the start token for this process: pass it to [`is_current_start`] /
/// [`stop_if_current`]. [`wait_until_healthy`] then returns the port to talk to.
///
/// Slow: the preflight can install VC++ and Python deps and probes `import torch` (once per
/// install), so never call this from a command on the main thread. Callers outside this module
/// go through `comfy::supervisor`, which also keeps the runtime row in step.
pub fn start_unless_stopped(
    host: &dyn StartHost,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    stops_seen: u64,
) -> Result<u64, String> {
    start_serialized(
        processes,
        stops_seen,
        || preflight(host, processes, runtime),
        |prepared, guard| spawn_locked(host, guard, prepared),
    )
}

/// True while our ComfyUI is running with other launch options than `saved`, so it must
/// restart before they apply.
///
/// # Errors
/// The process lock is poisoned, or the OS can't report the child's state.
pub fn launch_options_changed(
    processes: &Mutex<ProcessState>,
    saved: &LaunchOptions,
) -> Result<bool, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    Ok(child_alive_locked(&mut guard)? && guard.launch != *saved)
}

/// The launch options our running ComfyUI started with; `None` while it isn't running.
///
/// # Errors
/// The process lock is poisoned, or the OS can't report the child's state.
pub fn running_launch_options(
    processes: &Mutex<ProcessState>,
) -> Result<Option<LaunchOptions>, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    Ok(child_alive_locked(&mut guard)?.then(|| guard.launch.clone()))
}

/// What the preflight hands the spawn.
struct Prepared {
    /// Portable root to run from.
    root: PathBuf,
    /// The saved launch options this start uses.
    launch: LaunchOptions,
    /// The NVIDIA cards `--cuda-device` may name (see [`LaunchOptions::args`]).
    cuda_cards: CudaCards,
}

/// The start sequence, with the slow parts injected (tests use fakes): under [`START_LOCK`],
/// reuse a live child first, then run `preflight` with the process lock free (so Stop and status
/// checks never wait on it), then `spawn` unless a stop happened meanwhile.
///
/// Refused while a data-folder move holds the relocating gate, both before the preflight and
/// again right before the spawn, so a start already in its preflight can't launch ComfyUI from
/// the folder being moved.
fn start_serialized<R>(
    processes: &Mutex<ProcessState>,
    stops_seen: u64,
    preflight: impl FnOnce() -> Result<R, String>,
    spawn: impl FnOnce(R, &mut ProcessState) -> Result<(), String>,
) -> Result<u64, String> {
    let _start = lock_start()?;
    crate::relocating::ensure_not_relocating()?;
    {
        let mut guard = processes.lock().map_err(|e| e.to_string())?;
        // Already spawned (e.g. app auto-start) — callers wait for health.
        if child_alive_locked(&mut guard)? {
            return Ok(guard.start_token);
        }
        if guard.stops != stops_seen {
            return Err(START_STOPPED.into());
        }
    }

    let prepared = preflight()?;

    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    if guard.stops != stops_seen {
        return Err(START_STOPPED.into());
    }
    crate::relocating::ensure_not_relocating()?;
    // Read before the spawn: a node that lands while ComfyUI imports still counts as new.
    let nodes_seen = NODE_CHANGES.load(Ordering::SeqCst);
    // A new process starts with an empty card, whatever the last one had loaded.
    crate::gpu_jobs::vram::forget();
    spawn(prepared, &mut guard)?;
    guard.nodes_seen = nodes_seen;
    guard.start_token = guard.start_token.wrapping_add(1);
    Ok(guard.start_token)
}

/// Take [`START_LOCK`], waiting while another start runs its preflight. The wait checks this
/// thread's job control ([`crate::download::checkpoint`]), so a paused or cancelled GPU job
/// stops waiting instead of sitting behind someone else's slow start.
fn lock_start() -> Result<MutexGuard<'static, ()>, String> {
    loop {
        match START_LOCK.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => {
                crate::download::checkpoint()?;
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

/// Checks and repairs before a spawn. Returns the portable root to run from and the saved
/// launch options.
///
/// Stops between its slow steps when this thread's job control asks (a paused or cancelled
/// GPU job, or a data-folder move); pip and git inside the steps stop on it too.
fn preflight(
    host: &dyn StartHost,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
) -> Result<Prepared, String> {
    let stored_root = PathBuf::from(&runtime.install_path);
    if !stored_root.join("ComfyUI").join("main.py").is_file() {
        return Err("ComfyUI portable install is incomplete".into());
    }
    // Real tree behind any install-time junction (short path on deep data roots).
    let root = super::paths::process_portable_root(&stored_root);
    // A ComfyUI left over from a session the Job Object couldn't cover still holds VRAM, the
    // log and the DLLs below.
    kill_orphan(processes, &root);
    super::paths::portable_python_exe(&root)?;
    super::paths::unblock_embedded_python(&root);
    crate::download::checkpoint()?;
    host.ensure_vc_runtime(&root)?;

    // Installs whose runtime job never got this far: pip and the torch constraints.
    crate::download::checkpoint()?;
    host.prepare_python(&root)?;
    // Keep shared model paths current (e.g. text_encoders for the Prompt Tools models).
    super::paths::write_extra_model_paths(&root, &host.models_dir()?)?;

    // Fail before spawn with an actionable message (WinError 126 / missing CUDA). Seconds
    // long, so it runs again only when torch changed or a start failed.
    crate::download::checkpoint()?;
    host.ensure_torch(&root)?;

    let launch = host.launch_options()?;
    let nvidia_build = super::paths::installed_portable_kind(&root).is_some_and(|k| k.is_nvidia());
    let cuda_cards = if nvidia_build {
        host.cuda_cards()
    } else {
        CudaCards::default()
    };
    Ok(Prepared {
        root,
        launch,
        cuda_cards,
    })
}

/// Spawn ComfyUI from the prepared root on a free port and track it in `guard` (the caller
/// holds the process lock).
fn spawn_locked(
    host: &dyn StartHost,
    guard: &mut ProcessState,
    prepared: Prepared,
) -> Result<(), String> {
    let root = prepared.root.as_path();
    let python = super::paths::portable_python_exe(root)?;

    host.progress(RuntimeStage::Start, "Starting runtime…");

    let port = pick_free_port()?;
    // Absolute path to the input folder we already write photos to. Passing it pins ComfyUI to
    // that folder and puts our install path in the argv `/system_stats` reports back.
    let input_dir = crate::app_paths::path_visible_outside_msix(root)
        .join("ComfyUI")
        .join("input");
    fs::create_dir_all(&input_dir)
        .map_err(|e| format!("failed to create {}: {e}", input_dir.display()))?;
    let input_dir = input_dir
        .to_str()
        .ok_or("invalid ComfyUI input path")?
        .to_string();

    let log_path = start_new_log(root);
    let log = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&log_path)
        .map_err(|e| format!("failed to open ComfyUI log {}: {e}", log_path.display()))?;
    let log_err = log
        .try_clone()
        .map_err(|e| format!("failed to clone ComfyUI log handle: {e}"))?;

    // Below Normal so the studio WebView keeps getting scheduled while Comfy saturates the GPU.
    let mut cmd = process_cmd::new_below_normal(&python);
    // Outside Windows its process group is what `ComfyJob` ends on Stop.
    process_cmd::own_process_group(&mut cmd);
    let embed = python
        .parent()
        .ok_or_else(|| "invalid python_embeded path".to_string())?;
    // Relative main.py + cwd = portable root matches official run_nvidia_gpu.bat.
    let main_rel = PathBuf::from("ComfyUI").join("main.py");
    let main_rel_s = main_rel.to_str().ok_or("invalid main.py path")?;
    let port_s = port.to_string();
    super::paths::apply_portable_path_env(&mut cmd, root);
    // Newer flags go only to a ComfyUI that knows them (an old install runs until updated).
    let comfy_version = launch::installed_version(root);
    if comfy_version.is_none() {
        log::warn!("could not read the ComfyUI version; starting it without the newer flags");
    }
    // Settings' Low-VRAM / GPU / metadata choices.
    let launch_args = prepared.launch.args(&prepared.cuda_cards);
    if launch_args.iter().any(|a| a == launch::CUDA_DEVICE_ARG) {
        // `--cuda-device` names the card by its place in PCI bus order (`cuda_index`).
        cmd.env("CUDA_DEVICE_ORDER", "PCI_BUS_ID");
    }
    let child = cmd
        .args([
            "-s",
            main_rel_s,
            "--listen",
            "127.0.0.1",
            "--port",
            &port_s,
            "--input-directory",
            &input_dir,
        ])
        .args(launch::fixed_args(comfy_version))
        .args(&launch_args)
        .current_dir(root)
        .env("PYTHONNOUSERSITE", "1")
        .env("PYTHONHOME", embed)
        // The log is UTF-8 on every system code page, so the error tail we show reads right.
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err))
        .spawn()
        .map_err(|e| format!("failed to spawn ComfyUI: {e}"))?;

    // Before ComfyUI starts any workers, so they land in the job too.
    let job = match ComfyJob::adopt(&child) {
        Ok(job) => Some(job),
        Err(e) => {
            log::warn!("ComfyUI runs without a job object (it may outlive a crash): {e}");
            None
        }
    };
    if let Err(e) = fs::write(root.join(PID_FILE_NAME), child.id().to_string()) {
        log::warn!("could not record the ComfyUI PID: {e}");
    }

    guard.child = Some(child);
    guard.job = job;
    guard.instance = Some(ComfyInstance { port, input_dir });
    guard.root = Some(root.to_path_buf());
    guard.last_exit = None;
    guard.launch = prepared.launch;
    Ok(())
}

/// Move the last spawn's log aside (keeping one previous log) and return the path for the new
/// one.
fn start_new_log(root: &Path) -> PathBuf {
    let log_path = root.join(LOG_FILE_NAME);
    if log_path.is_file() {
        if let Err(e) = fs::rename(&log_path, root.join(PREVIOUS_LOG_FILE_NAME)) {
            log::warn!("could not keep the previous ComfyUI log: {e}");
        }
    }
    log_path
}

/// A local port nothing is listening on right now, picked by the OS. Each launch gets its own,
/// so a ComfyUI the user left open on 8188 (or the other build of this app) can't clash.
fn pick_free_port() -> Result<u16, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("failed to find a free port for ComfyUI: {e}"))?;
    Ok(listener
        .local_addr()
        .map_err(|e| format!("failed to find a free port for ComfyUI: {e}"))?
        .port())
}

/// True when a failed start's error (with its log tail) says ComfyUI couldn't bind its port:
/// something else took the free port between our pick and ComfyUI's bind.
pub fn looks_like_port_taken(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("10048")
        || lower.contains("address already in use")
        || lower.contains("only one usage of each socket address")
        || lower.contains("error while attempting to bind")
}

/// Make the next start probe `import torch` again: after a failed start, torch may be why.
pub fn forget_torch_probe(processes: &Mutex<ProcessState>) {
    if let Some(root) = processes.lock().ok().and_then(|g| g.root.clone()) {
        super::torch_probe::forget_probe(&root);
    }
}

/// Kill the tracked ComfyUI process. Also invalidates the current start token, so a health
/// thread still waiting on that start can't report it.
pub fn stop(processes: &Mutex<ProcessState>) -> Result<(), String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    stop_locked(&mut guard);
    Ok(())
}

/// Stop only if `token` is still the current start. Returns `false` (and does nothing) for a
/// stale token, so an old health thread can't kill a newer process.
pub fn stop_if_current(processes: &Mutex<ProcessState>, token: u64) -> Result<bool, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    if guard.start_token != token {
        return Ok(false);
    }
    stop_locked(&mut guard);
    Ok(true)
}

/// ComfyUI's stdout/stderr log for the last spawn this session (kept after a crash or stop).
pub fn last_log_path(processes: &Mutex<ProcessState>) -> Option<PathBuf> {
    processes
        .lock()
        .ok()
        .and_then(|g| g.root.as_ref().map(|r| r.join(LOG_FILE_NAME)))
}

/// True while `token` (from [`start_unless_stopped`]) is still the latest start and nothing
/// stopped it since.
pub fn is_current_start(processes: &Mutex<ProcessState>, token: u64) -> bool {
    processes
        .lock()
        .map(|g| g.start_token == token)
        .unwrap_or(false)
}

fn stop_locked(guard: &mut ProcessState) {
    guard.start_token = guard.start_token.wrapping_add(1);
    guard.stops = guard.stops.wrapping_add(1);
    let job = guard.job.take();
    if let Some(mut child) = guard.child.take() {
        match job {
            // The job holds every worker ComfyUI started. Closed before the child is reaped:
            // outside Windows that closes its process group while the group id is still ours.
            Some(job) => {
                job.terminate();
                drop(job);
            }
            // Comfy spawns worker children - kill the whole tree.
            None => process_cmd::kill_tree(&mut child),
        }
        let _ = child.wait();
    }
    forget_pid_file(guard);
    guard.instance = None;
    // Ended on purpose: not a crash to report.
    guard.last_exit = None;
}

/// The child is gone: drop its PID file.
fn forget_pid_file(guard: &ProcessState) {
    if let Some(root) = &guard.root {
        let _ = fs::remove_file(root.join(PID_FILE_NAME));
    }
}

/// Kill a ComfyUI left running from an earlier session (found by the PID file under `root`),
/// unless it is the child we track now. The PID only counts while that process still runs
/// from under `root`, so a reused PID is never killed.
pub fn kill_orphan(processes: &Mutex<ProcessState>, root: &Path) {
    // Held while killing: a spawn (which writes a new PID file) can't slip in between.
    let Ok(guard) = processes.lock() else {
        return;
    };
    let ours = guard.child.as_ref().map(std::process::Child::id);
    kill_recorded_pid(root, ours);
}

fn kill_recorded_pid(root: &Path, ours: Option<u32>) {
    let pid_file = root.join(PID_FILE_NAME);
    let Some(pid) = fs::read_to_string(&pid_file)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
    else {
        return;
    };
    if Some(pid) == ours {
        return;
    }
    let spellings = os_process::root_spellings(root);
    let still_ours = os_process::process_image_path(pid)
        .is_some_and(|exe| spellings.iter().any(|r| os_process::path_is_under(&exe, r)));
    if still_ours {
        log::warn!("stopping ComfyUI left over from an earlier session (PID {pid})");
        process_cmd::kill_pid_tree(pid);
    }
    let _ = fs::remove_file(&pid_file);
}

/// Kill orphaned `python.exe` processes whose executable lives under `root`
/// (e.g. after a crash, or when AppState lost the child handle). Needed so
/// Settings → Reinstall can delete the portable tree on Windows.
///
/// `root` may be a junction or a canonical `\\?\C:\…` path; both it and the real
/// `C:\…` folder behind it are matched (normalised), since that is what Windows reports.
pub fn kill_portable_python(root: &Path) {
    let pids = os_process::python_pids_under(&os_process::root_spellings(root));
    for pid in &pids {
        process_cmd::kill_pid_tree(*pid);
    }
    if !pids.is_empty() {
        // Give Windows a moment to release the killed processes' file handles.
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Port of the ComfyUI we spawned while its process is alive, without asking the server.
/// For fire-and-forget calls such as `/interrupt`; `None` means none of ours is running, so
/// there is nothing to send (and no other ComfyUI gets the request).
pub fn live_port(processes: &Mutex<ProcessState>) -> Result<Option<u16>, String> {
    Ok(live_instance(processes)?.map(|i| i.port))
}

/// Port of our ComfyUI when its process is alive **and** the server on that port identifies as
/// ours. `None` means callers must start it (or wait for it) before sending work.
///
/// Probes `/system_stats` for up to 3 s, without holding the process lock.
pub fn healthy_port(processes: &Mutex<ProcessState>) -> Result<Option<u16>, String> {
    let Some(instance) = live_instance(processes)? else {
        return Ok(None);
    };
    Ok(serves_instance(&instance).then_some(instance.port))
}

/// The tracked instance, only while its process is still running. Checked before any HTTP
/// probe: a server answering on the port says nothing when our child is gone.
fn live_instance(processes: &Mutex<ProcessState>) -> Result<Option<ComfyInstance>, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    if !child_alive_locked(&mut guard)? {
        return Ok(None);
    }
    Ok(guard.instance.clone())
}

/// True when the server on `instance.port` answers `/system_stats` as the ComfyUI we started.
fn serves_instance(instance: &ComfyInstance) -> bool {
    let url = format!("http://127.0.0.1:{}/system_stats", instance.port);
    let Ok(client) = crate::http_client::blocking_builder()
        .timeout(Duration::from_secs(3))
        .build()
    else {
        return false;
    };
    let Ok(res) = client.get(&url).send() else {
        return false;
    };
    if !res.status().is_success() {
        return false;
    }
    res.json::<Value>()
        .map(|stats| reports_instance(&stats, instance))
        .unwrap_or(false)
}

/// True when a `/system_stats` body echoes the command line we started `instance` with: our
/// port and our install's input folder. Any other ComfyUI (the user's own, another app's) fails.
fn reports_instance(stats: &Value, instance: &ComfyInstance) -> bool {
    let Some(argv) = stats.pointer("/system/argv").and_then(Value::as_array) else {
        return false;
    };
    let argv: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
    let flag_value = |flag: &str| {
        argv.windows(2)
            .find(|pair| pair[0] == flag)
            .map(|pair| pair[1])
    };
    flag_value("--port") == Some(instance.port.to_string().as_str())
        && flag_value("--input-directory") == Some(instance.input_dir.as_str())
}

fn log_tail_hint(processes: &Mutex<ProcessState>) -> String {
    let Some(path) = last_log_path(processes).filter(|p| p.is_file()) else {
        return String::new();
    };
    match read_log_tail(&path, 2500) {
        Ok(tail) if !tail.trim().is_empty() => {
            format!("\n\nLog ({}):\n{}", path.display(), tail.trim())
        }
        _ => format!("\n\nSee log: {}", path.display()),
    }
}

/// The last `max_bytes` of a log, decoded lossily: one stray byte (a non-UTF-8 code page, or a
/// cut through a character) must not throw away the error tail.
fn read_log_tail(path: &Path, max_bytes: u64) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len > max_bytes {
        file.seek(SeekFrom::End(-(max_bytes as i64)))
            .map_err(|e| e.to_string())?;
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let mut buf = String::from_utf8_lossy(&bytes).into_owned();
    // Drop a partial first line when we seeked mid-file.
    if len > max_bytes {
        if let Some(i) = buf.find('\n') {
            buf = buf[i + 1..].to_string();
        }
    }
    Ok(buf)
}

/// Error from [`wait_until_healthy`] when `stop_requested` said to give up.
pub const HEALTH_WAIT_STOPPED: &str = "stopped while waiting for ComfyUI to start";

/// Poll until the ComfyUI we spawned is alive and answering as ours, then return its port.
/// Fails fast if the process exits; a different server on the port never counts.
///
/// Cold start with custom nodes + CUDA can take a couple of minutes on VMs, so the wait gives
/// up with [`HEALTH_WAIT_STOPPED`] as soon as `stop_requested` returns true (a paused or
/// cancelled job). ComfyUI itself keeps starting; the next job reuses it.
pub fn wait_until_healthy(
    processes: &Mutex<ProcessState>,
    attempts: u32,
    stop_requested: impl Fn() -> bool,
) -> Result<u16, String> {
    let mut port = None;
    for i in 0..attempts {
        if stop_requested() {
            return Err(HEALTH_WAIT_STOPPED.into());
        }
        // Alive first: a server on the port means nothing once our child has exited.
        let Some(instance) = live_instance(processes)? else {
            let on_port = port.map(|p| format!(" on port {p}")).unwrap_or_default();
            return Err(format!(
                "ComfyUI exited before becoming healthy{on_port}.{}",
                log_tail_hint(processes)
            ));
        };
        port = Some(instance.port);
        if serves_instance(&instance) {
            return Ok(instance.port);
        }
        if i + 1 < attempts && sleep_unless_stopped(Duration::from_secs(2), &stop_requested) {
            return Err(HEALTH_WAIT_STOPPED.into());
        }
    }
    let on_port = port.map(|p| format!(" on port {p}")).unwrap_or_default();
    Err(format!(
        "ComfyUI did not become healthy{on_port} in time.{}",
        log_tail_hint(processes)
    ))
}

/// Sleep for `total` in short steps. Returns true (early) once `stop_requested` says so.
fn sleep_unless_stopped(total: Duration, stop_requested: &impl Fn() -> bool) -> bool {
    const STEP: Duration = Duration::from_millis(100);
    let started = std::time::Instant::now();
    while started.elapsed() < total {
        if stop_requested() {
            return true;
        }
        std::thread::sleep(STEP.min(total.saturating_sub(started.elapsed())));
    }
    stop_requested()
}

/// True while the ComfyUI child we spawned is still running. Forgets an exited child.
///
/// # Errors
/// The process lock is poisoned, or the OS can't report the child's state.
pub fn is_process_alive(processes: &Mutex<ProcessState>) -> Result<bool, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    child_alive_locked(&mut guard)
}

fn child_alive_locked(guard: &mut ProcessState) -> Result<bool, String> {
    let Some(child) = guard.child.as_mut() else {
        return Ok(false);
    };
    match child.try_wait() {
        Ok(None) => Ok(true),
        Ok(Some(status)) => {
            guard.child = None;
            guard.instance = None;
            guard.last_exit = Some(status);
            // Closing the job ends any worker the dead process left behind.
            guard.job = None;
            forget_pid_file(guard);
            // Keep `root` so error messages can include the crash log.
            Ok(false)
        }
        Err(e) => Err(e.to_string()),
    }
}

/// What a watcher following one start sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    /// The process is still running.
    Running,
    /// Stopped or replaced on purpose (a Stop, a restart): nothing to report.
    Replaced,
    /// It ended on its own. [`exited_message`] says how.
    Exited,
}

/// Claim the watch for start `token`. `false` when it is no longer the current start or
/// another watcher already follows it.
pub fn claim_watch(processes: &Mutex<ProcessState>, token: u64) -> bool {
    let Ok(mut guard) = processes.lock() else {
        return false;
    };
    if guard.start_token != token || guard.watched_token == Some(token) {
        return false;
    }
    guard.watched_token = Some(token);
    true
}

/// Check on start `token` for its watcher.
///
/// # Errors
/// The process lock is poisoned, or the OS can't report the child's state.
pub fn watch(processes: &Mutex<ProcessState>, token: u64) -> Result<Watch, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    // Stop and every spawn bump the token; an exit on its own leaves it.
    if guard.start_token != token {
        return Ok(Watch::Replaced);
    }
    Ok(if child_alive_locked(&mut guard)? {
        Watch::Running
    } else {
        Watch::Exited
    })
}

/// [`exited_message`] when our ComfyUI has ended on its own since it was spawned; `None` while
/// it runs, or when a Stop ended it.
pub fn crash_message(processes: &Mutex<ProcessState>) -> Option<String> {
    let crashed = {
        let mut guard = processes.lock().ok()?;
        !child_alive_locked(&mut guard).ok()? && guard.last_exit.is_some()
    };
    crashed.then(|| exited_message(processes))
}

/// "ComfyUI stopped unexpectedly", with its exit code and the end of its log.
pub fn exited_message(processes: &Mutex<ProcessState>) -> String {
    let status = processes.lock().ok().and_then(|g| g.last_exit);
    format!(
        "ComfyUI stopped unexpectedly{}.{}",
        describe_exit(status),
        log_tail_hint(processes)
    )
}

/// ` (exit code …)` for a known exit status. Windows crash codes read best in hex
/// (`0xC0000005` is an access violation).
fn describe_exit(status: Option<ExitStatus>) -> String {
    match status.and_then(|s| s.code()) {
        Some(code) if code < 0 => format!(" (exit code 0x{:08X})", code as u32),
        Some(code) => format!(" (exit code {code})"),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_health_thread_cannot_stop_a_newer_start() {
        let processes = Mutex::new(ProcessState::default());
        // Start A, then the user stops and starts again (B).
        let token_a = {
            let mut g = processes.lock().unwrap();
            g.start_token += 1;
            g.start_token
        };
        stop(&processes).unwrap();
        let token_b = {
            let mut g = processes.lock().unwrap();
            g.start_token += 1;
            g.start_token
        };
        assert!(!is_current_start(&processes, token_a));
        assert!(is_current_start(&processes, token_b));
        // A's health thread times out: it must leave B alone.
        assert!(!stop_if_current(&processes, token_a).unwrap());
        assert!(is_current_start(&processes, token_b));
        // B's own thread may still stop B.
        assert!(stop_if_current(&processes, token_b).unwrap());
        assert!(!is_current_start(&processes, token_b));
    }

    /// A child that stays alive until killed (it waits on a stdin nobody writes to).
    fn long_running_child() -> std::process::Child {
        #[cfg(windows)]
        let mut cmd = process_cmd::new("cmd");
        #[cfg(not(windows))]
        let mut cmd = process_cmd::new("cat");
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn test child")
    }

    #[test]
    fn overlapping_starts_run_the_preflight_once() {
        use std::sync::atomic::{AtomicU32, Ordering};
        use std::sync::Arc;

        let processes = Arc::new(Mutex::new(ProcessState::default()));
        let preflights = Arc::new(AtomicU32::new(0));
        let spawns = Arc::new(AtomicU32::new(0));
        let run_start = {
            let processes = processes.clone();
            let preflights = preflights.clone();
            let spawns = spawns.clone();
            move || {
                start_serialized(
                    &processes,
                    0,
                    || {
                        preflights.fetch_add(1, Ordering::SeqCst);
                        // Slow preflight: the second start arrives while this one still runs.
                        std::thread::sleep(Duration::from_millis(200));
                        Ok(())
                    },
                    |(), guard| {
                        spawns.fetch_add(1, Ordering::SeqCst);
                        guard.child = Some(long_running_child());
                        Ok(())
                    },
                )
            }
        };

        let first = std::thread::spawn(run_start.clone());
        std::thread::sleep(Duration::from_millis(50));
        let second = std::thread::spawn(run_start);
        let token_a = first.join().unwrap().unwrap();
        let token_b = second.join().unwrap().unwrap();

        assert_eq!(preflights.load(Ordering::SeqCst), 1);
        assert_eq!(spawns.load(Ordering::SeqCst), 1);
        assert_eq!(token_a, token_b, "the second start reuses the first child");
        stop(&processes).unwrap();
    }

    #[test]
    fn a_node_installed_after_the_spawn_needs_a_reload() {
        let processes = Mutex::new(ProcessState::default());
        let spawn = |(), guard: &mut ProcessState| {
            guard.child = Some(long_running_child());
            Ok(())
        };
        start_serialized(&processes, 0, || Ok(()), spawn).unwrap();
        assert!(
            !needs_reload(&processes).unwrap(),
            "a fresh spawn loads every node"
        );

        mark_nodes_changed();
        assert!(needs_reload(&processes).unwrap());

        // Nothing to reload once it is down; the next spawn loads the new node.
        stop(&processes).unwrap();
        assert!(!needs_reload(&processes).unwrap());
        let stops_seen = stop_count(&processes).unwrap();
        start_serialized(&processes, stops_seen, || Ok(()), spawn).unwrap();
        assert!(!needs_reload(&processes).unwrap());
        stop(&processes).unwrap();
    }

    #[test]
    fn a_new_comfyui_forgets_what_the_card_held() {
        use crate::gpu_jobs::vram::{self, Loaded, ModelKind};
        let _serial = vram::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        vram::global().make_room(ModelKind::Chat, || Ok(()));

        let processes = Mutex::new(ProcessState::default());
        start_serialized(
            &processes,
            0,
            || Ok(()),
            |(), guard| {
                guard.child = Some(long_running_child());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(
            vram::global().loaded(),
            Loaded::Unknown,
            "a start or restart means the next job frees first"
        );
        stop(&processes).unwrap();
    }

    #[test]
    fn running_child_skips_the_preflight() {
        let processes = Mutex::new(ProcessState::default());
        {
            let mut g = processes.lock().unwrap();
            g.child = Some(long_running_child());
            g.start_token = 7;
        }
        let token = start_serialized(
            &processes,
            0,
            || -> Result<(), String> { panic!("preflight must not run when ComfyUI is up") },
            |(), _| panic!("must not spawn a second ComfyUI"),
        )
        .unwrap();
        assert_eq!(token, 7);
        stop(&processes).unwrap();
    }

    #[test]
    fn stop_during_preflight_cancels_the_spawn() {
        let processes = Mutex::new(ProcessState::default());
        let stops_seen = stop_count(&processes).unwrap();
        let result = start_serialized(
            &processes,
            stops_seen,
            || {
                // The user presses Stop while the torch probe runs.
                stop(&processes)?;
                Ok(())
            },
            |(), _| panic!("a stopped start must not spawn ComfyUI"),
        );
        assert_eq!(result, Err(START_STOPPED.to_string()));
        assert!(stopped_since(&processes, stops_seen));
    }

    #[test]
    fn stop_before_the_start_runs_skips_the_preflight() {
        let processes = Mutex::new(ProcessState::default());
        let stops_seen = stop_count(&processes).unwrap();
        stop(&processes).unwrap();
        let result = start_serialized(
            &processes,
            stops_seen,
            || -> Result<(), String> { panic!("preflight must not run after a Stop") },
            |(), _| panic!("must not spawn after a Stop"),
        );
        assert_eq!(result, Err(START_STOPPED.to_string()));
    }

    #[test]
    fn stop_invalidates_pending_start() {
        let processes = Mutex::new(ProcessState::default());
        let token = processes.lock().unwrap().start_token;
        stop(&processes).unwrap();
        assert!(!is_current_start(&processes, token));
    }

    /// Process state as if start `token` had spawned `child` from `root`.
    fn spawned(child: std::process::Child, root: Option<PathBuf>) -> (Mutex<ProcessState>, u64) {
        let processes = Mutex::new(ProcessState::default());
        let token = {
            let mut g = processes.lock().unwrap();
            g.child = Some(child);
            g.root = root;
            g.start_token += 1;
            g.start_token
        };
        (processes, token)
    }

    /// A fresh folder under the temp dir, spelled the long way (`C:\Users\runneradmin\…`).
    /// `TEMP` can be an 8.3 short path (`C:\Users\RUNNER~1\…` on GitHub's Windows runners),
    /// and Windows reports a process's executable the way it was started. The app starts
    /// ComfyUI from its long install path, so the stand-in processes here must be too.
    fn tmp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "ogs-comfy-proc-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&root).unwrap();
        crate::app_paths::path_visible_outside_msix(&root)
    }

    #[test]
    fn the_watcher_sees_a_crash_but_not_a_stop() {
        let (processes, token) = spawned(long_running_child(), None);
        assert!(claim_watch(&processes, token));
        assert!(
            !claim_watch(&processes, token),
            "a second start sharing the spawn doesn't watch it again"
        );
        assert_eq!(watch(&processes, token).unwrap(), Watch::Running);

        // ComfyUI dies on its own (out of memory, say).
        {
            let mut g = processes.lock().unwrap();
            let child = g.child.as_mut().unwrap();
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert_eq!(watch(&processes, token).unwrap(), Watch::Exited);
        let message = crash_message(&processes).expect("an exit on its own is a crash");
        assert!(
            message.starts_with("ComfyUI stopped unexpectedly"),
            "{message}"
        );
        // A Unix kill is a signal, not an exit code.
        #[cfg(windows)]
        assert!(message.contains("exit code"), "{message}");
        assert!(!is_process_alive(&processes).unwrap());

        // The user's Stop is not a crash.
        let (processes, token) = spawned(long_running_child(), None);
        assert!(claim_watch(&processes, token));
        assert_eq!(crash_message(&processes), None, "still running");
        stop(&processes).unwrap();
        assert_eq!(watch(&processes, token).unwrap(), Watch::Replaced);
        assert!(!claim_watch(&processes, token), "stale start");
        assert_eq!(crash_message(&processes), None, "a Stop is not a crash");
    }

    #[test]
    fn exit_codes_read_like_windows_reports_them() {
        assert_eq!(describe_exit(None), "");
        #[cfg(windows)]
        {
            use std::os::windows::process::ExitStatusExt;
            assert_eq!(
                describe_exit(Some(ExitStatus::from_raw(1))),
                " (exit code 1)"
            );
            assert_eq!(
                describe_exit(Some(ExitStatus::from_raw(0xC000_0005))),
                " (exit code 0xC0000005)"
            );
        }
    }

    #[test]
    fn a_crash_message_carries_the_log_tail() {
        let root = tmp_root("crash-log");
        fs::write(
            root.join(LOG_FILE_NAME),
            "loading model\ntorch.OutOfMemoryError: CUDA out of memory\n",
        )
        .unwrap();
        let (processes, _) = spawned(long_running_child(), Some(root.clone()));
        {
            let mut g = processes.lock().unwrap();
            let child = g.child.as_mut().unwrap();
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert!(!is_process_alive(&processes).unwrap());
        let message = exited_message(&processes);
        assert!(message.contains("CUDA out of memory"), "{message}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_new_spawn_keeps_the_previous_log() {
        let root = tmp_root("rotate");
        fs::write(root.join(LOG_FILE_NAME), "Traceback: the crash\n").unwrap();
        let log = start_new_log(&root);
        assert_eq!(log, root.join(LOG_FILE_NAME));
        assert!(!log.exists(), "the new spawn starts a fresh log");
        assert_eq!(
            fs::read_to_string(root.join(PREVIOUS_LOG_FILE_NAME)).unwrap(),
            "Traceback: the crash\n"
        );
        // Only one previous log is kept.
        fs::write(&log, "second run\n").unwrap();
        start_new_log(&root);
        assert_eq!(
            fs::read_to_string(root.join(PREVIOUS_LOG_FILE_NAME)).unwrap(),
            "second run\n"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_log_in_another_code_page_still_shows_its_tail() {
        let root = tmp_root("lossy");
        let path = root.join(LOG_FILE_NAME);
        // cp1252 bytes ("ä", "–"): not valid UTF-8.
        let bytes = b"start\nFehler: Datei \xe4 nicht gefunden \x96\nRuntimeError: boom\n";
        fs::write(&path, bytes).unwrap();
        let tail = read_log_tail(&path, 2500).unwrap();
        assert!(tail.contains("RuntimeError: boom"), "{tail}");
        // Seeking into the middle still yields the last whole lines.
        let tail = read_log_tail(&path, 30).unwrap();
        assert!(tail.contains("RuntimeError: boom"), "{tail}");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_bind_failure_counts_as_a_taken_port() {
        assert!(looks_like_port_taken(
            "ComfyUI exited before becoming healthy on port 50123.\n\nLog:\nOSError: [Errno 10048] \
             error while attempting to bind on address ('127.0.0.1', 50123): only one usage of \
             each socket address (protocol/network address/port) is normally permitted"
        ));
        assert!(looks_like_port_taken(
            "OSError: [Errno 98] Address already in use"
        ));
        assert!(!looks_like_port_taken(
            "ComfyUI exited before becoming healthy.\n\nLog:\nModuleNotFoundError: torch"
        ));
    }

    #[test]
    fn stop_and_exit_drop_the_pid_file() {
        let root = tmp_root("pid");
        let (processes, _) = spawned(long_running_child(), Some(root.clone()));
        fs::write(root.join(PID_FILE_NAME), "1").unwrap();
        stop(&processes).unwrap();
        assert!(!root.join(PID_FILE_NAME).exists());

        let (processes, _) = spawned(long_running_child(), Some(root.clone()));
        fs::write(root.join(PID_FILE_NAME), "1").unwrap();
        {
            let mut g = processes.lock().unwrap();
            let child = g.child.as_mut().unwrap();
            child.kill().unwrap();
            child.wait().unwrap();
        }
        assert!(!is_process_alive(&processes).unwrap());
        assert!(!root.join(PID_FILE_NAME).exists());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_recorded_pid_from_elsewhere_is_never_killed() {
        let root = tmp_root("foreign-pid");
        // Some unrelated process now has the PID the file names (PID reuse).
        let mut stranger = long_running_child();
        fs::write(root.join(PID_FILE_NAME), stranger.id().to_string()).unwrap();
        kill_orphan(&Mutex::new(ProcessState::default()), &root);
        assert!(stranger.try_wait().unwrap().is_none(), "still running");
        assert!(!root.join(PID_FILE_NAME).exists(), "the stale file is gone");
        let _ = stranger.kill();
        let _ = stranger.wait();
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn an_orphan_running_from_the_install_is_killed() {
        let root = tmp_root("orphan");
        // A stand-in "python.exe" that lives under the install root.
        let system32 = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let exe = root.join("orphan.exe");
        fs::copy(Path::new(&system32).join("System32").join("cmd.exe"), &exe).unwrap();
        let mut orphan = process_cmd::new(&exe)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        fs::write(root.join(PID_FILE_NAME), orphan.id().to_string()).unwrap();

        // Never our own live child.
        let (processes, _) = spawned(long_running_child(), Some(root.clone()));
        let ours = processes.lock().unwrap().child.as_ref().unwrap().id();
        fs::write(root.join(PID_FILE_NAME), ours.to_string()).unwrap();
        kill_orphan(&processes, &root);
        assert!(is_process_alive(&processes).unwrap());
        stop(&processes).unwrap();

        // The leftover from an earlier session goes, spelled `\\?\` or not.
        fs::write(root.join(PID_FILE_NAME), orphan.id().to_string()).unwrap();
        let canonical = fs::canonicalize(&root).unwrap();
        kill_orphan(&Mutex::new(ProcessState::default()), &canonical);
        let status = orphan.wait().unwrap();
        assert!(!status.success());
        let _ = fs::remove_dir_all(&root);
    }

    /// ComfyUI's port before every launch got its own.
    const OLD_FIXED_PORT: u16 = 8188;

    /// `/system_stats` the way ComfyUI answers it: `argv` is its command line.
    fn system_stats(argv: &[&str]) -> String {
        serde_json::json!({
            "system": { "os": "nt", "comfyui_version": "0.3.0", "argv": argv },
            "devices": [],
        })
        .to_string()
    }

    /// A stand-in ComfyUI on `listener` that answers every request with `body`.
    fn serve_fake_comfy(listener: TcpListener, body: String) {
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let mut seen = Vec::new();
                while !seen.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => seen.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = std::io::Write::write_all(
                    &mut stream,
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
    }

    /// The user's own ComfyUI: default port, its own install folder.
    fn foreign_comfy_stats(port: u16) -> String {
        system_stats(&[
            "ComfyUI\\main.py",
            "--port",
            &port.to_string(),
            "--input-directory",
            "D:\\MyComfy\\ComfyUI\\input",
        ])
    }

    fn our_instance(port: u16) -> ComfyInstance {
        ComfyInstance {
            port,
            input_dir: "C:\\Users\\me\\.ogs\\cui-1\\ComfyUI\\input".into(),
        }
    }

    /// Process state as if we had spawned ComfyUI on `instance` and it is still running.
    fn tracking(instance: ComfyInstance) -> Mutex<ProcessState> {
        let processes = Mutex::new(ProcessState::default());
        {
            let mut g = processes.lock().unwrap();
            g.child = Some(long_running_child());
            g.instance = Some(instance);
        }
        processes
    }

    #[test]
    fn a_comfyui_on_the_old_port_is_never_used() {
        // The user left their own ComfyUI open on 8188. When something real already holds
        // it, that is the same situation.
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, OLD_FIXED_PORT)) {
            serve_fake_comfy(listener, foreign_comfy_stats(OLD_FIXED_PORT));
        }

        // Nothing of ours is running: callers must start our own, not talk to 8188.
        let processes = Mutex::new(ProcessState::default());
        assert_eq!(live_port(&processes).unwrap(), None);
        assert_eq!(healthy_port(&processes).unwrap(), None);

        // A launch picks a free port, never the busy one.
        for _ in 0..20 {
            assert_ne!(pick_free_port().unwrap(), OLD_FIXED_PORT);
        }

        // Even pointed at that port, a server that isn't ours doesn't count as healthy.
        let processes = tracking(our_instance(OLD_FIXED_PORT));
        assert_eq!(healthy_port(&processes).unwrap(), None);
        stop(&processes).unwrap();
    }

    #[test]
    fn another_comfyui_on_our_port_never_counts_as_healthy() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        serve_fake_comfy(listener, foreign_comfy_stats(port));

        let processes = tracking(our_instance(port));
        assert_eq!(live_port(&processes).unwrap(), Some(port));
        assert_eq!(healthy_port(&processes).unwrap(), None);
        let err = wait_until_healthy(&processes, 1, || false).unwrap_err();
        assert!(err.contains("did not become healthy"), "{err}");
        stop(&processes).unwrap();
    }

    #[test]
    fn our_comfyui_is_healthy_only_while_its_process_is_alive() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let instance = our_instance(port);
        serve_fake_comfy(
            listener,
            system_stats(&[
                "ComfyUI\\main.py",
                "--listen",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--input-directory",
                &instance.input_dir,
                "--disable-auto-launch",
            ]),
        );

        let processes = tracking(instance);
        assert_eq!(healthy_port(&processes).unwrap(), Some(port));
        assert_eq!(wait_until_healthy(&processes, 1, || false).unwrap(), port);

        // Our child died; the server still answering on the port must not be trusted.
        {
            let mut g = processes.lock().unwrap();
            let mut child = g.child.take().unwrap();
            let _ = child.kill();
            let _ = child.wait();
            g.child = Some(child);
        }
        assert_eq!(healthy_port(&processes).unwrap(), None);
        assert_eq!(live_port(&processes).unwrap(), None);
        let err = wait_until_healthy(&processes, 1, || false).unwrap_err();
        assert!(err.contains("exited before becoming healthy"), "{err}");
    }

    #[test]
    fn the_health_wait_gives_up_soon_after_pause_or_cancel() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::time::Instant;

        // Our ComfyUI is alive but still booting: nothing answers on its port yet.
        let port = pick_free_port().unwrap();
        let processes = tracking(our_instance(port));
        let stop_asked = Arc::new(AtomicBool::new(false));
        let asker = {
            let stop_asked = stop_asked.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                stop_asked.store(true, Ordering::SeqCst);
            })
        };
        let started = Instant::now();
        // Without the stop this would poll for about three minutes.
        let err =
            wait_until_healthy(&processes, 90, || stop_asked.load(Ordering::SeqCst)).unwrap_err();
        assert_eq!(err, HEALTH_WAIT_STOPPED);
        assert!(
            started.elapsed() < Duration::from_secs(10),
            "took {:?}",
            started.elapsed()
        );
        asker.join().unwrap();
        // ComfyUI keeps starting; the next job reuses it.
        assert!(is_process_alive(&processes).unwrap());
        stop(&processes).unwrap();
    }

    #[test]
    fn a_stopped_job_stops_waiting_for_another_start() {
        let job = crate::download::JobControl::new();
        job.cancel();
        let held = START_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let waited = crate::download::with_control(&job, lock_start);
        drop(held);
        assert_eq!(waited.unwrap_err(), "cancelled");
    }

    #[test]
    fn identity_needs_both_our_port_and_our_install_folder() {
        let ours = our_instance(50123);
        let stats = |argv: &[&str]| serde_json::from_str::<Value>(&system_stats(argv)).unwrap();
        let input = ours.input_dir.as_str();

        assert!(reports_instance(
            &stats(&["main.py", "--port", "50123", "--input-directory", input]),
            &ours
        ));
        // Same folder, other port: a stale or second copy, not this launch.
        assert!(!reports_instance(
            &stats(&["main.py", "--port", "8188", "--input-directory", input]),
            &ours
        ));
        // Right port, someone else's install.
        assert!(!reports_instance(
            &stats(&[
                "main.py",
                "--port",
                "50123",
                "--input-directory",
                "D:\\Comfy\\input"
            ]),
            &ours
        ));
        // Plain ComfyUI with default folders, or a server that isn't ComfyUI at all.
        assert!(!reports_instance(
            &stats(&["main.py", "--port", "50123"]),
            &ours
        ));
        assert!(!reports_instance(&serde_json::json!({ "ok": true }), &ours));
    }

    /// A start host that records each call instead of installing anything.
    #[derive(Default)]
    struct FakeStart {
        calls: std::cell::RefCell<Vec<&'static str>>,
        models: PathBuf,
        launch: LaunchOptions,
        cuda: CudaCards,
        /// Runs inside the VC++ check (e.g. the user pauses the job meanwhile).
        during_vc: Option<Box<dyn Fn()>>,
    }

    impl FakeStart {
        fn calls(&self) -> Vec<&'static str> {
            self.calls.borrow().clone()
        }
    }

    impl StartHost for FakeStart {
        fn ensure_vc_runtime(&self, _root: &Path) -> Result<(), String> {
            self.calls.borrow_mut().push("vc");
            if let Some(f) = &self.during_vc {
                f();
            }
            Ok(())
        }

        fn prepare_python(&self, _root: &Path) -> Result<(), String> {
            self.calls.borrow_mut().push("python");
            Ok(())
        }

        fn models_dir(&self) -> Result<PathBuf, String> {
            self.calls.borrow_mut().push("models");
            Ok(self.models.clone())
        }

        fn ensure_torch(&self, _root: &Path) -> Result<(), String> {
            self.calls.borrow_mut().push("torch");
            Ok(())
        }

        fn launch_options(&self) -> Result<LaunchOptions, String> {
            self.calls.borrow_mut().push("launch");
            Ok(self.launch.clone())
        }

        fn cuda_cards(&self) -> CudaCards {
            self.calls.borrow_mut().push("cuda");
            self.cuda.clone()
        }

        fn progress(&self, _stage: RuntimeStage, _message: &str) {
            self.calls.borrow_mut().push("progress");
        }
    }

    /// A portable install whose Python passes the start checks (it never runs).
    fn fake_install(name: &str) -> (PathBuf, RuntimeInstall) {
        let root = tmp_root(name);
        let embed = root.join("python_embeded");
        fs::create_dir_all(&embed).unwrap();
        let mut exe = vec![0u8; 20_000];
        exe.extend_from_slice(b"python313.dll");
        fs::write(embed.join("python.exe"), exe).unwrap();
        fs::write(embed.join("python313.dll"), vec![0u8; 1_500_000]).unwrap();
        fs::create_dir_all(root.join("ComfyUI")).unwrap();
        fs::write(root.join("ComfyUI").join("main.py"), b"#").unwrap();
        let runtime = RuntimeInstall {
            id: "comfyui".into(),
            engine: "comfyui".into(),
            version: String::new(),
            install_path: root.to_string_lossy().into_owned(),
            port: None,
            install_state: crate::db::RuntimeInstallState::Installed,
            status: crate::db::RuntimeStatus::Stopped,
            error: None,
            last_start_error: None,
            created_at: 0,
            updated_at: 0,
        };
        (root, runtime)
    }

    #[test]
    fn an_incomplete_install_is_refused_before_any_slow_step() {
        let (root, runtime) = fake_install("incomplete");
        fs::remove_file(root.join("ComfyUI").join("main.py")).unwrap();
        let host = FakeStart::default();
        let processes = Mutex::new(ProcessState::default());
        let err = start_unless_stopped(&host, &processes, &runtime, 0).unwrap_err();
        assert!(err.contains("incomplete"), "{err}");
        assert!(
            host.calls().is_empty(),
            "nothing installed: {:?}",
            host.calls()
        );
        assert!(processes.lock().unwrap().child.is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_preflight_runs_each_check_and_points_comfyui_at_the_models() {
        let (root, runtime) = fake_install("preflight");
        let host = FakeStart {
            models: root.join("library-models"),
            launch: LaunchOptions {
                low_vram: true,
                ..LaunchOptions::default()
            },
            cuda: two_cards(),
            ..FakeStart::default()
        };
        let prepared = preflight(&host, &Mutex::new(ProcessState::default()), &runtime).unwrap();

        // An AMD / Intel / unmarked build never asks which NVIDIA cards there are.
        assert_eq!(host.calls(), ["vc", "python", "models", "torch", "launch"]);
        assert_eq!(prepared.launch, host.launch);
        assert_eq!(prepared.cuda_cards, CudaCards::default());
        let yaml = fs::read_to_string(prepared.root.join("ComfyUI").join("extra_model_paths.yaml"))
            .unwrap();
        assert!(yaml.contains("library-models"), "{yaml}");
        assert!(root.join("library-models").join("loras").is_dir());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn an_nvidia_build_gets_the_detected_cards() {
        let (root, runtime) = fake_install("nvidia");
        crate::comfy::paths::write_pin_marker(&root, "nvidia").unwrap();
        let host = FakeStart {
            models: root.join("models"),
            cuda: two_cards(),
            ..FakeStart::default()
        };
        let prepared = preflight(&host, &Mutex::new(ProcessState::default()), &runtime).unwrap();
        assert_eq!(prepared.cuda_cards, two_cards());
        assert_eq!(host.calls().last(), Some(&"cuda"));
        // Nothing picked in Settings: ComfyUI runs on the primary card.
        assert_eq!(
            prepared.launch.args(&prepared.cuda_cards),
            [launch::CUDA_DEVICE_ARG, "1"]
        );
        let _ = fs::remove_dir_all(&root);
    }

    /// Two NVIDIA cards; the one at index 1 has the most VRAM.
    fn two_cards() -> CudaCards {
        CudaCards {
            indexes: vec![0, 1],
            primary: Some(1),
        }
    }

    #[test]
    fn a_job_paused_during_the_preflight_stops_before_the_next_check() {
        let (root, runtime) = fake_install("paused");
        let job = crate::download::JobControl::new();
        let host = FakeStart {
            models: root.join("models"),
            during_vc: Some(Box::new({
                let job = job.clone();
                move || job.pause()
            })),
            ..FakeStart::default()
        };
        let processes = Mutex::new(ProcessState::default());
        let result = crate::download::with_control(&job, || {
            start_unless_stopped(&host, &processes, &runtime, 0)
        });
        assert_eq!(result, Err("paused".to_string()));
        assert_eq!(host.calls(), ["vc"], "no pip, no torch probe, no spawn");
        assert!(processes.lock().unwrap().child.is_none());
        let _ = fs::remove_dir_all(&root);
    }
}
