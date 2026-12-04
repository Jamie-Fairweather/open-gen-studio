//! Keep third-party `pip install`s from replacing the portable's GPU PyTorch.
//!
//! The ComfyUI portable ships a GPU build of torch (CUDA on NVIDIA) plus the
//! torchvision / torchaudio / numpy it was built against. PyPI only has CPU torch
//! for Windows, so a custom node's bare `torch` line (worse with `--upgrade`) makes
//! pip swap the CUDA build for a CPU one and ComfyUI can no longer generate.
//!
//! Every pip run over requirements we don't own goes through three guards:
//! 1. [`super::paths::stage_requirements_for_pip`] comments out portable-owned lines,
//! 2. pip gets `-c` [`PipConstraints`] pinning those packages to the portable's versions,
//! 3. [`verify_torch_cuda`] proves `torch.cuda.is_available()` afterwards on NVIDIA.
//!
//! And every such run goes through [`run_pip_install`], which stops ComfyUI first and keeps
//! pip's output for the error.

use crate::gpu::PortableKind;
use crate::pins::{COMFY_PINNED_VERSION, PIP_CONSTRAINTS_FILE, PORTABLE_OWNED_PACKAGES};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

/// Prints one JSON line describing the torch build and whether CUDA works.
const TORCH_CUDA_PROBE: &str = "import json, torch; print(json.dumps({\
'version': str(torch.__version__), \
'cuda': torch.version.cuda, \
'available': bool(torch.cuda.is_available())}))";

/// The constraints file pip must honour, plus its content hash for deps markers.
#[derive(Debug, Clone)]
pub struct PipConstraints {
    /// Absolute path inside `python_embeded` (readable by unpackaged pip under MSIX).
    pub path: PathBuf,
    /// sha256 of the file; stored in deps markers so new constraints force a re-run.
    pub hash: String,
}

impl PipConstraints {
    /// Path as pip's `-c` argument.
    pub fn arg(&self) -> Result<&str, String> {
        self.path
            .to_str()
            .ok_or_else(|| "invalid pip constraints path".to_string())
    }

    fn marker_value(&self) -> String {
        format!("constraints-sha256={}", self.hash)
    }

    /// True when `marker` was written by a pip run under these exact constraints.
    ///
    /// Legacy `ok` markers (written by the old `--upgrade` runs that could swap torch)
    /// never match, so those installs re-run pip once under constraints + the CUDA check.
    pub fn marker_current(&self, marker: &Path) -> bool {
        fs::read_to_string(marker)
            .map(|s| s.trim() == self.marker_value())
            .unwrap_or(false)
    }

    /// Record that a deps step finished under these constraints.
    pub fn write_marker(&self, marker: &Path) -> Result<(), String> {
        fs::write(marker, self.marker_value()).map_err(|e| e.to_string())
    }
}

/// Lines of pip's output kept in an error message. The app log gets all of it.
const PIP_ERROR_LINES: usize = 20;

/// Run `pip install <args>` with the portable's Python to install `what`'s packages (e.g.
/// "SUPIR"), with ComfyUI stopped for the whole run ([`super::supervisor::stop_for_pip`]).
/// pip (and what it started) is killed when the job is paused or cancelled.
///
/// # Errors
/// ComfyUI couldn't be stopped, pip couldn't run or was stopped, or pip failed. A failure
/// ends with the last lines pip printed; the app log has its whole output.
pub fn run_pip_install(
    app: &AppHandle,
    root: &Path,
    what: &str,
    args: &[&str],
) -> Result<(), String> {
    let _comfy_stopped = super::supervisor::stop_for_pip(app)?;
    let mut cmd = super::paths::command_portable_python(root)?;
    cmd.args(["-s", "-m", "pip", "install", "--disable-pip-version-check"])
        .args(args);
    let output = crate::download::run_output(&mut cmd);
    // Even a failed or stopped run may have changed packages. Should anything have started
    // ComfyUI meanwhile (the Start button), the next job restarts it.
    super::process::mark_nodes_changed();
    let output = output.map_err(|e| format!("failed to run pip for {what}: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    log::error!(
        "pip install for {what} failed ({}):
{stdout}
{stderr}",
        output.status
    );
    Err(pip_failure_message(what, &stdout, &stderr))
}

/// The error for a failed pip run: the end of what it printed, where pip says why.
fn pip_failure_message(what: &str, stdout: &str, stderr: &str) -> String {
    // pip writes the reason (`ERROR: …`) to stderr; stdout only has the progress before it.
    let detail = if stderr.trim().is_empty() {
        stdout
    } else {
        stderr
    };
    let tail = crate::diagnostics::last_lines(detail.trim(), PIP_ERROR_LINES);
    if tail.is_empty() {
        format!("pip could not install the Python packages for {what} (it printed nothing)")
    } else {
        format!(
            "pip could not install the Python packages for {what}:
{tail}"
        )
    }
}

pub(super) fn site_packages(root: &Path) -> PathBuf {
    root.join("python_embeded")
        .join("Lib")
        .join("site-packages")
}

/// Portable kind actually extracted at `root` (pin marker), else the app's GPU choice.
pub(super) fn installed_kind(app: &AppHandle, root: &Path) -> Option<PortableKind> {
    super::paths::installed_portable_kind(root)
        .or_else(|| super::install::portable_kind_for_app(app).ok())
}

/// Load (or create from the portable's own packages) the pip constraints file.
///
/// Created the first time any pip step runs after an extract, before anything has
/// touched site-packages, so it captures the versions the pinned portable shipped.
///
/// # Errors
/// When `python_embeded` is missing, site-packages can't be read, or (on NVIDIA) torch
/// is already a CPU-only build — pinning that would lock the broken state in.
pub fn ensure_pip_constraints(app: &AppHandle, root: &Path) -> Result<PipConstraints, String> {
    let root = super::paths::process_portable_root(root);
    let embed = root.join("python_embeded");
    if !embed.is_dir() {
        return Err("python_embeded missing - cannot pin PyTorch for pip".into());
    }
    let path = embed.join(PIP_CONSTRAINTS_FILE);
    if !path.is_file() {
        if let Some(build) = installed_kind(app, &root).and_then(|k| cpu_build_on_nvidia(&root, k))
        {
            return Err(cpu_torch_message(&build.version));
        }
        let names: Vec<String> = fs::read_dir(site_packages(&root))
            .map_err(|e| format!("failed to read python_embeded site-packages: {e}"))?
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .collect();
        let source = super::paths::read_pin_marker(&root)
            .unwrap_or_else(|| COMFY_PINNED_VERSION.to_string());
        let body = constraints_from_dist_infos(&source, names.iter().map(String::as_str));
        fs::write(&path, body).map_err(|e| format!("failed to write pip constraints: {e}"))?;
    }
    let bytes = fs::read(&path).map_err(|e| format!("failed to read pip constraints: {e}"))?;
    Ok(PipConstraints {
        path,
        hash: format!("{:x}", Sha256::digest(&bytes)),
    })
}

/// True when the pip step that writes `marker` (under the portable at `root`) last ran
/// under the current constraints, so its packages are still installed.
///
/// Read-only, unlike [`ensure_pip_constraints`]: there are no constraints until a pip step
/// has run after the extract, and then no deps step can have finished either.
pub fn pip_deps_current(root: &Path, marker: &Path) -> bool {
    let path = super::paths::process_portable_root(root)
        .join("python_embeded")
        .join(PIP_CONSTRAINTS_FILE);
    let Ok(bytes) = fs::read(&path) else {
        return false;
    };
    PipConstraints {
        path,
        hash: format!("{:x}", Sha256::digest(&bytes)),
    }
    .marker_current(marker)
}

/// True when an NVIDIA portable's torch is a CPU-only build (pip replaced it).
///
/// Reads `torch/version.py` only — no Python spawn — so install planning can call it.
pub fn torch_replaced_by_cpu_build(root: &Path, kind: PortableKind) -> bool {
    cpu_build_on_nvidia(root, kind).is_some()
}

fn cpu_build_on_nvidia(root: &Path, kind: PortableKind) -> Option<TorchBuild> {
    if !kind.is_nvidia() {
        return None;
    }
    let src = fs::read_to_string(site_packages(root).join("torch").join("version.py")).ok()?;
    parse_torch_version_py(&src).filter(|b| b.cuda.is_none())
}

/// After a Python step on NVIDIA: `import torch` and require `torch.cuda.is_available()`.
///
/// # Errors
/// With an actionable message when torch won't import, is a CPU-only build, or is a
/// CUDA build that can't see the GPU (driver missing / too old).
pub fn verify_torch_cuda(app: &AppHandle, root: &Path) -> Result<(), String> {
    if !installed_kind(app, root).is_some_and(PortableKind::is_nvidia) {
        return Ok(());
    }
    // Same VC++ / DLL repair ComfyUI start uses, so a fixable DLL issue isn't fatal here.
    super::torch_probe::ensure_torch_imports(app, root)?;
    let output = crate::download::run_output(super::paths::command_portable_python(root)?.args([
        "-s",
        "-c",
        TORCH_CUDA_PROBE,
    ]))
    .map_err(|e| format!("failed to run the PyTorch CUDA check: {e}"))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = if stderr.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        return Err(format!(
            "PyTorch CUDA check failed, so ComfyUI can't use your NVIDIA GPU: {detail}"
        ));
    }
    let probe = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<TorchProbe>(line.trim()).ok())
        .ok_or_else(|| format!("PyTorch CUDA check gave no result: {}", stdout.trim()))?;
    match torch_cuda_problem(&probe) {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// What `torch/version.py` says about the installed build.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TorchBuild {
    version: String,
    /// `None` for CPU-only builds.
    cuda: Option<String>,
}

/// Parse `__version__` and `cuda` from torch's generated `version.py`.
fn parse_torch_version_py(src: &str) -> Option<TorchBuild> {
    let mut version = None;
    let mut cuda = None;
    for line in src.lines() {
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        // `cuda: Optional[str] = '13.0'` (annotated) or `cuda = None`.
        match lhs.split(':').next().unwrap_or_default().trim() {
            "__version__" => version = py_str_literal(rhs),
            "cuda" => cuda = py_str_literal(rhs),
            _ => {}
        }
    }
    Some(TorchBuild {
        version: version?,
        cuda,
    })
}

/// `'x'` / `"x"` → `Some(x)`; `None` or anything else → `None`.
fn py_str_literal(rhs: &str) -> Option<String> {
    let v = rhs.trim();
    v.strip_prefix('\'')
        .and_then(|s| s.strip_suffix('\''))
        .or_else(|| v.strip_prefix('"').and_then(|s| s.strip_suffix('"')))
        .map(str::to_string)
}

#[derive(Debug, Deserialize)]
struct TorchProbe {
    version: String,
    cuda: Option<String>,
    available: bool,
}

fn torch_cuda_problem(probe: &TorchProbe) -> Option<String> {
    match probe.cuda.as_deref() {
        None => Some(cpu_torch_message(&probe.version)),
        Some(cuda) if !probe.available => Some(format!(
            "PyTorch {} (CUDA {cuda}) is installed, but torch.cuda.is_available() is False, \
             so ComfyUI can't use your NVIDIA GPU. Update the NVIDIA driver (inside the VM \
             if you use one), restart the PC, then retry.",
            probe.version
        )),
        Some(_) => None,
    }
}

fn cpu_torch_message(version: &str) -> String {
    format!(
        "ComfyUI's PyTorch was replaced by a CPU-only build ({version}), so it can't use your \
         NVIDIA GPU. Use Settings → Reinstall ComfyUI to restore the CUDA build."
    )
}

/// PEP 503-style name for comparing requirement / dist-info names.
fn normalize_name(name: &str) -> String {
    name.trim().to_ascii_lowercase().replace(['-', '.'], "_")
}

fn is_portable_owned(name: &str) -> bool {
    let name = normalize_name(name);
    PORTABLE_OWNED_PACKAGES.iter().any(|p| *p == name)
}

/// Project name a requirements line installs (`None` for blanks, comments, options).
fn requirement_name(line: &str) -> Option<&str> {
    let t = line.trim_start_matches('\u{feff}').trim_start();
    if t.is_empty() || t.starts_with('#') || t.starts_with('-') {
        return None;
    }
    let end = t
        .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')))
        .unwrap_or(t.len());
    (end > 0).then(|| &t[..end])
}

/// Comment out requirement lines for packages the portable owns (torch & co).
///
/// The portable already provides them as a matched GPU set; any pin or bare name in a
/// custom node's file can only make pip fetch PyPI's CPU wheels.
pub(crate) fn strip_portable_owned_requirements(src: &str) -> String {
    let mut out = String::with_capacity(src.len() + 64);
    for line in src.lines() {
        if requirement_name(line).is_some_and(is_portable_owned) {
            out.push_str("# provided by the ComfyUI portable: ");
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Constraints body from site-packages entry names (`torch-2.9.0+cu130.dist-info`, …).
fn constraints_from_dist_infos<'a>(
    source: &str,
    entries: impl IntoIterator<Item = &'a str>,
) -> String {
    let mut pins: Vec<(usize, String)> = Vec::new();
    for entry in entries {
        let Some((name, version)) = entry
            .strip_suffix(".dist-info")
            .and_then(|stem| stem.split_once('-'))
        else {
            continue;
        };
        let name = normalize_name(name);
        if let Some(idx) = PORTABLE_OWNED_PACKAGES.iter().position(|p| *p == name) {
            pins.push((idx, format!("{}=={version}", PORTABLE_OWNED_PACKAGES[idx])));
        }
    }
    pins.sort();
    pins.dedup_by_key(|(idx, _)| *idx);
    let mut out = format!(
        "# Open Gen Studio: GPU stack shipped with ComfyUI {source}. Generated - do not edit.\n"
    );
    for (_, line) in pins {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn a_pip_failure_keeps_the_end_of_what_pip_said() {
        let stderr: String = (1..=30)
            .map(|i| {
                format!(
                    "line {i}
"
                )
            })
            .collect();
        let message = pip_failure_message(
            "SUPIR",
            "Collecting x
",
            &stderr,
        );
        assert!(message.starts_with(
            "pip could not install the Python packages for SUPIR:
"
        ));
        assert!(message.ends_with("line 30"), "{message}");
        assert!(message.contains(
            "line 11
"
        ));
        assert!(
            !message.contains(
                "line 10
"
            ),
            "only the last lines"
        );

        // Nothing on stderr: stdout is all there is.
        let message = pip_failure_message(
            "QwenVL",
            "ERROR: no matching dist
",
            "  ",
        );
        assert!(
            message.ends_with(
                ":
ERROR: no matching dist"
            ),
            "{message}"
        );

        assert_eq!(
            pip_failure_message("QwenVL", "", ""),
            "pip could not install the Python packages for QwenVL (it printed nothing)"
        );
    }

    const CUDA_VERSION_PY: &str = "from typing import Optional\n\n\
__all__ = ['__version__', 'debug', 'cuda', 'git_version', 'hip', 'xpu']\n\
__version__ = '2.9.0+cu130'\n\
debug = False\n\
cuda: Optional[str] = '13.0'\n\
git_version = 'abc'\n\
hip: Optional[str] = None\n";

    const CPU_VERSION_PY: &str = "__version__ = '2.15.0+cpu'\n\
debug = False\n\
cuda: Optional[str] = None\n\
hip: Optional[str] = None\n";

    fn temp_root(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ogs-pip-guard-{name}-{nanos}"));
        fs::create_dir_all(site_packages(&root).join("torch")).unwrap();
        root
    }

    #[test]
    fn parses_cuda_and_cpu_torch_builds() {
        assert_eq!(
            parse_torch_version_py(CUDA_VERSION_PY),
            Some(TorchBuild {
                version: "2.9.0+cu130".into(),
                cuda: Some("13.0".into()),
            })
        );
        assert_eq!(
            parse_torch_version_py(CPU_VERSION_PY),
            Some(TorchBuild {
                version: "2.15.0+cpu".into(),
                cuda: None,
            })
        );
        assert_eq!(parse_torch_version_py("cuda = '12.6'\n"), None);
    }

    #[test]
    fn detects_cpu_torch_only_on_nvidia_portables() {
        let root = temp_root("detect");
        let version_py = site_packages(&root).join("torch").join("version.py");
        fs::write(&version_py, CPU_VERSION_PY).unwrap();
        assert!(torch_replaced_by_cpu_build(
            &root,
            PortableKind::NvidiaModern
        ));
        assert!(torch_replaced_by_cpu_build(
            &root,
            PortableKind::NvidiaCu126
        ));
        assert!(!torch_replaced_by_cpu_build(&root, PortableKind::Amd));
        fs::write(&version_py, CUDA_VERSION_PY).unwrap();
        assert!(!torch_replaced_by_cpu_build(
            &root,
            PortableKind::NvidiaModern
        ));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn strips_portable_owned_requirements_only() {
        let src =
            "torch\nTorchVision>=0.20\ntorchaudio==2.1.0+cpu\nnumpy<2 ; python_version > \"3.8\"\n\
torch @ https://example.com/torch.whl\ntransformers\naccelerate>=0.20\nPillow\n\
# torch is needed\n\u{feff}torch\n--extra-index-url https://example.com\ntorchsde\n";
        let out = strip_portable_owned_requirements(src);
        let active: Vec<&str> = out
            .lines()
            .filter(|l| requirement_name(l).is_some())
            .collect();
        assert_eq!(
            active,
            ["transformers", "accelerate>=0.20", "Pillow", "torchsde"]
        );
        assert!(out.contains("# provided by the ComfyUI portable: torch\n"));
        assert!(out.contains("--extra-index-url https://example.com\n"));
    }

    #[test]
    fn constraints_pin_portable_versions_in_fixed_order() {
        let body = constraints_from_dist_infos(
            "v0.28.0|nvidia",
            [
                "numpy-2.2.6.dist-info",
                "transformers-4.57.1.dist-info",
                "torch-2.9.0+cu130.dist-info",
                "torchvision-0.24.0+cu130.dist-info",
                "torch",
                "torchsde-0.2.6.dist-info",
            ],
        );
        let lines: Vec<&str> = body.lines().filter(|l| !l.starts_with('#')).collect();
        assert_eq!(
            lines,
            [
                "torch==2.9.0+cu130",
                "torchvision==0.24.0+cu130",
                "numpy==2.2.6"
            ]
        );
        assert!(
            body.starts_with("# Open Gen Studio: GPU stack shipped with ComfyUI v0.28.0|nvidia.")
        );
    }

    #[test]
    fn deps_marker_matches_only_the_same_constraints() {
        let root = temp_root("marker");
        let marker = root.join(".oga_test_deps");
        let constraints = PipConstraints {
            path: root.join(PIP_CONSTRAINTS_FILE),
            hash: "aaa".into(),
        };
        assert!(!constraints.marker_current(&marker));
        fs::write(&marker, b"ok").unwrap();
        assert!(
            !constraints.marker_current(&marker),
            "legacy markers must force a re-check"
        );
        constraints.write_marker(&marker).unwrap();
        assert!(constraints.marker_current(&marker));
        let bumped = PipConstraints {
            hash: "bbb".into(),
            ..constraints
        };
        assert!(
            !bumped.marker_current(&marker),
            "new constraints must force a re-check"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn cuda_check_fails_for_cpu_build_and_unavailable_gpu() {
        let cpu = TorchProbe {
            version: "2.15.0+cpu".into(),
            cuda: None,
            available: false,
        };
        assert!(torch_cuda_problem(&cpu).unwrap().contains("CPU-only build"));
        let no_gpu = TorchProbe {
            version: "2.9.0+cu130".into(),
            cuda: Some("13.0".into()),
            available: false,
        };
        assert!(torch_cuda_problem(&no_gpu)
            .unwrap()
            .contains("torch.cuda.is_available() is False"));
        let ok = TorchProbe {
            version: "2.9.0+cu130".into(),
            cuda: Some("13.0".into()),
            available: true,
        };
        assert_eq!(torch_cuda_problem(&ok), None);
    }

    #[test]
    fn probe_output_parses() {
        let p: TorchProbe = serde_json::from_str(
            r#"{"version": "2.9.0+cu130", "cuda": "13.0", "available": true}"#,
        )
        .unwrap();
        assert!(p.available);
        assert_eq!(p.cuda.as_deref(), Some("13.0"));
    }

    #[test]
    fn deps_count_only_under_the_current_constraints() {
        let root = temp_root("deps-current");
        let marker = root.join(".oga_pack_deps");
        // No constraints yet: no deps step can have finished since the extract.
        fs::write(&marker, b"ok").unwrap();
        assert!(!pip_deps_current(&root, &marker));

        let path = root.join("python_embeded").join(PIP_CONSTRAINTS_FILE);
        fs::write(&path, "torch==2.9.0+cu130\n").unwrap();
        let constraints = PipConstraints {
            hash: format!("{:x}", Sha256::digest(fs::read(&path).unwrap())),
            path: path.clone(),
        };
        assert!(!pip_deps_current(&root, &marker), "legacy ok marker");
        constraints.write_marker(&marker).unwrap();
        assert!(pip_deps_current(&root, &marker));

        // A new ComfyUI pin re-extracts and writes new constraints: the packages are gone.
        fs::write(&path, "torch==2.10.0+cu130\n").unwrap();
        assert!(!pip_deps_current(&root, &marker));
        let _ = fs::remove_dir_all(&root);
    }
}
