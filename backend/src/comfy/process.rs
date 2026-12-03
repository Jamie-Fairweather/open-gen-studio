use crate::comfy::paths::ProcessState;
use crate::db::RuntimeInstall;
use crate::process_cmd;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tauri::AppHandle;

/// ComfyUI stdout/stderr log, written in the portable root on every spawn.
pub const LOG_FILE_NAME: &str = "oga-comfyui.log";

/// Held for a whole start, preflight and spawn. Overlapping starts (the launch auto-start, a
/// Generate, the Creator) queue here and then reuse the child the first one spawned, so the
/// slow preflight runs once.
static START_LOCK: Mutex<()> = Mutex::new(());

/// Error from [`start_unless_stopped`] when a Stop landed before ComfyUI was spawned.
pub const START_STOPPED: &str = "ComfyUI was stopped before it started";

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

/// Spawn ComfyUI (or reuse the live child). Returns the start token for this process:
/// pass it to [`is_current_start`] / [`stop_if_current`] from health-wait threads.
///
/// Slow: the preflight can install VC++ and Manager deps and probes `import torch`, so never
/// call this from a command on the main thread.
pub fn start(
    app: &AppHandle,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    port: u16,
) -> Result<u64, String> {
    let stops_seen = stop_count(processes)?;
    start_unless_stopped(app, processes, runtime, port, stops_seen)
}

/// [`start`] that gives up with [`START_STOPPED`] when ComfyUI was stopped after the caller
/// read `stops_seen`, so a Stop pressed while the preflight runs is not undone by the spawn.
pub fn start_unless_stopped(
    app: &AppHandle,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    port: u16,
    stops_seen: u64,
) -> Result<u64, String> {
    start_serialized(
        processes,
        stops_seen,
        || preflight(app, runtime),
        |root, guard| spawn_locked(app, guard, runtime, &root, port),
    )
}

/// The start sequence, with the slow parts injected (tests use fakes): under [`START_LOCK`],
/// reuse a live child first, then run `preflight` with the process lock free (so Stop and status
/// checks never wait on it), then `spawn` unless a stop happened meanwhile.
fn start_serialized<R>(
    processes: &Mutex<ProcessState>,
    stops_seen: u64,
    preflight: impl FnOnce() -> Result<R, String>,
    spawn: impl FnOnce(R, &mut ProcessState) -> Result<(), String>,
) -> Result<u64, String> {
    let _start = START_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    {
        let mut guard = processes.lock().map_err(|e| e.to_string())?;
        // Already spawned (e.g. app auto-start) — callers wait for health.
        if let Some(token) = live_start_token(&mut guard)? {
            return Ok(token);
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
    spawn(prepared, &mut guard)?;
    guard.start_token = guard.start_token.wrapping_add(1);
    Ok(guard.start_token)
}

/// The current start token while the tracked child is still running; forgets an exited child.
fn live_start_token(guard: &mut ProcessState) -> Result<Option<u64>, String> {
    if let Some(child) = guard.child.as_mut() {
        match child.try_wait() {
            Ok(None) => return Ok(Some(guard.start_token)),
            Ok(Some(_)) => guard.child = None,
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(None)
}

/// Checks and repairs before a spawn. Returns the portable root to run from.
fn preflight(app: &AppHandle, runtime: &RuntimeInstall) -> Result<PathBuf, String> {
    let stored_root = PathBuf::from(&runtime.install_path);
    if !stored_root.join("ComfyUI").join("main.py").is_file() {
        return Err("ComfyUI portable install is incomplete".into());
    }
    // Real tree behind any install-time junction (short path on deep data roots).
    let root = super::paths::process_portable_root(&stored_root);
    super::paths::portable_python_exe(&root)?;
    super::paths::unblock_embedded_python(&root);
    super::vc_redist::ensure_vc_runtime(app, &root)?;

    // Existing installs from before Manager support - install on first start.
    super::manager::ensure_comfy_manager(app, &root)?;
    // Keep shared model paths current (e.g. LLM for Prompt Tools / QwenVL).
    super::paths::write_extra_model_paths(&root, &super::paths::models_dir(app)?)?;

    // Fail before spawn with an actionable message (WinError 126 / missing CUDA).
    ensure_torch_imports(app, &root)?;
    Ok(root)
}

/// Spawn ComfyUI from `root` and track it in `guard` (the caller holds the process lock).
fn spawn_locked(
    app: &AppHandle,
    guard: &mut ProcessState,
    runtime: &RuntimeInstall,
    root: &Path,
    port: u16,
) -> Result<(), String> {
    let python = super::paths::portable_python_exe(root)?;

    super::paths::emit_progress(app, "start", "Starting runtime…");

    let log_path = root.join(LOG_FILE_NAME);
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
    let embed = python
        .parent()
        .ok_or_else(|| "invalid python_embeded path".to_string())?;
    // Relative main.py + cwd = portable root matches official run_nvidia_gpu.bat.
    let main_rel = PathBuf::from("ComfyUI").join("main.py");
    let main_rel_s = main_rel.to_str().ok_or("invalid main.py path")?;
    let port_s = port.to_string();
    super::paths::apply_portable_path_env(&mut cmd, root);
    let child = cmd
        .args([
            "-s",
            main_rel_s,
            "--listen",
            "127.0.0.1",
            "--port",
            &port_s,
            // Latent previews over /ws - taesd is sharper; preview-size lifts the pixel cap.
            "--preview-method",
            "taesd",
            "--preview-size",
            "1024",
            "--disable-auto-launch",
            "--windows-standalone-build",
            // Official portable Manager (deps via ensure_comfy_manager).
            "--enable-manager",
        ])
        .current_dir(root)
        .env("PYTHONNOUSERSITE", "1")
        .env("PYTHONHOME", embed)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err))
        .spawn()
        .map_err(|e| format!("failed to spawn ComfyUI: {e}"))?;

    guard.child = Some(child);
    guard.runtime_id = Some(runtime.id.clone());
    guard.port = Some(port);
    guard.log_path = Some(log_path);
    Ok(())
}

/// Probe `import torch` so we surface WinError 126 before a long health timeout.
pub(super) fn ensure_torch_imports(app: &AppHandle, root: &Path) -> Result<(), String> {
    let cuda_driver_ok = crate::gpu::cuda_user_mode_driver_present();
    match probe_torch_import(root) {
        Ok(()) => Ok(()),
        Err(err) if looks_like_missing_native_dll(&err) => {
            super::paths::emit_progress(app, "start", "Repairing Visual C++ / torch DLLs…");
            super::paths::unblock_embedded_python(root);
            let _ = super::vc_redist::force_install_vc_redist(app, root);
            super::vc_redist::ensure_vc_runtime(app, root)?;
            super::paths::unblock_embedded_python(root);
            if probe_torch_import(root).is_ok() {
                return Ok(());
            }
            if !cuda_driver_ok {
                return Err(format!(
                    "NVIDIA CUDA driver not found in this Windows install \
(missing nvcuda.dll / nvidia-smi).\n\n\
Seeing the GPU name in Open Gen Studio is not enough on Hyper-V GPU-P — \
install NVIDIA drivers inside the VM (guest), reboot, then Start again.\n\n\
Underlying error: {err}"
                ));
            }
            Err(format!(
                "PyTorch failed to load (missing native DLL). {err}\n\n\
Install the VC++ redistributable from https://aka.ms/vs/17/release/vc_redist.x64.exe \
and confirm NVIDIA drivers are up to date, then Start again."
            ))
        }
        Err(err) => Err(format!("PyTorch import failed: {err}")),
    }
}

fn looks_like_missing_native_dll(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("winerror 126")
        || lower.contains("the specified module could not be found")
        || lower.contains("torch_python.dll")
        || lower.contains("c10.dll")
        || lower.contains("vcruntime")
}

fn probe_torch_import(root: &Path) -> Result<(), String> {
    let output = super::paths::command_portable_python(root)?
        .args(["-s", "-c", "import torch; print(torch.__version__)"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("failed to probe torch: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let msg = if stderr.trim().is_empty() {
        stdout.trim().to_string()
    } else {
        stderr.trim().to_string()
    };
    Err(if msg.is_empty() {
        "import torch failed".into()
    } else {
        msg
    })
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
    processes.lock().ok().and_then(|g| g.log_path.clone())
}

/// True while `token` (from [`start`]) is still the latest start and nothing stopped it since.
pub fn is_current_start(processes: &Mutex<ProcessState>, token: u64) -> bool {
    processes
        .lock()
        .map(|g| g.start_token == token)
        .unwrap_or(false)
}

fn stop_locked(guard: &mut ProcessState) {
    guard.start_token = guard.start_token.wrapping_add(1);
    guard.stops = guard.stops.wrapping_add(1);
    if let Some(mut child) = guard.child.take() {
        // Comfy spawns worker children - kill the whole tree on Windows.
        #[cfg(windows)]
        {
            let pid = child.id();
            let _ = process_cmd::new("taskkill")
                .args(["/PID", &pid.to_string(), "/T", "/F"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        #[cfg(not(windows))]
        {
            let _ = child.kill();
        }
        let _ = child.wait();
    }
    guard.runtime_id = None;
    guard.port = None;
}

/// Kill orphaned `python.exe` processes whose executable lives under `root`
/// (e.g. after a crash, or when AppState lost the child handle). Needed so
/// Settings → Reinstall can delete the portable tree on Windows.
///
/// `root` may be a junction or a canonical `\\?\C:\…` path; both it and the real
/// `C:\…` folder behind it are matched, since that is what Windows reports.
pub fn kill_portable_python(root: &std::path::Path) {
    #[cfg(windows)]
    {
        let given = root.to_string_lossy().replace('/', "\\");
        if given.is_empty() {
            return;
        }
        let real = crate::app_paths::path_visible_outside_msix(root)
            .to_string_lossy()
            .replace('/', "\\");
        // Escape single quotes for PowerShell single-quoted strings.
        let prefixes = [given, real]
            .iter()
            .map(|p| format!("'{}'", p.replace('\'', "''")))
            .collect::<Vec<_>>()
            .join(",");
        let script = format!(
            "$roots = @({prefixes}); \
             Get-CimInstance Win32_Process -Filter \"Name='python.exe'\" | \
             Where-Object {{ $exe = $_.ExecutablePath; $exe -and ($roots | Where-Object {{ $exe.StartsWith($_, [StringComparison]::OrdinalIgnoreCase) }}) }} | \
             ForEach-Object {{ Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }}"
        );
        let _ = process_cmd::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        std::thread::sleep(Duration::from_secs(1));
    }
    #[cfg(not(windows))]
    {
        let _ = root;
    }
}

pub fn health(port: u16) -> Result<bool, String> {
    let url = format!("http://127.0.0.1:{port}/system_stats");
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|e| e.to_string())?;
    match client.get(&url).send() {
        Ok(res) => Ok(res.status().is_success()),
        Err(_) => Ok(false),
    }
}

fn log_tail_hint(processes: &Mutex<ProcessState>) -> String {
    let path = processes
        .lock()
        .ok()
        .and_then(|g| g.log_path.clone())
        .filter(|p| p.is_file());
    let Some(path) = path else {
        return String::new();
    };
    match read_log_tail(&path, 2500) {
        Ok(tail) if !tail.trim().is_empty() => {
            format!("\n\nLog ({}):\n{}", path.display(), tail.trim())
        }
        _ => format!("\n\nSee log: {}", path.display()),
    }
}

fn read_log_tail(path: &Path, max_bytes: u64) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    if len > max_bytes {
        file.seek(SeekFrom::End(max_bytes as i64 * -1))
            .map_err(|e| e.to_string())?;
    }
    let mut buf = String::new();
    file.read_to_string(&mut buf).map_err(|e| e.to_string())?;
    // Drop a partial first line when we seeked mid-file.
    if len > max_bytes {
        if let Some(i) = buf.find('\n') {
            buf = buf[i + 1..].to_string();
        }
    }
    Ok(buf)
}

/// Poll `/system_stats` until healthy, or fail fast if the process exits.
///
/// Cold start with custom nodes + CUDA can take a couple of minutes on VMs.
pub fn wait_until_healthy(
    processes: &Mutex<ProcessState>,
    port: u16,
    attempts: u32,
) -> Result<(), String> {
    for i in 0..attempts {
        if health(port)? {
            return Ok(());
        }
        if !is_process_alive(processes)? {
            return Err(format!(
                "ComfyUI exited before becoming healthy on port {port}.{}",
                log_tail_hint(processes)
            ));
        }
        std::thread::sleep(Duration::from_secs(2));
        if i + 1 == attempts {
            break;
        }
    }
    Err(format!(
        "ComfyUI did not become healthy on port {port} in time.{}",
        log_tail_hint(processes)
    ))
}

pub fn is_process_alive(processes: &Mutex<ProcessState>) -> Result<bool, String> {
    let mut guard = processes.lock().map_err(|e| e.to_string())?;
    if let Some(child) = guard.child.as_mut() {
        match child.try_wait() {
            Ok(None) => Ok(true),
            Ok(Some(_)) => {
                guard.child = None;
                guard.runtime_id = None;
                guard.port = None;
                // Keep log_path so wait_until_healthy can include the crash log.
                Ok(false)
            }
            Err(e) => Err(e.to_string()),
        }
    } else {
        Ok(false)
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
}
