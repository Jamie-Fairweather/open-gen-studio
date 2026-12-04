//! Process helpers. On Windows GUI builds, child console apps (git, nvidia-smi,
//! cmd, python.exe, …) flash a visible terminal unless CREATE_NO_WINDOW is set.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::{mpsc, Once};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod win {
    // https://learn.microsoft.com/en-us/windows/win32/procthread/process-creation-flags
    pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    pub const CREATE_BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
}

/// Suppress Windows "DLL was not found" / critical-error message boxes for this
/// process (and children that inherit the error mode). Call once at startup.
pub fn suppress_win32_error_dialogs() {
    #[cfg(windows)]
    {
        static ONCE: Once = Once::new();
        ONCE.call_once(|| {
            use windows::Win32::System::Diagnostics::Debug::{
                SetErrorMode, SEM_FAILCRITICALERRORS, SEM_NOOPENFILEERRORBOX,
            };
            unsafe {
                let _ = SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX);
            }
        });
    }
}

/// Like [`Command::new`], but never shows a console window on Windows.
pub fn new(program: impl AsRef<OsStr>) -> Command {
    suppress_win32_error_dialogs();
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(win::CREATE_NO_WINDOW);
    }
    cmd
}

/// Run a command and collect output, killing it if `timeout` elapses.
/// Use for probes (`nvidia-smi`, WMI) that can hang in VMs / broken drivers.
///
/// Both pipes are read while the child runs: a child that writes more than the pipe buffer
/// holds blocks until someone reads, so waiting first and reading after would time out.
pub fn output_timed(mut cmd: Command, timeout: Duration) -> io::Result<Output> {
    let deadline = Instant::now() + timeout;
    supervised_output(&mut cmd, Some(deadline), &|| false).map_err(|e| {
        if e.kind() == io::ErrorKind::TimedOut {
            io::Error::new(e.kind(), format!("process timed out after {timeout:?}"))
        } else {
            e
        }
    })
}

/// Like [`Command::output`], but kills the child (and what it started) as soon as `stop()`
/// returns true. Pipes are drained while it runs, as in [`output_timed`].
///
/// # Errors
/// A spawn / wait failure, or [`io::ErrorKind::Interrupted`] when `stop()` ended the run.
pub fn output_until(cmd: &mut Command, stop: &dyn Fn() -> bool) -> io::Result<Output> {
    supervised_output(cmd, None, stop)
}

/// Like [`output_until`], but also kills the child (and what it started) once `timeout` has
/// passed. For network commands (git) that could otherwise wait forever on a dead server.
///
/// # Errors
/// A spawn / wait failure, [`io::ErrorKind::TimedOut`] once `timeout` has passed, or
/// [`io::ErrorKind::Interrupted`] when `stop()` ended the run.
pub fn output_until_timed(
    cmd: &mut Command,
    timeout: Duration,
    stop: &dyn Fn() -> bool,
) -> io::Result<Output> {
    supervised_output(cmd, Some(Instant::now() + timeout), stop)
}

fn supervised_output(
    cmd: &mut Command,
    deadline: Option<Instant>,
    stop: &dyn Fn() -> bool,
) -> io::Result<Output> {
    if stop() {
        return Err(stopped());
    }
    // So a kill at the deadline or on stop ends what it started too (pip, git helpers).
    own_process_group(cmd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = wait_supervised(&mut child, deadline, stop)?;
    let collect = |rx: mpsc::Receiver<io::Result<Vec<u8>>>| match deadline {
        // A grandchild still holding the pipe open can't hold us past the deadline.
        Some(deadline) => {
            let left = deadline.saturating_duration_since(Instant::now());
            rx.recv_timeout(left.max(Duration::from_millis(500)))
                .map_err(|_| timed_out())?
        }
        None => rx.recv().unwrap_or_else(|_| Ok(Vec::new())),
    };
    Ok(Output {
        status,
        stdout: collect(stdout)?,
        stderr: collect(stderr)?,
    })
}

/// Wait for `child`, killing it at `deadline` or as soon as `stop()` says so.
fn wait_supervised(
    child: &mut Child,
    deadline: Option<Instant>,
    stop: &dyn Fn() -> bool,
) -> io::Result<ExitStatus> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if deadline.is_some_and(|d| Instant::now() >= d) {
            kill_tree(child);
            return Err(timed_out());
        }
        if stop() {
            kill_tree(child);
            return Err(stopped());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "process timed out")
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped before it finished")
}

/// Start `cmd`'s process as the leader of a new process group, so [`kill_pid_tree`] can end
/// everything it starts. Only needed outside Windows, where a process tree can't be found
/// from its root later; on Windows (`taskkill /T` walks the tree) it changes nothing.
pub fn own_process_group(cmd: &mut Command) -> &mut Command {
    #[cfg(not(windows))]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    cmd
}

/// Kill process `pid` and everything it started (pip, git and ComfyUI start helper
/// processes of their own): `taskkill /T` on Windows; elsewhere its process group (see
/// [`own_process_group`]) and the process itself. Returns whether every kill worked.
pub fn kill_pid_tree(pid: u32) -> bool {
    #[cfg(windows)]
    let mut cmd = {
        let mut cmd = new("taskkill");
        cmd.args(["/PID", &pid.to_string(), "/T", "/F"]);
        cmd
    };
    #[cfg(not(windows))]
    let mut cmd = {
        // `-<pid>` names the group the process leads. The OS hands out no PID still in use
        // as a group id, so while that process (or anything in its group) lives this can't
        // reach anyone else's processes.
        let mut cmd = new("kill");
        cmd.args(["-9", &format!("-{pid}"), &pid.to_string()]);
        cmd
    };
    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Kill every process in the process group `pgid` (see [`own_process_group`]), and no
/// process outside it. Unlike [`kill_pid_tree`] it is safe once the leader has been reaped:
/// its PID may then be reused, but the group id is not while any member still runs. Returns
/// whether the kill worked (`false` when the group is already gone).
#[cfg(not(windows))]
pub fn kill_group(pgid: u32) -> bool {
    new("kill")
        .args(["-9", &format!("-{pgid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Kill `child` and everything it started ([`kill_pid_tree`]), and wait for it. When the
/// tree kill fails, the child itself is still killed.
pub fn kill_tree(child: &mut Child) {
    if !kill_pid_tree(child.id()) {
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Read `pipe` to the end on its own thread; the receiver gets the bytes once it closes.
fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> mpsc::Receiver<io::Result<Vec<u8>>> {
    let (tx, rx) = mpsc::channel();
    match pipe {
        Some(mut pipe) => {
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let _ = tx.send(pipe.read_to_end(&mut buf).map(|_| buf));
            });
        }
        None => {
            let _ = tx.send(Ok(Vec::new()));
        }
    }
    rx
}

/// Like [`new`], but starts at Below Normal priority on Windows so GPU-heavy
/// children (ComfyUI) yield CPU scheduling to the studio UI. Child processes
/// inherit the priority class.
pub fn new_below_normal(program: impl AsRef<OsStr>) -> Command {
    suppress_win32_error_dialogs();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(program);
        cmd.creation_flags(win::CREATE_NO_WINDOW | win::CREATE_BELOW_NORMAL_PRIORITY_CLASS);
        cmd
    }
    #[cfg(not(windows))]
    {
        new(program)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints `path` to stdout with the OS's own tool.
    fn print_file(path: &std::path::Path) -> Command {
        #[cfg(windows)]
        {
            let mut cmd = new("cmd");
            cmd.args(["/C", "type"]).arg(path);
            cmd
        }
        #[cfg(not(windows))]
        {
            let mut cmd = new("cat");
            cmd.arg(path);
            cmd
        }
    }

    #[test]
    fn chatty_child_is_drained_while_waiting() {
        // Far more than any pipe buffer: without draining, the child blocks on write and the
        // probe times out.
        let dir = std::env::temp_dir().join(format!("ogs-chatty-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("out.txt");
        let body = "nvidia-smi says a lot\n".repeat(64 * 1024);
        std::fs::write(&file, &body).unwrap();

        let out = output_timed(print_file(&file), Duration::from_secs(30)).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout.len(), body.len());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hung_child_is_killed_at_the_timeout() {
        #[cfg(windows)]
        let cmd = {
            let mut cmd = new("ping");
            cmd.args(["-n", "30", "127.0.0.1"]);
            cmd
        };
        #[cfg(not(windows))]
        let cmd = {
            let mut cmd = new("sleep");
            cmd.arg("30");
            cmd
        };
        let started = Instant::now();
        let err = output_timed(cmd, Duration::from_millis(300)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    /// A child that runs for ~30 s unless killed.
    fn slow_child() -> Command {
        #[cfg(windows)]
        {
            let mut cmd = new("ping");
            cmd.args(["-n", "30", "127.0.0.1"]);
            cmd
        }
        #[cfg(not(windows))]
        {
            let mut cmd = new("sleep");
            cmd.arg("30");
            cmd
        }
    }

    #[test]
    fn stop_kills_a_running_child() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let stop = Arc::new(AtomicBool::new(false));
        let flip = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            flip.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let should_stop = || stop.load(Ordering::SeqCst);
        let err = output_until(&mut slow_child(), &should_stop).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn stoppable_run_is_still_killed_at_the_timeout() {
        let started = Instant::now();
        let err = output_until_timed(&mut slow_child(), Duration::from_millis(300), &|| false)
            .unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn kill_tree_ends_what_the_child_started() {
        // A shell whose own child (ping / sleep) holds stdout open for ~30 s.
        #[cfg(windows)]
        let mut cmd = {
            let mut cmd = new("cmd");
            cmd.args(["/C", "ping -n 30 127.0.0.1"]);
            cmd
        };
        #[cfg(not(windows))]
        let mut cmd = {
            let mut cmd = new("sh");
            // `; true` keeps the shell from replacing itself with `sleep`.
            cmd.args(["-c", "sleep 30; true"]);
            cmd
        };
        let mut child = own_process_group(&mut cmd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn test child");
        let stdout = drain(child.stdout.take());
        // Let the shell start its child before the kill.
        std::thread::sleep(Duration::from_millis(500));

        kill_tree(&mut child);

        // The pipe closes only once every process holding it is gone, the grandchild too.
        assert!(
            stdout.recv_timeout(Duration::from_secs(10)).is_ok(),
            "the child's own child outlived the kill"
        );
    }

    #[test]
    fn already_stopped_never_spawns() {
        let mut cmd = new("this-program-does-not-exist-ogs");
        let err = output_until(&mut cmd, &|| true).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::Interrupted, "{err}");
    }

    #[test]
    fn unstopped_child_runs_to_the_end() {
        let dir = std::env::temp_dir().join(format!("ogs-until-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("out.txt");
        std::fs::write(&file, "hello").unwrap();
        let out = output_until(&mut print_file(&file), &|| false).unwrap();
        assert!(out.status.success());
        assert_eq!(out.stdout, b"hello");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
