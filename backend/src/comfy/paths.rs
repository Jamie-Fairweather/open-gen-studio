use crate::gpu::PortableKind;
use crate::pins::{COMFY_PINNED_VERSION, COMFY_PIN_MARKER};
use crate::process_cmd;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

pub const ENGINE: &str = "comfyui";

/// What a `runtimes://progress` event reports about installing or running ComfyUI. How an
/// install job ended (done, failed, cancelled) is not here: the runtime row sends that on
/// `catalog://progress`, like every other Catalog row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum RuntimeStage {
    /// Unpacking (or re-unpacking) the portable.
    Extract,
    /// Writing model paths and restoring custom nodes.
    Configure,
    /// Getting the portable's Python ready for pip (the Visual C++ runtime, pip, torch
    /// constraints). Installs no packages.
    PythonDeps,
    /// Starting ComfyUI (or repairing it before a start).
    Start,
    /// ComfyUI answered and is ready for jobs.
    Ready,
    /// ComfyUI stopped by itself after it was running; `message` ends with its log tail.
    Exited,
    /// A start failed, or an install could not be queued; `message` says why.
    Error,
    /// The install goes on, but something needs the user's attention (e.g. custom nodes that
    /// could not be put back, and where they are kept); `message` says what.
    Warning,
}

/// `runtimes://progress` payload: ComfyUI install ticks and start / stop status, for the
/// ComfyUI card's status line.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "runtimes://progress")]
#[serde(rename_all = "camelCase")]
pub struct RuntimeProgress {
    /// Runtime engine (`comfyui`).
    pub engine: String,
    /// What happened.
    pub stage: RuntimeStage,
    /// Status line for the ComfyUI card.
    pub message: String,
}

/// How to reach the ComfyUI this app spawned, and how to tell it apart from any other ComfyUI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComfyInstance {
    /// Free local port picked for this launch. Never a fixed one like 8188, which the user's own
    /// ComfyUI (or the other build of this app) may already hold.
    pub port: u16,
    /// The `--input-directory` value it was started with. `/system_stats` echoes the command line
    /// back in `argv`, so only a server reporting this path (our install folder) is ours.
    pub input_dir: String,
}

/// The ComfyUI process this app spawned, behind `AppState.processes`. Only `comfy::process`
/// changes it.
#[derive(Default)]
pub struct ProcessState {
    pub child: Option<Child>,
    /// Kill-on-close Job Object holding `child` and everything it starts, so ComfyUI dies with
    /// the app even when the app crashes.
    pub job: Option<super::os_process::ComfyJob>,
    /// Set while `child` is the ComfyUI we spawned. Every caller reads the port from here,
    /// never from the database.
    pub instance: Option<ComfyInstance>,
    /// Portable root of the last spawn, kept after it exits: its log, PID file and torch probe
    /// marker live there.
    pub root: Option<PathBuf>,
    /// How the last child ended, recorded when it is found exited.
    pub last_exit: Option<ExitStatus>,
    /// The start token a watcher thread already follows, so two starts that share one spawn
    /// don't both watch it.
    pub watched_token: Option<u64>,
    /// Bumped by every spawn and every stop. A health thread holding an older token is stale
    /// and must not change status or stop the process.
    pub start_token: u64,
    /// Bumped only by a stop. A start still in its preflight compares it with the value its
    /// caller saw, so a Stop pressed mid-preflight keeps ComfyUI from being spawned.
    pub stops: u64,
    /// The custom-node change count (`comfy::process::mark_nodes_changed`) when `child` was
    /// spawned. ComfyUI loads custom nodes only when it starts, so a higher count since then
    /// means it has to restart before it can run them.
    pub nodes_seen: u64,
    /// The saved launch options `child` was spawned with (`comfy::launch`). Different saved
    /// options mean it has to restart before they apply.
    pub launch: super::LaunchOptions,
}

pub(crate) fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub(crate) fn emit_progress(app: &AppHandle, stage: RuntimeStage, message: &str) {
    use tauri_specta::Event;
    let _ = RuntimeProgress {
        engine: ENGINE.into(),
        stage,
        message: message.into(),
    }
    .emit(app);
}

/// Pin marker body: `{version}|{portable_kind}` e.g. `v0.28.0|nvidia_cu126`.
pub fn pin_marker_value(portable_kind: &str) -> String {
    format!("{COMFY_PINNED_VERSION}|{portable_kind}")
}

pub fn read_pin_marker(root: &Path) -> Option<String> {
    fs::read_to_string(root.join(COMFY_PIN_MARKER))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// GPU build extracted at `root`: the kind half of its pin marker (`None` when unreadable).
pub fn installed_portable_kind(root: &Path) -> Option<PortableKind> {
    read_pin_marker(root).and_then(|m| m.rsplit_once('|').and_then(|(_, k)| PortableKind::parse(k)))
}

pub(crate) fn write_pin_marker(root: &Path, portable_kind: &str) -> Result<(), String> {
    fs::write(root.join(COMFY_PIN_MARKER), pin_marker_value(portable_kind))
        .map_err(|e| e.to_string())
}

/// True when the extract looks ready and matches the app's Comfy pin + portable kind.
pub fn portable_pin_matches(root: &Path, portable_kind: &str) -> bool {
    portable_ready(root)
        && read_pin_marker(root).as_deref() == Some(pin_marker_value(portable_kind).as_str())
}

pub fn runtimes_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?
        .join("runtimes")
        .join(ENGINE))
}

pub fn models_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join("models"))
}

pub(crate) fn looks_like_portable_root(path: &Path) -> bool {
    path.join("python_embeded").is_dir() && path.join("ComfyUI").is_dir()
}

pub(crate) fn portable_ready(path: &Path) -> bool {
    portable_python_exe(path).is_ok() && path.join("ComfyUI").join("main.py").is_file()
}

/// `python_embeded/python.exe` after verifying the **exact** `python3XX.dll` it imports.
/// Incomplete 7z extracts often leave the `.exe` (sorted earlier) without that DLL.
pub fn portable_python_exe(root: &Path) -> Result<PathBuf, String> {
    let embed = root.join("python_embeded");
    let python = embed.join("python.exe");
    if !python.is_file() {
        return Err("ComfyUI portable python.exe missing".into());
    }
    let exe_len = fs::metadata(&python).map(|m| m.len()).unwrap_or(0);
    if exe_len < 10_000 {
        return Err(format!(
            "ComfyUI portable python.exe looks invalid ({exe_len} bytes) at {}",
            python.display()
        ));
    }
    let required = required_python_dll_name(&python).ok_or_else(|| {
        format!(
            "could not determine python3XX.dll required by {}",
            python.display()
        )
    })?;
    let dll = embed.join(&required);
    if !dll_usable(&dll, 1_000_000) {
        return Err(format!(
            "ComfyUI portable is missing {required} next to {} \
(incomplete extract or antivirus quarantine). Found: {}. Reinstall ComfyUI from Settings.",
            embed.display(),
            list_python_dlls(&embed)
        ));
    }
    // Ensure the loader can open the file (not just that the directory entry exists).
    if fs::File::open(&dll).is_err() {
        return Err(format!(
            "ComfyUI portable {required} exists but cannot be opened (locked or quarantined) in {}",
            embed.display()
        ));
    }
    // Canonicalize so CreateProcess uses the real path under MSIX path virtualization.
    Ok(fs::canonicalize(&python).unwrap_or(python))
}

fn list_python_dlls(embed: &Path) -> String {
    let Ok(entries) = fs::read_dir(embed) else {
        return "(unreadable)".into();
    };
    let mut parts = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if !(lower.starts_with("python") && lower.ends_with(".dll")) {
            continue;
        }
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        parts.push(format!("{name} ({len} bytes)"));
    }
    if parts.is_empty() {
        "(none)".into()
    } else {
        parts.join(", ")
    }
}

/// Read `python.exe` bytes for an imported `python3XX.dll` name (PE import string).
fn required_python_dll_name(python_exe: &Path) -> Option<String> {
    const CANDIDATES: &[&str] = &[
        "python313.dll",
        "python312.dll",
        "python311.dll",
        "python310.dll",
        "python39.dll",
    ];
    let bytes = fs::read(python_exe).ok()?;
    for name in CANDIDATES {
        if bytes_contains_ignore_ascii_case(&bytes, name.as_bytes()) {
            return Some((*name).to_string());
        }
    }
    None
}

fn bytes_contains_ignore_ascii_case(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

fn dll_usable(path: &Path, min_bytes: u64) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && m.len() >= min_bytes)
        .unwrap_or(false)
}

/// Copy a requirements file into `python_embeded` so unpackaged `pip` can open it.
///
/// Under MSIX, the host may see files via AppData redirection while child
/// `python.exe` opens the literal Roaming path and gets ENOENT.
///
/// The staged copy has torch / torchvision / torchaudio / numpy lines commented out:
/// the portable owns those (see `pip_guard`), and PyPI would only offer CPU torch.
pub fn stage_requirements_for_pip(root: &Path, reqs: &Path) -> Result<PathBuf, String> {
    if !reqs.is_file() {
        return Err(format!("requirements file missing: {}", reqs.display()));
    }
    let root = process_portable_root(root);
    let embed = root.join("python_embeded");
    if !embed.is_dir() {
        return Err("python_embeded missing - cannot stage requirements".into());
    }
    let staged = embed.join(".oga_staged_requirements.txt");
    let bytes = fs::read(reqs).map_err(|e| format!("failed to read {}: {e}", reqs.display()))?;
    let filtered =
        super::pip_guard::strip_portable_owned_requirements(&String::from_utf8_lossy(&bytes));
    fs::write(&staged, filtered)
        .map_err(|e| format!("failed to stage requirements into python_embeded: {e}"))?;
    // Prefer the short (junction) path string for pip -r; do not expand junctions.
    Ok(staged)
}

/// True when pip writes under `site-packages` would exceed classic Windows MAX_PATH (260).
/// Common under MSIX (`Packages\…\LocalCache\Roaming\…`).
pub fn path_too_long_for_pip(root: &Path) -> bool {
    let probe = root
        .join("python_embeded")
        .join("Lib")
        .join("site-packages")
        .join("antlr4_python3_runtime-4.9.3.dist-info")
        .join("INSTALLERxxxxxxxx.tmp");
    path_len_chars(&probe) >= 260
}

/// Path length the way MAX_PATH counts it: UTF-16 units on Windows, not UTF-8 bytes
/// (a profile name like `José` or `山田` would otherwise look longer than it is).
fn path_len_chars(path: &Path) -> usize {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        path.as_os_str().encode_wide().count()
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().chars().count()
    }
}

/// The real on-disk portable root behind `root`.
///
/// A pure lookup: it follows the junction install may have left at
/// `{runtimes}/portable` (when the portable was unpacked into a short folder because
/// the data root is too deep for pip) and never moves, creates or deletes anything.
/// Where the portable lives is decided once, at install time.
pub fn process_portable_root(root: &Path) -> PathBuf {
    fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf())
}

/// Spawn helper: canonical python.exe, cwd = portable root, PATH includes embed + Scripts.
pub fn command_portable_python(root: &Path) -> Result<Command, String> {
    let root = process_portable_root(root);
    let python = portable_python_exe(&root)?;
    // Re-stat immediately before spawn — AV can quarantine between earlier checks.
    let required = required_python_dll_name(&python)
        .ok_or_else(|| "python.exe missing python3XX.dll import string before spawn".to_string())?;
    let embed = python
        .parent()
        .ok_or_else(|| "invalid python_embeded path".to_string())?
        .to_path_buf();
    let dll = embed.join(&required);
    if !dll_usable(&dll, 1_000_000) {
        return Err(format!(
            "{required} disappeared from {} (antivirus quarantine?). Reinstall ComfyUI.",
            embed.display()
        ));
    }
    unblock_embedded_python(&root);
    // `process_portable_root` returns the real directory behind any junction.
    let cwd = root.clone();
    let mut cmd = process_cmd::new(&python);
    // Official portable .bat uses portable root as cwd (ComfyUI\… relative paths).
    cmd.current_dir(&cwd);
    apply_portable_path_env(&mut cmd, &root);
    cmd.env("PYTHONNOUSERSITE", "1");
    cmd.env("PYTHONHOME", &embed);
    // UTF-8 output on every system code page, so errors we read back are never mangled.
    cmd.env("PYTHONUTF8", "1");
    Ok(cmd)
}

/// PATH dirs so python.exe / torch can resolve VC++ and CUDA companion DLLs.
pub fn portable_runtime_path_dirs(root: &Path) -> Vec<PathBuf> {
    let embed = root.join("python_embeded");
    let mut dirs = vec![embed.clone(), embed.join("Scripts")];
    let torch_lib = embed
        .join("Lib")
        .join("site-packages")
        .join("torch")
        .join("lib");
    if torch_lib.is_dir() {
        dirs.push(torch_lib);
    }
    let library_bin = embed.join("Library").join("bin");
    if library_bin.is_dir() {
        dirs.push(library_bin);
    }
    dirs
}

pub fn apply_portable_path_env(cmd: &mut Command, root: &Path) {
    let dirs = portable_runtime_path_dirs(root);
    let mut new_path = OsString::new();
    for dir in &dirs {
        if dir.is_dir() {
            new_path.push(dir);
            new_path.push(";");
        }
    }
    if let Some(old) = env::var_os("PATH") {
        new_path.push(old);
    }
    cmd.env("PATH", new_path);
}

/// Clear Mark-of-the-Web on embed + torch binaries so Windows will load them.
pub fn unblock_embedded_python(root: &Path) {
    #[cfg(windows)]
    {
        let embed = root.join("python_embeded");
        unblock_dir_shallow(&embed);
        unblock_dir_shallow(&embed.join("Scripts"));
        // Torch/CUDA DLLs often keep Zone.Identifier after extract — WinError 126.
        unblock_dir_shallow(
            &embed
                .join("Lib")
                .join("site-packages")
                .join("torch")
                .join("lib"),
        );
        unblock_dir_shallow(&embed.join("Library").join("bin"));
    }
    #[cfg(not(windows))]
    {
        let _ = root;
    }
}

#[cfg(windows)]
fn unblock_dir_shallow(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
            continue;
        };
        let ext = ext.to_ascii_lowercase();
        if matches!(ext.as_str(), "dll" | "exe" | "pyd") {
            let mut ads = path.as_os_str().to_owned();
            ads.push(":Zone.Identifier");
            let _ = fs::remove_file(Path::new(&ads));
        }
    }
}

pub fn find_portable_root(extract_dir: &Path) -> Result<PathBuf, String> {
    if looks_like_portable_root(extract_dir) {
        return Ok(extract_dir.to_path_buf());
    }
    let entries = fs::read_dir(extract_dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && looks_like_portable_root(&path) {
            return Ok(path);
        }
    }
    Err("extracted archive does not look like ComfyUI portable".into())
}

/// Portable tree Comfy `start` loads.
///
/// `install_path` is the runtime-row path (may be a short `%USERPROFILE%\.ogs\cui-…`
/// tree when the data root is too deep for pip). `{runtimes}/portable` is the extract hint. Extensions must
/// install into the same tree `start` uses, or Comfy returns `missing_node_type`.
pub fn live_portable_root(
    install_path: Option<&Path>,
    runtimes_dir: &Path,
) -> Result<PathBuf, String> {
    if let Some(p) = install_path {
        if p.join("ComfyUI").join("main.py").is_file() {
            return Ok(process_portable_root(p));
        }
    }
    let found = find_portable_root(&runtimes_dir.join("portable"))?;
    Ok(process_portable_root(&found))
}

pub fn live_portable_root_for_app(app: &AppHandle) -> Result<PathBuf, String> {
    let install = runtime_install_path(app);
    live_portable_root(install.as_deref(), &runtimes_dir(app)?)
}

fn runtime_install_path(app: &AppHandle) -> Option<PathBuf> {
    let state = app.try_state::<crate::commands::AppState>()?;
    let db = state.db.lock().ok()?;
    let rt = db.get_runtime_by_engine(ENGINE).ok()??;
    if rt.install_path.is_empty() {
        None
    } else {
        Some(PathBuf::from(rt.install_path))
    }
}

pub(crate) fn write_extra_model_paths(portable_root: &Path, models: &Path) -> Result<(), String> {
    fs::create_dir_all(models).map_err(|e| e.to_string())?;
    for sub in [
        "checkpoints",
        "loras",
        "vae",
        "diffusion_models",
        "text_encoders",
        "clip",
        "clip_vision",
        "controlnet",
        "style_models",
        "ipadapter",
        "embeddings",
        "upscale_models",
        "LLM",
    ] {
        fs::create_dir_all(models.join(sub)).map_err(|e| e.to_string())?;
    }

    // Unpackaged Comfy must see the real disk path. Under MSIX, `AppData\Roaming\…`
    // is a virtualized view — the files live in `Packages\…\LocalCache\…`.
    let models_real = crate::app_paths::path_visible_outside_msix(models);
    let models_posix = models_real.to_string_lossy().replace('\\', "/");
    let yaml = format!(
        r#"# Managed by Open Gen Studio - shared model library
open_gen_studio:
  base_path: "{models_posix}"
  is_default: true
  checkpoints: checkpoints
  loras: loras
  vae: vae
  diffusion_models: diffusion_models
  text_encoders: text_encoders
  clip: clip
  clip_vision: clip_vision
  controlnet: controlnet
  style_models: style_models
  ipadapter: ipadapter
  embeddings: embeddings
  upscale_models: upscale_models
  LLM: LLM
"#
    );
    let path = portable_root.join("ComfyUI").join("extra_model_paths.yaml");
    let mut file = fs::File::create(path).map_err(|e| e.to_string())?;
    file.write_all(yaml.as_bytes()).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn python_dll_import_is_found_whatever_its_case() {
        let exe = b"MZ\0\0...KERNEL32.dll\0PYTHON312.DLL\0VCRUNTIME140.dll";
        assert!(bytes_contains_ignore_ascii_case(exe, b"python312.dll"));
        assert!(!bytes_contains_ignore_ascii_case(exe, b"python313.dll"));
        // Too short to hold the name, or an empty name, is never a match.
        assert!(!bytes_contains_ignore_ascii_case(
            b"python3",
            b"python312.dll"
        ));
        assert!(!bytes_contains_ignore_ascii_case(exe, b""));
    }

    #[test]
    fn installed_kind_comes_from_the_pin_marker() {
        let root = std::env::temp_dir().join(format!("ogs_pin_kind_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        assert_eq!(installed_portable_kind(&root), None);

        write_pin_marker(&root, PortableKind::NvidiaCu126.as_str()).unwrap();
        assert_eq!(
            installed_portable_kind(&root),
            Some(PortableKind::NvidiaCu126)
        );
        write_pin_marker(&root, PortableKind::NvidiaModern.as_str()).unwrap();
        assert_eq!(
            installed_portable_kind(&root),
            Some(PortableKind::NvidiaModern)
        );

        // A marker from before kinds were recorded has no kind half.
        fs::write(root.join(COMFY_PIN_MARKER), "v0.3.0").unwrap();
        assert_eq!(installed_portable_kind(&root), None);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn portable_python_requires_exact_imported_dll() {
        let root = std::env::temp_dir().join(format!("oga_py_dll_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let embed = root.join("python_embeded");
        fs::create_dir_all(&embed).unwrap();
        fs::create_dir_all(root.join("ComfyUI")).unwrap();
        fs::write(root.join("ComfyUI").join("main.py"), b"#").unwrap();

        // Tiny stub exe — rejected.
        fs::write(embed.join("python.exe"), vec![0u8; 100]).unwrap();
        assert!(portable_python_exe(&root).is_err());

        // Real-sized exe that imports python313.dll, but DLL missing — rejected.
        let mut exe = vec![0u8; 20_000];
        exe.extend_from_slice(b"python313.dll");
        fs::write(embed.join("python.exe"), &exe).unwrap();
        assert!(portable_python_exe(&root).is_err());
        assert!(!portable_ready(&root));

        // Wrong large DLL (312) while exe wants 313 — still rejected.
        let mut wrong = fs::File::create(embed.join("python312.dll")).unwrap();
        wrong.write_all(&vec![0u8; 1_500_000]).unwrap();
        assert!(portable_python_exe(&root).is_err());

        // Matching python313.dll — accepted.
        let mut dll = fs::File::create(embed.join("python313.dll")).unwrap();
        dll.write_all(&vec![0u8; 1_500_000]).unwrap();
        assert!(portable_python_exe(&root).is_ok());
        assert!(portable_ready(&root));

        let _ = fs::remove_dir_all(&root);
    }

    fn fake_portable(dir: &Path) {
        fs::create_dir_all(dir.join("python_embeded")).unwrap();
        fs::create_dir_all(dir.join("ComfyUI").join("custom_nodes")).unwrap();
        fs::write(dir.join("ComfyUI").join("main.py"), b"#").unwrap();
    }

    #[test]
    fn extensions_install_into_the_tree_comfy_starts() {
        // Other-machine symptom: /prompt 400 missing_node_type UltimateSDUpscale.
        // Ensure wrote the pack under runtimes/portable; start loaded .ogs\cui.
        let root = std::env::temp_dir().join(format!(
            "oga_ext_roots_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let runtimes = root.join("runtimes").join("comfyui");
        let extract = runtimes.join("portable");
        let start_tree = root.join("ogs-cui");
        fake_portable(&extract);
        fake_portable(&start_tree);
        fs::create_dir_all(
            extract
                .join("ComfyUI")
                .join("custom_nodes")
                .join("ComfyUI_UltimateSDUpscale"),
        )
        .unwrap();

        let live = live_portable_root(Some(&start_tree), &runtimes).unwrap();
        let start = process_portable_root(&start_tree);
        assert_eq!(
            live,
            start,
            "extensions must install into the tree Comfy start() loads (got {}, start {})",
            live.display(),
            start.display()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn live_portable_falls_back_to_extract_without_install_path() {
        let root = std::env::temp_dir().join(format!(
            "oga_ext_fallback_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&root);
        let runtimes = root.join("runtimes").join("comfyui");
        fake_portable(&runtimes.join("portable"));
        let live = live_portable_root(None, &runtimes).unwrap();
        let expected = process_portable_root(&runtimes.join("portable"));
        assert_eq!(live, expected);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn pip_path_length_counts_characters_not_bytes() {
        // ~100 two-byte characters: well under 260 characters, over 260 UTF-8 bytes.
        let accented = Path::new("C:\\").join("é".repeat(100));
        assert!(accented.to_string_lossy().len() + 95 > 260);
        assert!(!path_too_long_for_pip(&accented));

        assert!(path_too_long_for_pip(
            &Path::new("C:\\").join("a".repeat(170))
        ));
    }

    #[test]
    fn resolving_a_long_portable_root_moves_nothing() {
        let root = std::env::temp_dir()
            .join(format!("oga_pure_root_{}", std::process::id()))
            .join("d".repeat(200));
        let _ = fs::remove_dir_all(root.parent().unwrap());
        fake_portable(&root);
        assert!(path_too_long_for_pip(&root));

        let resolved = process_portable_root(&root);

        assert_eq!(resolved, fs::canonicalize(&root).unwrap());
        assert!(root.join("ComfyUI").join("main.py").is_file());
        assert!(
            fs::symlink_metadata(&root).unwrap().is_dir(),
            "left in place"
        );
        let _ = fs::remove_dir_all(root.parent().unwrap());
    }

    #[test]
    fn extra_model_paths_quotes_canonical_base() {
        let root = std::env::temp_dir().join(format!("oga_extra_paths_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let portable = root.join("portable");
        fs::create_dir_all(portable.join("ComfyUI")).unwrap();
        let models = root.join("Open Gen Studio").join("models");
        write_extra_model_paths(&portable, &models).unwrap();
        let yaml =
            fs::read_to_string(portable.join("ComfyUI").join("extra_model_paths.yaml")).unwrap();
        assert!(yaml.contains("base_path: \""), "{yaml}");
        assert!(yaml.contains("checkpoints: checkpoints"), "{yaml}");
        // Every folder a catalog style reference or ControlNet file goes in.
        for folder in [
            crate::recipe::CONTROLNET_MODELS_DIR,
            crate::control_models::IPADAPTER_MODELS_DIR,
            crate::control_models::STYLE_MODELS_DIR,
            crate::control_models::CLIP_VISION_MODELS_DIR,
        ] {
            assert!(yaml.contains(&format!("  {folder}: {folder}\n")), "{yaml}");
            assert!(models.join(folder).is_dir(), "{folder}");
        }
        let _ = fs::remove_dir_all(&root);
    }
}
