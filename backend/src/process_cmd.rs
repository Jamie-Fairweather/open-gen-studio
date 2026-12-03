//! Process helpers. On Windows GUI builds, child console apps (git, nvidia-smi,
//! cmd, python.exe, …) flash a visible terminal unless CREATE_NO_WINDOW is set.

use std::ffi::OsStr;
use std::io::{self, Read};
use std::process::{Command, Output, Stdio};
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
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn()?;
    let deadline = Instant::now() + timeout;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let timed_out = || {
        io::Error::new(
            io::ErrorKind::TimedOut,
            format!("process timed out after {timeout:?}"),
        )
    };
    loop {
        if let Some(status) = child.try_wait()? {
            // A grandchild still holding the pipe open can't hold us past the deadline.
            let collect = |rx: mpsc::Receiver<io::Result<Vec<u8>>>| {
                let left = deadline.saturating_duration_since(Instant::now());
                rx.recv_timeout(left.max(Duration::from_millis(500)))
                    .map_err(|_| timed_out())?
            };
            return Ok(Output {
                status,
                stdout: collect(stdout)?,
                stderr: collect(stderr)?,
            });
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(timed_out());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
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
}
