use std::fs;
use std::path::{Path, PathBuf};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};

/// Resolve the Official blueprints directory (bundled resources, with repo fallback in dev).
pub fn official_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let mut candidates: Vec<PathBuf> = Vec::new();

    // In dev, prefer the live repo folder so newly added files (e.g. thumbnail.png)
    // show up without waiting for Tauri to re-copy bundled resources into target/.
    #[cfg(debug_assertions)]
    {
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("content")
                .join("blueprints"),
        );
    }

    for rel in ["blueprints", "_up_/blueprints"] {
        if let Ok(p) = app.path().resolve(rel, BaseDirectory::Resource) {
            candidates.push(p);
        }
    }
    if let Ok(resource) = app.path().resource_dir() {
        candidates.push(resource.join("_up_").join("blueprints"));
        candidates.push(resource.join("blueprints"));
    }

    // Intentionally no release fallback to CARGO_MANIFEST_DIR — that path only
    // exists on the build machine and masked empty Store packages in certification.

    for path in candidates {
        if path.is_dir() {
            return Ok(path);
        }
    }
    Err("Official blueprints directory not found".into())
}

/// User-created blueprints live under app data - never under Official.
pub fn user_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = crate::app_paths::app_data_dir(app)?
        .join("blueprints")
        .join("user");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub(crate) fn validate_blueprint_id(blueprint_id: &str) -> Result<(), String> {
    if blueprint_id.is_empty()
        || blueprint_id.contains("..")
        || blueprint_id.contains('/')
        || blueprint_id.contains('\\')
        || !blueprint_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(
            "invalid blueprint id (use lowercase letters, numbers, hyphen, underscore)".into(),
        );
    }
    Ok(())
}

// A Mine Blueprint keeps the plain id and a shadowed Official copy is `official@<id>`.
// LoRA packs use the same references, so the helpers live with the shared pack rules.
pub(crate) use crate::user_packs::{official_ref, split_ref};

pub fn open_user_blueprints_dir(app: &AppHandle) -> Result<String, String> {
    let dir = user_dir(app)?;
    open_dir_in_os(&dir)?;
    Ok(path_for_asset_protocol(dir))
}

pub(crate) fn open_dir_in_os(dir: &Path) -> Result<(), String> {
    open_path_in_os(dir)
}

/// Open a directory, or reveal a file in the OS file manager.
pub(crate) fn open_path_in_os(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        // Straight to the Shell API rather than `explorer.exe <args>`: Rust quotes an
        // argument that has a space in it, Explorer's own command-line parser rejects
        // `"/select,C:\...\Open Gen Studio\..."`, and it then opens Documents instead.
        let target = shell_path(path);
        if path.is_file() {
            windows_shell::reveal_file(&target)?;
        } else {
            windows_shell::open_folder(&target)?;
        }
    }
    #[cfg(target_os = "macos")]
    {
        if path.is_file() {
            crate::process_cmd::new("open")
                .args(["-R", &path.display().to_string()])
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            crate::process_cmd::new("open")
                .arg(path)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    #[cfg(target_os = "linux")]
    {
        let target = if path.is_file() {
            path.parent().unwrap_or(path)
        } else {
            path
        };
        crate::process_cmd::new("xdg-open")
            .arg(target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The path the Windows shell gets for `path`.
///
/// The shell does not understand `\\?\` paths (what `canonicalize` returns, e.g. for
/// gallery images), so the prefix is dropped; `\\?\UNC\server\share` becomes
/// `\\server\share`. `/` becomes `\`: `SHParseDisplayName` does not find a path written
/// with forward slashes (e.g. a library folder saved as `D:/Open Gen Studio`), and `/`
/// can never be part of a Windows file name.
#[cfg(any(windows, test))]
fn shell_path(path: &Path) -> PathBuf {
    match path.to_str() {
        Some(s) => PathBuf::from(crate::app_paths::strip_verbatim_prefix(
            &s.replace('/', r"\"),
        )),
        None => path.to_path_buf(),
    }
}

/// Explorer through the Shell API, so paths are never parsed as a command line.
#[cfg(windows)]
mod windows_shell {
    use std::path::Path;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        ILFree, SHOpenFolderAndSelectItems, SHParseDisplayName, ShellExecuteW,
    };
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    /// COM in a single-threaded apartment on this thread while the guard lives; the
    /// shell calls below need it.
    struct ComApartment {
        initialized: bool,
    }

    impl ComApartment {
        fn enter() -> Self {
            // SAFETY: no reserved pointer; balanced by `CoUninitialize` in `drop`.
            let result =
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) };
            Self {
                initialized: result.is_ok(),
            }
        }
    }

    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.initialized {
                // SAFETY: pairs with the successful `CoInitializeEx` on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    /// The shell's ID for one file or folder, freed on drop.
    pub(super) struct ItemIdList(*mut ITEMIDLIST);

    impl ItemIdList {
        /// Look up `path` (a plain path, not `\\?\`); errors when it does not exist.
        pub(super) fn parse(path: &Path) -> Result<Self, String> {
            let name = HSTRING::from(path);
            let mut pidl = std::ptr::null_mut();
            // SAFETY: `name` is a NUL-terminated wide string that outlives the call, and
            // on success `pidl` holds a list we own (freed in `drop`).
            unsafe { SHParseDisplayName(&name, None, &mut pidl, 0, None) }
                .map_err(|e| format!("Windows could not find {}: {e}", path.display()))?;
            Ok(Self(pidl))
        }

        /// The raw list, valid while `self` lives.
        pub(super) fn as_ptr(&self) -> *const ITEMIDLIST {
            self.0
        }
    }

    impl Drop for ItemIdList {
        fn drop(&mut self) {
            // SAFETY: allocated by `SHParseDisplayName` and freed only here.
            unsafe { ILFree(Some(self.0)) };
        }
    }

    /// Open `file`'s folder in Explorer with `file` selected (an Explorer window
    /// already on that folder is reused).
    pub(super) fn reveal_file(file: &Path) -> Result<(), String> {
        let _com = ComApartment::enter();
        let item = ItemIdList::parse(file)?;
        // With no child items, the list names the one item to select in its folder.
        // SAFETY: `item` is a valid absolute ID list for the whole call.
        unsafe { SHOpenFolderAndSelectItems(item.as_ptr(), None, 0) }
            .map_err(|e| format!("could not show {} in Explorer: {e}", file.display()))
    }

    /// Open `dir` in Explorer (or whatever the user set to open folders).
    pub(super) fn open_folder(dir: &Path) -> Result<(), String> {
        // Only real folders: given a missing `dir`, `ShellExecuteW` could run `<dir>.exe`.
        if !dir.is_dir() {
            return Err(format!("folder not found: {}", dir.display()));
        }
        let _com = ComApartment::enter();
        let file = HSTRING::from(dir);
        // SAFETY: every string is a NUL-terminated wide string that outlives the call.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &file,
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        // Values above 32 mean success; anything else is an error code.
        let code = result.0 as isize;
        if code > 32 {
            Ok(())
        } else {
            Err(format!(
                "could not open {} in Explorer (error {code})",
                dir.display()
            ))
        }
    }
}

/// Normalize paths for `convertFileSrc` (strip Windows `\\?\` canonicalize prefix).
pub(crate) fn path_for_asset_protocol(path: PathBuf) -> String {
    let path = path.canonicalize().unwrap_or(path);
    crate::app_paths::strip_verbatim_prefix(&path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shell_gets_plain_paths_without_the_verbatim_prefix() {
        // Spaces stay as they are: the path is never put on a command line.
        assert_eq!(
            shell_path(Path::new(
                r"\\?\C:\Users\me\AppData\Local\Open Gen Studio\gallery\2026-12-04\a b.png"
            )),
            Path::new(r"C:\Users\me\AppData\Local\Open Gen Studio\gallery\2026-12-04\a b.png")
        );
        assert_eq!(
            shell_path(Path::new(r"\\?\D:\my library\gallery")),
            Path::new(r"D:\my library\gallery")
        );
        assert_eq!(
            shell_path(Path::new(r"\\?\UNC\nas\my share\gallery\x.png")),
            Path::new(r"\\nas\my share\gallery\x.png")
        );
        // Paths that never had the prefix pass through.
        assert_eq!(
            shell_path(Path::new(r"C:\logs\comfyui.log")),
            Path::new(r"C:\logs\comfyui.log")
        );
        assert_eq!(
            shell_path(Path::new(r"\\nas\share\gallery")),
            Path::new(r"\\nas\share\gallery")
        );
        // Forward slashes (a saved `D:/...` library joined with `\gallery`) turn into `\`.
        assert_eq!(
            shell_path(Path::new(r"D:/Open Gen Studio\gallery\a b.png")),
            Path::new(r"D:\Open Gen Studio\gallery\a b.png")
        );
    }

    /// A fresh folder under the temp dir whose name has spaces, like the default library.
    #[cfg(windows)]
    fn spaced_temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ogs reveal {name} {}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Open Gen Studio").join("gallery")).unwrap();
        dir
    }

    /// The shell finds a gallery file whose folder and name have spaces, given the
    /// verbatim path `canonicalize` returns: the exact item Explorer is asked to select.
    #[cfg(windows)]
    #[test]
    fn the_shell_finds_files_with_spaces_from_a_verbatim_path() {
        use windows::Win32::UI::Shell::SHGetPathFromIDListW;

        let dir = spaced_temp_dir("file");
        let file = dir.join("Open Gen Studio").join("gallery").join("a b.png");
        fs::write(&file, b"png").unwrap();
        let verbatim = file.canonicalize().unwrap();
        assert!(verbatim.to_string_lossy().starts_with(r"\\?\"));

        let item = windows_shell::ItemIdList::parse(&shell_path(&verbatim)).unwrap();
        let mut buf = [0u16; 260];
        // SAFETY: `item` is a valid ID list and `buf` holds MAX_PATH wide chars.
        assert!(unsafe { SHGetPathFromIDListW(item.as_ptr(), &mut buf) }.as_bool());
        let len = buf.iter().position(|&c| c == 0).unwrap();
        let resolved = PathBuf::from(String::from_utf16(&buf[..len]).unwrap());
        assert_eq!(resolved, shell_path(&verbatim));
        drop(item);

        // The same file written with forward slashes is found too.
        let forward = shell_path(&verbatim).to_string_lossy().replace('\\', "/");
        assert!(windows_shell::ItemIdList::parse(&shell_path(Path::new(&forward))).is_ok());
        let _ = fs::remove_dir_all(&dir);
    }

    /// A missing file or folder is a clear error, never a window on some default folder.
    #[cfg(windows)]
    #[test]
    fn missing_paths_are_errors_not_a_default_folder() {
        let dir = spaced_temp_dir("missing");
        let gallery = dir.join("Open Gen Studio").join("gallery");

        let err = windows_shell::reveal_file(&gallery.join("gone.png")).unwrap_err();
        assert!(err.contains("gone.png"), "{err}");
        let err = windows_shell::open_folder(&gallery.join("gone")).unwrap_err();
        assert!(err.starts_with("folder not found"), "{err}");
        // A missing path is not a file, so it takes the folder branch and is refused.
        assert!(open_path_in_os(&gallery.join("nope")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }
}
