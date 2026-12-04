//! Visual C++ runtime for portable Python.
//!
//! Clean Windows VMs / Store certification PCs often lack VC++ redistributable.
//! Python then fails at launch with "VCRUNTIME140.dll was not found".
//!
//! For MSIX / packaged hosts, System32 alone is not enough — the DLLs must sit
//! next to `python_embeded\python.exe`. We ship app-local copies under
//! `backend/resources/vc140/` and write them into the portable embed folder.

use std::path::Path;
use tauri::AppHandle;

/// Ensure VC++ runtime DLLs exist **next to** portable `python.exe`.
pub fn ensure_vc_runtime(app: &AppHandle, root: &Path) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = (app, root);
        Ok(())
    }
    #[cfg(windows)]
    {
        windows::ensure(app, root)
    }
}

/// Install the machine VC++ redist (after asking the user, since it raises a UAC prompt), then
/// refresh the app-local DLLs. Used when `import torch` fails with WinError 126.
///
/// # Errors
/// The user declined, or the installer failed or timed out. The app-local DLLs are refreshed
/// either way.
pub fn force_install_vc_redist(app: &AppHandle, root: &Path) -> Result<(), String> {
    #[cfg(not(windows))]
    {
        let _ = (app, root);
        Ok(())
    }
    #[cfg(windows)]
    {
        windows::force_install_vc_redist(app, root)
    }
}

#[cfg(windows)]
mod windows {
    use crate::download;
    use crate::pins::{VC_REDIST_PUBLISHER, VC_REDIST_X64};
    use crate::process_cmd;
    use rfd::{MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
    use std::env;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;
    use tauri::AppHandle;

    /// App-local MSVC DLLs shipped under resources/vc140/ (python + torch).
    const BUNDLED_RUNTIME_DLLS: &[&str] = &[
        "vcruntime140.dll",
        "vcruntime140_1.dll",
        "msvcp140.dll",
        "msvcp140_1.dll",
        "msvcp140_2.dll",
        "concrt140.dll",
        "vcomp140.dll",
    ];
    /// msvcp140_1.dll is legitimately ~35KB on current MSVC redists.
    const MIN_DLL_BYTES: u64 = 20_000;

    // Official MSVC redistributable DLLs (see backend/resources/vc140/README.md).
    const BUNDLED_VCRUNTIME140: &[u8] = include_bytes!("../../resources/vc140/vcruntime140.dll");
    const BUNDLED_VCRUNTIME140_1: &[u8] =
        include_bytes!("../../resources/vc140/vcruntime140_1.dll");
    const BUNDLED_MSVCP140: &[u8] = include_bytes!("../../resources/vc140/msvcp140.dll");
    const BUNDLED_MSVCP140_1: &[u8] = include_bytes!("../../resources/vc140/msvcp140_1.dll");
    const BUNDLED_MSVCP140_2: &[u8] = include_bytes!("../../resources/vc140/msvcp140_2.dll");
    const BUNDLED_CONCRT140: &[u8] = include_bytes!("../../resources/vc140/concrt140.dll");
    const BUNDLED_VCOMP140: &[u8] = include_bytes!("../../resources/vc140/vcomp140.dll");

    pub(super) fn ensure(app: &AppHandle, root: &Path) -> Result<(), String> {
        let embed = root.join("python_embeded");
        if !embed.is_dir() {
            return Err("ComfyUI python_embeded folder missing".into());
        }

        // 1) Bundled app-local DLLs — works offline, no admin, works under MSIX.
        write_bundled_runtime_dlls(&embed)?;
        let _ = copy_runtime_from_host_exe_dir(&embed);
        if has_app_local_vcruntime(&embed) {
            unblock_runtime_dlls(&embed);
            return Ok(());
        }

        // 2) Copy from System32 / host exe dir if bundle write failed.
        let _ = copy_named_runtime_from_dir(&embed, &system32_dir(), BUNDLED_RUNTIME_DLLS);
        let _ = copy_runtime_from_host_exe_dir(&embed);
        if has_app_local_vcruntime(&embed) {
            unblock_runtime_dlls(&embed);
            return Ok(());
        }

        // 3) Last resort: machine install (asks first), then copy into python_embeded.
        if let Err(err) = install_machine_vc_redist(app) {
            log::warn!("VC redist install skipped or failed: {err}");
        }
        let _ = copy_named_runtime_from_dir(&embed, &system32_dir(), BUNDLED_RUNTIME_DLLS);
        if has_app_local_vcruntime(&embed) {
            unblock_runtime_dlls(&embed);
            return Ok(());
        }

        Err("Could not place VCRUNTIME140.dll next to portable Python. \
Install the Visual C++ Redistributable from https://aka.ms/vs/17/release/vc_redist.x64.exe \
then tap Retry."
            .into())
    }

    /// Run the machine VC redist installer (asks first), then refresh the app-local DLLs. Used
    /// when torch fails with WinError 126.
    pub fn force_install_vc_redist(app: &AppHandle, root: &Path) -> Result<(), String> {
        let embed = root.join("python_embeded");
        if !embed.is_dir() {
            return Err("ComfyUI python_embeded folder missing".into());
        }
        // Declined, or needs admin / fails under MSIX: still refresh app-local DLLs.
        let installed = install_machine_vc_redist(app);
        let _ = copy_named_runtime_from_dir(&embed, &system32_dir(), BUNDLED_RUNTIME_DLLS);
        write_bundled_runtime_dlls(&embed)?;
        unblock_runtime_dlls(&embed);
        installed
    }

    /// Longest the machine installer may run (it waits on a UAC prompt) before it is killed.
    const VC_REDIST_TIMEOUT: Duration = Duration::from_secs(10 * 60);

    /// The user said no this session; don't ask again on every start.
    static VC_REDIST_DECLINED: AtomicBool = AtomicBool::new(false);

    /// Ask, then download and run the machine-wide VC++ installer, which raises a Windows admin
    /// (UAC) prompt. Never runs without a yes.
    fn install_machine_vc_redist(app: &AppHandle) -> Result<(), String> {
        const DECLINED: &str = "Visual C++ runtime install was declined";
        if VC_REDIST_DECLINED.load(Ordering::Relaxed) {
            return Err(DECLINED.into());
        }
        let answer = MessageDialog::new()
            .set_level(MessageLevel::Warning)
            .set_title("Install the Visual C++ runtime?")
            .set_description(
                "ComfyUI needs the Microsoft Visual C++ runtime, and the copy that comes with \
it isn't enough on this PC.\n\n\
Open Gen Studio can download it from Microsoft and install it now. Windows will ask for \
administrator permission.",
            )
            .set_buttons(MessageButtons::YesNo)
            .show();
        if answer != MessageDialogResult::Yes {
            VC_REDIST_DECLINED.store(true, Ordering::Relaxed);
            return Err(DECLINED.into());
        }
        super::super::paths::emit_progress(
            app,
            crate::comfy::RuntimeStage::PythonDeps,
            "Installing Visual C++ runtime…",
        );
        let installer = download_vc_redist(app)?;
        install_vc_redist_quiet(&installer, VC_REDIST_TIMEOUT)
    }

    /// The bundled DLLs, written together as one set.
    fn bundled_runtime_files() -> [(&'static str, &'static [u8]); 7] {
        [
            ("vcruntime140.dll", BUNDLED_VCRUNTIME140),
            ("vcruntime140_1.dll", BUNDLED_VCRUNTIME140_1),
            ("msvcp140.dll", BUNDLED_MSVCP140),
            ("msvcp140_1.dll", BUNDLED_MSVCP140_1),
            ("msvcp140_2.dll", BUNDLED_MSVCP140_2),
            ("concrt140.dll", BUNDLED_CONCRT140),
            ("vcomp140.dll", BUNDLED_VCOMP140),
        ]
    }

    /// Write the bundled DLLs as one matched set: any copy that differs from ours (such as the
    /// older `vcruntime140.dll` Python ships) is replaced, so an old runtime never sits next to
    /// a newer `msvcp140.dll`.
    fn write_bundled_runtime_dlls(embed: &Path) -> Result<(), String> {
        for (name, bytes) in bundled_runtime_files() {
            if (bytes.len() as u64) < MIN_DLL_BYTES {
                return Err(format!("bundled {name} looks corrupt"));
            }
            let dest = embed.join(name);
            if fs::read(&dest).is_ok_and(|on_disk| on_disk == bytes) {
                continue;
            }
            if let Err(e) = fs::write(&dest, bytes) {
                // In use (a stray python.exe holds it): a working copy beats failing the start.
                if dll_usable(&dest) {
                    log::warn!("could not refresh {name} in python_embeded: {e}");
                    continue;
                }
                return Err(format!(
                    "failed to write bundled {name} into python_embeded: {e}"
                ));
            }
        }
        Ok(())
    }

    fn has_app_local_vcruntime(embed: &Path) -> bool {
        dll_usable(&embed.join("vcruntime140.dll"))
    }

    fn dll_usable(path: &Path) -> bool {
        fs::metadata(path)
            .map(|m| m.is_file() && m.len() >= MIN_DLL_BYTES)
            .unwrap_or(false)
    }

    fn system32_dir() -> PathBuf {
        let windir = env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        PathBuf::from(windir).join("System32")
    }

    fn copy_named_runtime_from_dir(
        embed: &Path,
        src_dir: &Path,
        names: &[&str],
    ) -> Result<(), String> {
        for name in names {
            let dest = embed.join(name);
            if dll_usable(&dest) {
                continue;
            }
            let src = src_dir.join(name);
            if dll_usable(&src) {
                fs::copy(&src, &dest)
                    .map_err(|e| format!("failed to copy {name} into python_embeded: {e}"))?;
            }
        }
        Ok(())
    }

    fn copy_runtime_from_host_exe_dir(embed: &Path) -> Result<(), String> {
        let exe = env::current_exe().map_err(|e| e.to_string())?;
        let Some(dir) = exe.parent() else {
            return Ok(());
        };
        let _ = copy_named_runtime_from_dir(embed, dir, BUNDLED_RUNTIME_DLLS);
        Ok(())
    }

    fn download_vc_redist(app: &AppHandle) -> Result<PathBuf, String> {
        let dest = crate::app_paths::app_data_dir(app)?
            .join("downloads")
            .join("vc_redist.x64.exe");
        // A copy from an earlier run is reused only while it is the pinned build; any
        // other file there is deleted by the check and downloaded again.
        if !(dest.is_file() && download::check_sha256(&dest, VC_REDIST_X64.sha256).is_ok()) {
            download::download_file(app, VC_REDIST_X64.url, &dest, Some(VC_REDIST_X64.sha256))?;
        }
        Ok(dest)
    }

    /// Right before it runs: the installer is still the pinned build (deleted otherwise)
    /// and carries a valid signature from Microsoft.
    fn check_installer(installer: &Path) -> Result<(), String> {
        download::check_sha256(installer, VC_REDIST_X64.sha256)?;
        crate::authenticode::check_publisher(installer, VC_REDIST_PUBLISHER)
    }

    fn install_vc_redist_quiet(installer: &Path, timeout: Duration) -> Result<(), String> {
        check_installer(installer)?;
        let mut cmd = process_cmd::new(installer);
        cmd.args(["/install", "/quiet", "/norestart"]);
        let output = process_cmd::output_timed(cmd, timeout)
            .map_err(|e| format!("VC redist installer did not finish: {e}"))?;
        let code = output.status.code().unwrap_or(-1);
        if matches!(code, 0 | 1638 | 3010) {
            Ok(())
        } else {
            Err(format!("VC redist installer exit {code}"))
        }
    }

    fn unblock_runtime_dlls(embed: &Path) {
        for name in BUNDLED_RUNTIME_DLLS {
            let path = embed.join(name);
            if !path.is_file() {
                continue;
            }
            let mut ads = path.as_os_str().to_owned();
            ads.push(":Zone.Identifier");
            let _ = fs::remove_file(Path::new(&ads));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn bundled_dlls_meet_min_size() {
            assert!(BUNDLED_VCRUNTIME140.len() as u64 >= MIN_DLL_BYTES);
            assert!(BUNDLED_VCRUNTIME140_1.len() as u64 >= MIN_DLL_BYTES);
            assert!(BUNDLED_MSVCP140.len() as u64 >= MIN_DLL_BYTES);
            assert!(BUNDLED_MSVCP140_1.len() as u64 >= MIN_DLL_BYTES);
            assert!(BUNDLED_MSVCP140_2.len() as u64 >= MIN_DLL_BYTES);
            assert!(BUNDLED_CONCRT140.len() as u64 >= MIN_DLL_BYTES);
            assert!(BUNDLED_VCOMP140.len() as u64 >= MIN_DLL_BYTES);
        }

        #[test]
        fn write_bundled_replaces_a_mismatched_runtime() {
            let root = std::env::temp_dir().join(format!(
                "oga_vc_bundle_match_{}",
                uuid::Uuid::new_v4().simple()
            ));
            fs::create_dir_all(&root).unwrap();
            // Python's own, older vcruntime140.dll: big enough to look usable, but not ours.
            fs::write(
                root.join("vcruntime140.dll"),
                vec![7u8; MIN_DLL_BYTES as usize],
            )
            .unwrap();
            write_bundled_runtime_dlls(&root).unwrap();
            for (name, bytes) in bundled_runtime_files() {
                assert_eq!(fs::read(root.join(name)).unwrap(), bytes, "{name} is ours");
            }
            let _ = fs::remove_dir_all(&root);
        }

        #[test]
        fn installer_that_is_not_the_pinned_build_is_deleted_not_run() {
            let root = std::env::temp_dir()
                .join(format!("oga_vc_check_{}", uuid::Uuid::new_v4().simple()));
            fs::create_dir_all(&root).unwrap();
            // A real Microsoft-signed file, but not the pinned installer: the hash stops it
            // before the signature is even looked at.
            let installer = root.join("vc_redist.x64.exe");
            fs::write(&installer, BUNDLED_VCRUNTIME140).unwrap();
            let err = check_installer(&installer).unwrap_err();
            assert!(err.contains("checksum mismatch"), "{err}");
            assert!(
                !installer.exists(),
                "a mismatched installer must not stay around"
            );
            let _ = fs::remove_dir_all(&root);
        }

        #[test]
        fn write_bundled_creates_app_local_vcruntime() {
            let root =
                std::env::temp_dir().join(format!("oga_vc_bundle_test_{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            write_bundled_runtime_dlls(&root).unwrap();
            assert!(has_app_local_vcruntime(&root));
            let _ = fs::remove_dir_all(&root);
        }
    }
}
