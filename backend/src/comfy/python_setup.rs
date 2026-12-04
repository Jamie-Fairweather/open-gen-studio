use super::paths::RuntimeStage;
use crate::pins::GET_PIP;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use tauri::AppHandle;

/// Written into the portable root once [`prepare_portable_python`] has finished.
const PYTHON_READY_MARKER: &str = ".oga_python_ready";

/// Written by installs from before the runtime stopped installing ComfyUI-Manager's pip
/// packages. That step did everything [`prepare_portable_python`] does, so it still counts.
const LEGACY_MANAGER_MARKER: &str = ".oga_comfy_manager";

/// Get the portable's own Python ready for later pip installs, once per install.
///
/// Installs no packages: the portable already ships ComfyUI's pinned requirements, and each
/// optional pack (SUPIR, Prompt Tools, Blueprint nodes) installs its own when it is first
/// needed. This only makes sure Python can start (VC++ DLLs, unblocked files), bootstraps
/// pip when the portable lacks it, and records the portable's torch versions as pip
/// constraints before any pip run can touch them.
///
/// ComfyUI-Manager is not installed: launch never passes `--enable-manager`, and no node
/// install uses its packages (each pack lists what it needs in its own requirements).
///
/// # Errors
/// When the embedded Python can't start, pip can't be bootstrapped, or the torch
/// constraints can't be written (e.g. torch is already a CPU-only build on NVIDIA).
pub fn prepare_portable_python(app: &AppHandle, root: &Path) -> Result<(), String> {
    if python_ready(root) {
        return Ok(());
    }

    // Fail in-app before Windows pops "python313.dll was not found".
    if let Err(err) = super::paths::portable_python_exe(root) {
        return Err(format!(
            "{err} If Retry keeps failing, remove the ComfyUI runtime folder and reinstall."
        ));
    }
    super::paths::unblock_embedded_python(root);
    // Bundled VC++ DLLs next to python.exe (System32 is not enough under MSIX).
    super::vc_redist::ensure_vc_runtime(app, root)?;
    // Re-check after writing VC DLLs / unblock — never CreateProcess a broken embed.
    super::paths::portable_python_exe(root)?;

    super::paths::emit_progress(app, RuntimeStage::PythonDeps, "Preparing pip…");
    ensure_pip(app, root)?;

    // Capture the portable's torch stack before the first pip run can touch it.
    super::pip_guard::ensure_pip_constraints(app, root)?;

    fs::write(root.join(PYTHON_READY_MARKER), b"ok").map_err(|e| e.to_string())?;
    super::paths::emit_progress(app, RuntimeStage::PythonDeps, "Python ready");
    Ok(())
}

/// True once [`prepare_portable_python`] (or the older Manager step) finished for `root`.
fn python_ready(root: &Path) -> bool {
    root.join(PYTHON_READY_MARKER).is_file() || root.join(LEGACY_MANAGER_MARKER).is_file()
}

fn ensure_pip(app: &AppHandle, root: &Path) -> Result<(), String> {
    if pip_works(root)? {
        return Ok(());
    }
    super::paths::emit_progress(app, RuntimeStage::PythonDeps, "Bootstrapping pip…");
    let ensure = run_python(root, &["-s", "-m", "ensurepip", "--upgrade"])?;
    if ensure.status.success() && pip_works(root)? {
        return Ok(());
    }
    // Last resort: pip's pinned bootstrap script. Its hash is checked before the rename into
    // place, so Python never runs a script that isn't the pinned one.
    let get_pip = root.join("python_embeded").join("get-pip.py");
    let get_pip = fs::canonicalize(&get_pip).unwrap_or(get_pip);
    crate::download::download_file(app, GET_PIP.url, &get_pip, Some(GET_PIP.sha256))?;
    let boot = run_python(
        root,
        &["-s", get_pip.to_str().ok_or("invalid get-pip.py path")?],
    )?;
    let _ = fs::remove_file(&get_pip);
    if !boot.status.success() || !pip_works(root)? {
        let detail = output_detail(&boot);
        return Err(format!("failed to bootstrap pip: {detail}"));
    }
    Ok(())
}

/// Whether the portable's pip runs. A check the job's Pause or Cancel (or a data-folder move)
/// killed is that stop, not "pip is missing", which would go on to bootstrap it.
fn pip_works(root: &Path) -> Result<bool, String> {
    match run_python(root, &["-s", "-m", "pip", "--version"]) {
        Ok(output) => Ok(output.status.success()),
        Err(_) => crate::download::checkpoint()
            .map(|()| false)
            .map_err(String::from),
    }
}

/// Run the portable Python with `args`, killed (with what it started) when the current job is
/// paused or cancelled.
fn run_python(root: &Path, args: &[&str]) -> Result<Output, String> {
    let mut cmd: Command = super::paths::command_portable_python(root)?;
    cmd.args(args);
    crate::download::run_output(&mut cmd).map_err(|e| {
        let embed = root.join("python_embeded");
        if let Some(stop) = crate::download::stop_reason(&e) {
            // Killed by the job's Pause or Cancel (or a data-folder move): report that stop.
            stop.to_string()
        } else if e.raw_os_error() == Some(126) {
            // ERROR_MOD_NOT_FOUND — usually python3*.dll missing next to python.exe.
            format!(
                "failed to start portable Python (DLL not found). \
Confirm python3*.dll exists in {}. {e}",
                embed.display()
            )
        } else {
            format!("failed to run {}: {e}", args.join(" "))
        }
    })
}

fn output_detail(output: &Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let err = stderr.trim();
    if !err.is_empty() {
        err.to_string()
    } else {
        stdout.trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn python_counts_as_ready_after_either_marker() {
        let root = crate::user_packs::tests::temp_root("python-ready");
        assert!(!python_ready(&root));

        fs::write(root.join(LEGACY_MANAGER_MARKER), b"ok").unwrap();
        assert!(python_ready(&root), "older installs must not redo the step");

        fs::remove_file(root.join(LEGACY_MANAGER_MARKER)).unwrap();
        fs::write(root.join(PYTHON_READY_MARKER), b"ok").unwrap();
        assert!(python_ready(&root));
        let _ = fs::remove_dir_all(&root);
    }
}
