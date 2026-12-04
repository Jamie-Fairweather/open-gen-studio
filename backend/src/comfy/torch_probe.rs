//! `import torch` probe: surfaces a broken PyTorch (WinError 126, missing driver) with an
//! actionable message before a long health timeout. It takes seconds, so ComfyUI starts run it
//! once per install and remember the result next to the install.

use crate::gpu::PortableKind;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::UNIX_EPOCH;
use tauri::AppHandle;

/// Written in the portable root after `import torch` worked, holding the fingerprint of the
/// torch package it worked for. A reinstall (fresh tree) or a torch upgrade (new fingerprint)
/// makes the next start probe again.
const PROBE_MARKER: &str = ".oga_torch_ok";

/// The probe before a start: skipped when it already passed for the torch now installed.
///
/// # Errors
/// Same as [`ensure_torch_imports`].
pub(super) fn ensure_torch_imports_once(app: &AppHandle, root: &Path) -> Result<(), String> {
    if probe_passed(root) {
        return Ok(());
    }
    ensure_torch_imports(app, root)
}

/// Probe `import torch` now, repairing the VC++ runtime once on a DLL error. Remembers a pass
/// for [`ensure_torch_imports_once`].
///
/// # Errors
/// PyTorch still won't import; the message says what to do for this install's GPU vendor.
pub(super) fn ensure_torch_imports(app: &AppHandle, root: &Path) -> Result<(), String> {
    forget_probe(root);
    let result = match probe_torch_import(root) {
        Ok(()) => Ok(()),
        Err(err) if looks_like_missing_native_dll(&err) => {
            super::paths::emit_progress(
                app,
                crate::comfy::RuntimeStage::Start,
                "Repairing Visual C++ / torch DLLs…",
            );
            super::paths::unblock_embedded_python(root);
            if let Err(e) = super::vc_redist::force_install_vc_redist(app, root) {
                log::warn!("VC++ repair skipped: {e}");
            }
            super::vc_redist::ensure_vc_runtime(app, root)?;
            super::paths::unblock_embedded_python(root);
            match probe_torch_import(root) {
                Ok(()) => Ok(()),
                Err(_) => {
                    let kind = super::pip_guard::installed_kind(app, root);
                    // Only NVIDIA builds load nvcuda.dll; skip the check for the others.
                    let cuda_driver_ok = !kind.is_some_and(PortableKind::is_nvidia)
                        || crate::gpu::cuda_user_mode_driver_present();
                    Err(missing_dll_message(kind, cuda_driver_ok, &err))
                }
            }
        }
        Err(err) => Err(format!("PyTorch import failed: {err}")),
    };
    if result.is_ok() {
        remember_probe(root);
    }
    result
}

/// Make the next start probe again (after a start that failed, the cause may be torch).
pub(super) fn forget_probe(root: &Path) {
    let _ = fs::remove_file(root.join(PROBE_MARKER));
}

fn probe_passed(root: &Path) -> bool {
    let Some(now) = torch_fingerprint(root) else {
        return false;
    };
    fs::read_to_string(root.join(PROBE_MARKER)).is_ok_and(|saved| saved.trim() == now)
}

fn remember_probe(root: &Path) {
    if let Some(print) = torch_fingerprint(root) {
        if let Err(e) = fs::write(root.join(PROBE_MARKER), print) {
            log::warn!("could not record the torch probe result: {e}");
        }
    }
}

fn torch_version_file(root: &Path) -> PathBuf {
    super::pip_guard::site_packages(root)
        .join("torch")
        .join("version.py")
}

/// Size and modified time of torch's `version.py`: changes whenever pip replaces torch.
fn torch_fingerprint(root: &Path) -> Option<String> {
    let meta = fs::metadata(torch_version_file(root)).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}:{}", meta.len(), modified.as_nanos()))
}

/// What to tell the user when torch still can't load a native DLL after the VC++ repair.
fn missing_dll_message(kind: Option<PortableKind>, cuda_driver_ok: bool, err: &str) -> String {
    const VC_REDIST: &str = "https://aka.ms/vs/17/release/vc_redist.x64.exe";
    match kind {
        Some(k) if k.is_nvidia() && !cuda_driver_ok => format!(
            "NVIDIA CUDA driver not found in this Windows install \
(missing nvcuda.dll / nvidia-smi).\n\n\
Install or update the NVIDIA driver, restart the PC, then Start again. On a Hyper-V \
GPU-P virtual machine, install it inside the VM: seeing the GPU name there is not enough.\n\n\
Underlying error: {err}"
        ),
        Some(k) if k.is_nvidia() => format!(
            "PyTorch failed to load (missing native DLL). {err}\n\n\
Install the VC++ redistributable from {VC_REDIST} and update the NVIDIA driver, then \
Start again."
        ),
        Some(PortableKind::Amd) => format!(
            "PyTorch failed to load (missing native DLL). {err}\n\n\
Install the VC++ redistributable from {VC_REDIST} and update the AMD Radeon \
(Adrenalin) driver, then Start again."
        ),
        Some(PortableKind::Intel) => format!(
            "PyTorch failed to load (missing native DLL). {err}\n\n\
Install the VC++ redistributable from {VC_REDIST} and update the Intel Arc graphics \
driver, then Start again."
        ),
        _ => format!(
            "PyTorch failed to load (missing native DLL). {err}\n\n\
Install the VC++ redistributable from {VC_REDIST} and update your graphics driver, then \
Start again."
        ),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp_root(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!(
            "ogs-torch-probe-{name}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        fs::create_dir_all(torch_version_file(&root).parent().unwrap()).unwrap();
        root
    }

    #[test]
    fn a_passed_probe_is_remembered_until_torch_changes() {
        let root = tmp_root("marker");
        let version = torch_version_file(&root);
        fs::write(&version, "__version__ = '2.5.1+cu124'\n").unwrap();
        assert!(!probe_passed(&root), "never probed");

        remember_probe(&root);
        assert!(probe_passed(&root), "the next start skips the probe");

        // pip replaced torch: probe again.
        fs::write(&version, "__version__ = '2.10.0+cu128'\n").unwrap();
        assert!(!probe_passed(&root));

        remember_probe(&root);
        forget_probe(&root);
        assert!(!probe_passed(&root), "a failed start forgets the pass");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn no_torch_means_no_remembered_pass() {
        let root = tmp_root("no-torch");
        fs::write(root.join(PROBE_MARKER), "anything").unwrap();
        assert!(!probe_passed(&root));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn dll_failure_advice_matches_the_gpu_vendor() {
        let err = "OSError: [WinError 126] c10.dll";
        let amd = missing_dll_message(Some(PortableKind::Amd), true, err);
        assert!(amd.contains("AMD"), "{amd}");
        assert!(!amd.contains("NVIDIA"), "{amd}");
        let intel = missing_dll_message(Some(PortableKind::Intel), true, err);
        assert!(intel.contains("Intel"), "{intel}");
        assert!(!intel.contains("NVIDIA"), "{intel}");

        let nvidia = missing_dll_message(Some(PortableKind::NvidiaModern), true, err);
        assert!(nvidia.contains("NVIDIA driver"), "{nvidia}");
        let no_driver = missing_dll_message(Some(PortableKind::NvidiaCu126), false, err);
        assert!(no_driver.contains("CUDA driver not found"), "{no_driver}");

        let unknown = missing_dll_message(None, true, err);
        assert!(!unknown.contains("NVIDIA"), "{unknown}");
        for msg in [amd, intel, nvidia, no_driver, unknown] {
            assert!(msg.contains(err), "keeps the underlying error: {msg}");
        }
    }
}
