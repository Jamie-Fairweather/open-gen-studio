//! OS process plumbing for the ComfyUI we spawn: a Windows Job Object that dies with the app
//! (a process group elsewhere), and finding `python.exe` processes by where their executable
//! lives.
//!
//! Path checks compare normalised text: Windows reports `C:\…` for a running executable, while
//! the paths we store can be canonical `\\?\C:\…` or use `/`.

use std::path::Path;
use std::process::Child;

/// A path spelled one way for comparisons: `\\?\` dropped, `\` separators, no trailing
/// separator, lower case (Windows paths ignore case).
pub(crate) fn path_key(path: &str) -> String {
    let unified = path.replace('/', "\\");
    let plain = crate::app_paths::strip_verbatim_prefix(&unified);
    plain.trim_end_matches('\\').to_lowercase()
}

/// True when `exe` lives somewhere inside `root` (not merely in a folder whose name starts the
/// same, like `portable2` next to `portable`).
pub(crate) fn path_is_under(exe: &str, root: &str) -> bool {
    let exe = path_key(exe);
    let root = path_key(root);
    !root.is_empty() && exe.starts_with(&root) && exe[root.len()..].starts_with('\\')
}

/// Every spelling of `root` a running process may report: as given, and the real folder behind
/// a junction or MSIX redirection.
pub(crate) fn root_spellings(root: &Path) -> Vec<String> {
    let given = root.to_string_lossy().into_owned();
    let real = crate::app_paths::path_visible_outside_msix(root)
        .to_string_lossy()
        .into_owned();
    let mut out = vec![given];
    if path_key(&real) != path_key(&out[0]) {
        out.push(real);
    }
    out.retain(|p| !path_key(p).is_empty());
    out
}

/// Kill-on-close Job Object holding the ComfyUI process tree. Closing the last handle (a Stop,
/// or the app exiting or crashing, since the OS closes our handles then) ends every process in
/// it, so `python.exe` never outlives the app holding VRAM.
///
/// Outside Windows it is the process group ComfyUI leads (spawn it with
/// [`process_cmd::own_process_group`](crate::process_cmd::own_process_group)): ending or
/// dropping it kills the whole group. Unlike a job, the group is not killed when the app
/// crashes.
pub struct ComfyJob {
    #[cfg(windows)]
    handle: windows::Win32::Foundation::HANDLE,
    /// ComfyUI's PID, which is also its process group's id.
    #[cfg(not(windows))]
    group: u32,
}

// SAFETY: a job handle is a plain kernel handle; any thread may use or close it.
#[cfg(windows)]
unsafe impl Send for ComfyJob {}

impl ComfyJob {
    /// Put `child` (and everything it starts later) in a new kill-on-close job.
    ///
    /// # Errors
    /// The OS refused to create or assign the job; the child keeps running unsupervised.
    pub fn adopt(child: &Child) -> Result<Self, String> {
        #[cfg(windows)]
        {
            win::adopt(child)
        }
        #[cfg(not(windows))]
        {
            Ok(Self { group: child.id() })
        }
    }

    /// End every process in the job now.
    pub fn terminate(&self) {
        #[cfg(windows)]
        win::terminate(self.handle);
        // Only the group, never the PID on its own: a crashed ComfyUI is reaped before its job
        // is dropped, so its PID may already belong to someone else. The group id can't be
        // handed out again while anything ComfyUI started still runs in it.
        #[cfg(not(windows))]
        crate::process_cmd::kill_group(self.group);
    }
}

impl Drop for ComfyJob {
    fn drop(&mut self) {
        // Kill-on-close: this also ends anything still in the job.
        // SAFETY: we own the handle and close it once.
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.handle);
        }
        // The same for a process group: whatever ComfyUI left running in it goes too.
        #[cfg(not(windows))]
        self.terminate();
    }
}

/// Full executable path of process `pid`, or `None` when it is gone or not ours to query.
pub(crate) fn process_image_path(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        win::image_path(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        None
    }
}

/// PIDs of running `python.exe` processes whose executable lives under one of `roots`.
pub(crate) fn python_pids_under(roots: &[String]) -> Vec<u32> {
    #[cfg(windows)]
    {
        win::python_processes()
            .into_iter()
            .filter(|(_, exe)| roots.iter().any(|root| path_is_under(exe, root)))
            .map(|(pid, _)| pid)
            .collect()
    }
    #[cfg(not(windows))]
    {
        let _ = roots;
        Vec::new()
    }
}

#[cfg(windows)]
mod win {
    use super::ComfyJob;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };

    pub(super) fn adopt(child: &Child) -> Result<ComfyJob, String> {
        // SAFETY: plain Win32 calls on handles we own; `info` outlives the call that reads it.
        unsafe {
            let handle = CreateJobObjectW(None, None)
                .map_err(|e| format!("failed to create a job for ComfyUI: {e}"))?;
            // Owned from here, so an early return closes it.
            let job = ComfyJob { handle };
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.handle,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
            .map_err(|e| format!("failed to set up the ComfyUI job: {e}"))?;
            AssignProcessToJobObject(job.handle, HANDLE(child.as_raw_handle()))
                .map_err(|e| format!("failed to put ComfyUI in its job: {e}"))?;
            Ok(job)
        }
    }

    pub(super) fn terminate(handle: HANDLE) {
        // SAFETY: `handle` is a live job handle owned by the caller.
        unsafe {
            let _ = TerminateJobObject(handle, 1);
        }
    }

    pub(super) fn image_path(pid: u32) -> Option<String> {
        // SAFETY: the process handle is closed before return; the buffer outlives the call.
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = vec![0u16; 32_768];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            );
            let _ = CloseHandle(process);
            ok.ok()?;
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        }
    }

    /// `(pid, executable path)` of every running `python.exe` we may query.
    pub(super) fn python_processes() -> Vec<(u32, String)> {
        let mut out = Vec::new();
        // SAFETY: the snapshot handle is closed before return; `entry.dwSize` is set as required.
        unsafe {
            let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return out;
            };
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
            while more {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if name.eq_ignore_ascii_case("python.exe") {
                    if let Some(exe) = image_path(entry.th32ProcessID) {
                        out.push((entry.th32ProcessID, exe));
                    }
                }
                more = Process32NextW(snapshot, &mut entry).is_ok();
            }
            let _ = CloseHandle(snapshot);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verbatim_and_plain_spellings_compare_equal() {
        assert_eq!(
            path_key(r"\\?\C:\Users\Me\.ogs\cui-1\"),
            path_key("c:/users/me/.ogs/cui-1")
        );
        assert_eq!(
            path_key(r"\\?\UNC\server\share\cui"),
            path_key(r"\\server\share\cui")
        );
    }

    #[test]
    fn python_under_a_canonical_root_matches_what_windows_reports() {
        // The stored root is canonical; Windows reports the running exe without `\\?\`.
        let root = r"\\?\C:\Users\Me\.ogs\cui-1";
        assert!(path_is_under(
            r"C:\Users\me\.ogs\cui-1\python_embeded\python.exe",
            root
        ));
        assert!(path_is_under(
            "C:/Users/Me/.ogs/cui-1/python_embeded/python.exe",
            r"C:\Users\Me\.ogs\cui-1\"
        ));
    }

    #[test]
    fn a_sibling_folder_with_the_same_prefix_is_not_under_the_root() {
        assert!(!path_is_under(
            r"C:\ogs\portable2\python_embeded\python.exe",
            r"C:\ogs\portable"
        ));
        assert!(!path_is_under(r"C:\ogs\portable", r"C:\ogs\portable"));
        assert!(!path_is_under(r"C:\python.exe", ""));
    }

    #[test]
    fn a_job_kills_its_process_when_closed() {
        #[cfg(windows)]
        let mut cmd = crate::process_cmd::new("cmd");
        #[cfg(not(windows))]
        let mut cmd = crate::process_cmd::new("cat");
        let mut child = crate::process_cmd::own_process_group(&mut cmd)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("spawn test child");
        let job = ComfyJob::adopt(&child).expect("adopt child");
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        // Kill-on-close ended it without anyone calling kill (its stdin is still open).
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while child.try_wait().unwrap().is_none() {
            assert!(
                std::time::Instant::now() < deadline,
                "the job's child outlived the job"
            );
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
