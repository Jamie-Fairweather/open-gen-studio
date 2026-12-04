//! Keep third-party `pip install`s from replacing the portable's GPU PyTorch.
//!
//! The ComfyUI portable ships a GPU build of torch (CUDA on NVIDIA, ROCm on AMD, XPU on
//! Intel) plus the torchvision / torchaudio / numpy it was built against. PyPI only has CPU
//! torch for Windows, so a custom node's bare `torch` line (worse with `--upgrade`) makes
//! pip swap the GPU build for a CPU one and ComfyUI can no longer generate.
//!
//! Every pip run over requirements we don't own goes through three guards:
//! 1. [`super::paths::stage_requirements_for_pip`] comments out portable-owned lines,
//! 2. pip gets `-c` [`PipConstraints`] pinning those packages to the portable's versions,
//! 3. [`verify_torch_gpu`] proves afterwards that torch is still the portable's GPU build
//!    and can see the GPU.
//!
//! A runtime pip already broke is caught by [`torch_build_mismatch`]: install planning then
//! reports it as not installed, and the extract step unpacks a fresh portable.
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

/// Prints one JSON line ([`TorchProbe`]) describing the torch build and whether it sees a
/// GPU: through `torch.cuda` (CUDA and ROCm builds) or `torch.xpu` (Intel XPU builds).
const TORCH_GPU_PROBE: &str = "import json, torch; \
xpu = getattr(torch, 'xpu', None); \
print(json.dumps({\
'version': str(torch.__version__), \
'cuda': torch.version.cuda, \
'hip': getattr(torch.version, 'hip', None), \
'xpu': getattr(torch.version, 'xpu', None), \
'cudaAvailable': bool(torch.cuda.is_available()), \
'xpuAvailable': bool(xpu is not None and xpu.is_available())}))";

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
    /// never match, so those installs re-run pip once under constraints + the GPU check.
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
    // Even a failed or stopped run may have changed packages. Nothing should have started
    // ComfyUI meanwhile, but if anything did, the next job restarts it.
    super::process::mark_nodes_changed();
    let output = output.map_err(|e| match crate::download::stop_reason(&e) {
        // The job's Pause or Cancel (or a data-folder move) killed pip: report that stop.
        Some(stop) => stop.to_string(),
        None => format!("failed to run pip for {what}: {e}"),
    })?;
    if output.status.success() {
        return Ok(());
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    log::error!(
        "pip install for {what} failed ({}):\n{stdout}\n{stderr}",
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
        format!("pip could not install the Python packages for {what}:\n{tail}")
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
/// When `python_embeded` is missing, site-packages can't be read, or torch is already not
/// the portable's GPU build (e.g. CPU-only) — pinning that would lock the broken state in.
pub fn ensure_pip_constraints(app: &AppHandle, root: &Path) -> Result<PipConstraints, String> {
    let root = super::paths::process_portable_root(root);
    let embed = root.join("python_embeded");
    if !embed.is_dir() {
        return Err("python_embeded missing - cannot pin PyTorch for pip".into());
    }
    let path = embed.join(PIP_CONSTRAINTS_FILE);
    if !path.is_file() {
        if let Some(kind) = installed_kind(app, &root) {
            if let Some(build) = wrong_torch_build(&root, kind) {
                return Err(wrong_torch_message(kind, &build));
            }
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

/// True when the portable's torch is not the GPU build its `kind` ships: pip replaced it with
/// a CPU-only build (or another vendor's). The install's extract step re-extracts to repair it.
///
/// Reads `torch/version.py` only — no Python spawn — so install planning can call it.
pub fn torch_build_mismatch(root: &Path, kind: PortableKind) -> bool {
    wrong_torch_build(root, kind).is_some()
}

/// The installed torch build when it isn't the one `kind`'s portable ships, else `None`
/// (also when there is no torch to read).
fn wrong_torch_build(root: &Path, kind: PortableKind) -> Option<TorchBuild> {
    let src = fs::read_to_string(site_packages(root).join("torch").join("version.py")).ok()?;
    parse_torch_version_py(&src).filter(|b| b.backend() != Some(TorchBackend::for_kind(kind)))
}

/// After a Python step: `import torch` and require that it can see the GPU its build targets
/// (`torch.cuda.is_available()` for CUDA and ROCm, `torch.xpu.is_available()` for Intel XPU).
///
/// # Errors
/// With an actionable message when torch won't import, isn't the portable's GPU build (pip
/// replaced it), or can't see the GPU (driver missing / too old, card not supported).
pub fn verify_torch_gpu(app: &AppHandle, root: &Path) -> Result<(), String> {
    let Some(kind) = installed_kind(app, root) else {
        return Ok(());
    };
    let gpu = vendor_name(kind);
    // Same VC++ / DLL repair ComfyUI start uses, so a fixable DLL issue isn't fatal here.
    super::torch_probe::ensure_torch_imports(app, root)?;
    let output = crate::download::run_output(super::paths::command_portable_python(root)?.args([
        "-s",
        "-c",
        TORCH_GPU_PROBE,
    ]))
    .map_err(|e| match crate::download::stop_reason(&e) {
        Some(stop) => stop.to_string(),
        None => format!("failed to run the PyTorch GPU check: {e}"),
    })?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = if stderr.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            stderr.trim().to_string()
        };
        return Err(format!(
            "PyTorch GPU check failed, so ComfyUI can't use your {gpu} GPU: {detail}"
        ));
    }
    let probe = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<TorchProbe>(line.trim()).ok())
        .ok_or_else(|| format!("PyTorch GPU check gave no result: {}", stdout.trim()))?;
    match torch_gpu_problem(kind, &probe) {
        Some(message) => Err(message),
        None => Ok(()),
    }
}

/// GPU backend a torch build is compiled for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TorchBackend {
    /// NVIDIA CUDA (`torch.version.cuda`).
    Cuda,
    /// AMD ROCm / HIP (`torch.version.hip`); it reports the GPU through `torch.cuda`.
    Rocm,
    /// Intel XPU (`torch.version.xpu`, `torch.xpu`).
    Xpu,
}

impl TorchBackend {
    /// The backend of the torch that `kind`'s ComfyUI portable ships.
    fn for_kind(kind: PortableKind) -> Self {
        match kind {
            PortableKind::NvidiaModern | PortableKind::NvidiaCu126 => Self::Cuda,
            PortableKind::Amd => Self::Rocm,
            PortableKind::Intel => Self::Xpu,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Cuda => "CUDA",
            Self::Rocm => "ROCm",
            Self::Xpu => "XPU",
        }
    }
}

/// The card maker a portable is built for, as messages name it.
fn vendor_name(kind: PortableKind) -> &'static str {
    match kind {
        PortableKind::NvidiaModern | PortableKind::NvidiaCu126 => "NVIDIA",
        PortableKind::Amd => "AMD",
        PortableKind::Intel => "Intel",
    }
}

/// What `torch/version.py` (or the GPU probe) says about the installed build.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TorchBuild {
    /// `__version__`, e.g. `2.9.0+cu130`, `2.9.1+rocmsdk20260116`, `2.9.0+xpu`, `2.9.1+cpu`.
    version: String,
    /// CUDA version; `None` unless an NVIDIA build.
    cuda: Option<String>,
    /// HIP version; `None` unless an AMD ROCm build.
    hip: Option<String>,
    /// SYCL bundle version; `None` unless an Intel XPU build (and on torch before 2.5).
    xpu: Option<String>,
}

impl TorchBuild {
    /// The GPU backend this torch targets, `None` for a CPU-only build.
    ///
    /// The `cuda` / `hip` / `xpu` fields decide; a build without them (an older torch has no
    /// `xpu` field) falls back to the local version tag (`+cu130`, `+rocm…`, `+xpu`).
    fn backend(&self) -> Option<TorchBackend> {
        if self.cuda.is_some() {
            return Some(TorchBackend::Cuda);
        }
        if self.hip.is_some() {
            return Some(TorchBackend::Rocm);
        }
        if self.xpu.is_some() {
            return Some(TorchBackend::Xpu);
        }
        let local = self.version.split_once('+')?.1.to_ascii_lowercase();
        if local.starts_with("cu") {
            Some(TorchBackend::Cuda)
        } else if local.starts_with("rocm") {
            Some(TorchBackend::Rocm)
        } else if local.starts_with("xpu") {
            Some(TorchBackend::Xpu)
        } else {
            None
        }
    }
}

/// Parse `__version__`, `cuda`, `hip` and `xpu` from torch's generated `version.py`.
fn parse_torch_version_py(src: &str) -> Option<TorchBuild> {
    let mut version = None;
    let mut cuda = None;
    let mut hip = None;
    let mut xpu = None;
    for line in src.lines() {
        let Some((lhs, rhs)) = line.split_once('=') else {
            continue;
        };
        // `cuda: Optional[str] = '13.0'` (annotated) or `cuda = None`.
        match lhs.split(':').next().unwrap_or_default().trim() {
            "__version__" => version = py_str_literal(rhs),
            "cuda" => cuda = py_str_literal(rhs),
            "hip" => hip = py_str_literal(rhs),
            "xpu" => xpu = py_str_literal(rhs),
            _ => {}
        }
    }
    Some(TorchBuild {
        version: version?,
        cuda,
        hip,
        xpu,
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

/// One line of [`TORCH_GPU_PROBE`] output.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TorchProbe {
    version: String,
    cuda: Option<String>,
    #[serde(default)]
    hip: Option<String>,
    #[serde(default)]
    xpu: Option<String>,
    /// `torch.cuda.is_available()`: the GPU check for CUDA and ROCm builds.
    cuda_available: bool,
    /// `torch.xpu.is_available()`: the GPU check for Intel XPU builds.
    #[serde(default)]
    xpu_available: bool,
}

impl TorchProbe {
    fn build(&self) -> TorchBuild {
        TorchBuild {
            version: self.version.clone(),
            cuda: self.cuda.clone(),
            hip: self.hip.clone(),
            xpu: self.xpu.clone(),
        }
    }
}

/// Why the torch the probe found can't run ComfyUI on `kind`'s GPU, or `None` when it can.
fn torch_gpu_problem(kind: PortableKind, probe: &TorchProbe) -> Option<String> {
    let build = probe.build();
    let expected = TorchBackend::for_kind(kind);
    if build.backend() != Some(expected) {
        return Some(wrong_torch_message(kind, &build));
    }
    let version = &probe.version;
    match expected {
        TorchBackend::Cuda if !probe.cuda_available => Some(format!(
            "PyTorch {version} (CUDA {}) is installed, but torch.cuda.is_available() is False, \
             so ComfyUI can't use your NVIDIA GPU. Update the NVIDIA driver (inside the VM \
             if you use one), restart the PC, then retry.",
            probe.cuda.as_deref().unwrap_or("?")
        )),
        TorchBackend::Rocm if !probe.cuda_available => Some(format!(
            "PyTorch {version} (ROCm{}) is installed, but it can't see your AMD GPU \
             (torch.cuda.is_available() is False), so ComfyUI can't use it. Update the AMD \
             Radeon (Adrenalin) driver, restart the PC, then retry. ComfyUI's AMD build needs \
             a Radeon RX 7000-series card or newer.",
            probe
                .hip
                .as_deref()
                .map(|h| format!(", HIP {h}"))
                .unwrap_or_default()
        )),
        TorchBackend::Xpu if !probe.xpu_available => Some(format!(
            "PyTorch {version} (XPU) is installed, but torch.xpu.is_available() is False, so \
             ComfyUI can't use your Intel GPU. Update the Intel Arc graphics driver, restart \
             the PC, then retry. ComfyUI's Intel build needs Arc graphics."
        )),
        _ => None,
    }
}

/// The torch at hand isn't the build `kind`'s portable shipped: pip replaced it.
fn wrong_torch_message(kind: PortableKind, build: &TorchBuild) -> String {
    let what = match build.backend() {
        None => "a CPU-only build".to_string(),
        Some(other) => format!("a {} build", other.label()),
    };
    format!(
        "ComfyUI's PyTorch was replaced by {what} ({}), so it can't use your {} GPU. Use \
         Settings → Reinstall ComfyUI to restore the {} build.",
        build.version,
        vendor_name(kind),
        TorchBackend::for_kind(kind).label()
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
        let stderr: String = (1..=30).map(|i| format!("line {i}\n")).collect();
        let message = pip_failure_message("SUPIR", "Collecting x\n", &stderr);
        assert!(message.starts_with("pip could not install the Python packages for SUPIR:\n"));
        assert!(message.ends_with("line 30"), "{message}");
        assert!(message.contains("line 11\n"));
        assert!(!message.contains("line 10\n"), "only the last lines");

        // Nothing on stderr: stdout is all there is.
        let message = pip_failure_message("QwenVL", "ERROR: no matching dist\n", "  ");
        assert!(message.ends_with(":\nERROR: no matching dist"), "{message}");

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
hip: Optional[str] = None\n\
xpu: Optional[str] = None\n";

    /// AMD's ROCm 7.2 Windows wheel (what the AMD portable ships).
    const ROCM_VERSION_PY: &str = "from typing import Optional\n\n\
__all__ = ['__version__', 'debug', 'cuda', 'git_version', 'hip', 'xpu']\n\
__version__ = '2.9.1+rocmsdk20260116'\n\
debug = False\n\
cuda: Optional[str] = None\n\
git_version = 'abc'\n\
hip: Optional[str] = '7.2.26015-fc0010cf6a'\n\
xpu: Optional[str] = None\n";

    /// PyTorch's XPU wheel (what the Intel portable ships).
    const XPU_VERSION_PY: &str = "from typing import Optional\n\n\
__all__ = ['__version__', 'debug', 'cuda', 'git_version', 'hip', 'xpu']\n\
__version__ = '2.9.0+xpu'\n\
debug = False\n\
cuda: Optional[str] = None\n\
git_version = 'abc'\n\
hip: Optional[str] = None\n\
xpu: Optional[str] = '20250101'\n";

    const CPU_VERSION_PY: &str = "__version__ = '2.15.0+cpu'\n\
debug = False\n\
cuda: Optional[str] = None\n\
hip: Optional[str] = None\n";

    /// PyPI's default Windows wheel: CPU-only, with no local version tag at all.
    const PYPI_VERSION_PY: &str = "__version__ = '2.9.1'\n\
cuda: Optional[str] = None\n\
hip: Optional[str] = None\n\
xpu: Optional[str] = None\n";

    const ALL_KINDS: [PortableKind; 4] = [
        PortableKind::NvidiaModern,
        PortableKind::NvidiaCu126,
        PortableKind::Amd,
        PortableKind::Intel,
    ];

    fn temp_root(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("ogs-pip-guard-{name}-{nanos}"));
        fs::create_dir_all(site_packages(&root).join("torch")).unwrap();
        root
    }

    fn build(version: &str) -> TorchBuild {
        TorchBuild {
            version: version.into(),
            cuda: None,
            hip: None,
            xpu: None,
        }
    }

    #[test]
    fn parses_each_vendors_torch_build() {
        assert_eq!(
            parse_torch_version_py(CUDA_VERSION_PY),
            Some(TorchBuild {
                cuda: Some("13.0".into()),
                ..build("2.9.0+cu130")
            })
        );
        assert_eq!(
            parse_torch_version_py(ROCM_VERSION_PY),
            Some(TorchBuild {
                hip: Some("7.2.26015-fc0010cf6a".into()),
                ..build("2.9.1+rocmsdk20260116")
            })
        );
        assert_eq!(
            parse_torch_version_py(XPU_VERSION_PY),
            Some(TorchBuild {
                xpu: Some("20250101".into()),
                ..build("2.9.0+xpu")
            })
        );
        assert_eq!(
            parse_torch_version_py(CPU_VERSION_PY),
            Some(build("2.15.0+cpu"))
        );
        assert_eq!(
            parse_torch_version_py(PYPI_VERSION_PY),
            Some(build("2.9.1"))
        );
        assert_eq!(parse_torch_version_py("cuda = '12.6'\n"), None);
    }

    #[test]
    fn each_build_names_its_gpu_backend() {
        let backend = |src: &str| parse_torch_version_py(src).unwrap().backend();
        assert_eq!(backend(CUDA_VERSION_PY), Some(TorchBackend::Cuda));
        assert_eq!(backend(ROCM_VERSION_PY), Some(TorchBackend::Rocm));
        assert_eq!(backend(XPU_VERSION_PY), Some(TorchBackend::Xpu));
        assert_eq!(backend(CPU_VERSION_PY), None);
        assert_eq!(backend(PYPI_VERSION_PY), None);
    }

    #[test]
    fn the_version_tag_names_the_backend_when_the_fields_are_missing() {
        // An older torch has no `xpu` field; a stripped version.py may lack `hip` too.
        assert_eq!(build("2.4.1+cu124").backend(), Some(TorchBackend::Cuda));
        assert_eq!(
            build("2.9.1+rocmsdk20260116").backend(),
            Some(TorchBackend::Rocm)
        );
        assert_eq!(build("2.9.1+rocm7.2.1").backend(), Some(TorchBackend::Rocm));
        assert_eq!(build("2.9.0+xpu").backend(), Some(TorchBackend::Xpu));
        assert_eq!(build("2.9.0+XPU").backend(), Some(TorchBackend::Xpu));
        assert_eq!(build("2.15.0+cpu").backend(), None);
        assert_eq!(build("2.9.1").backend(), None);
    }

    #[test]
    fn detects_a_torch_that_does_not_match_the_portable_on_every_vendor() {
        let root = temp_root("detect");
        let version_py = site_packages(&root).join("torch").join("version.py");
        // No torch to read: nothing to say (the portable checks catch a missing tree).
        for kind in ALL_KINDS {
            assert!(!torch_build_mismatch(&root, kind), "{kind:?}");
        }
        for (src, matches) in [
            (CUDA_VERSION_PY, [true, true, false, false]),
            (ROCM_VERSION_PY, [false, false, true, false]),
            (XPU_VERSION_PY, [false, false, false, true]),
            (CPU_VERSION_PY, [false; 4]),
            (PYPI_VERSION_PY, [false; 4]),
        ] {
            fs::write(&version_py, src).unwrap();
            for (kind, ok) in ALL_KINDS.into_iter().zip(matches) {
                assert_eq!(torch_build_mismatch(&root, kind), !ok, "{kind:?}:\n{src}");
            }
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_wrong_build_names_what_replaced_it_and_what_to_restore() {
        let cpu = wrong_torch_message(PortableKind::Amd, &build("2.9.1+cpu"));
        assert!(cpu.contains("a CPU-only build (2.9.1+cpu)"), "{cpu}");
        assert!(cpu.contains("your AMD GPU"), "{cpu}");
        assert!(cpu.contains("restore the ROCm build"), "{cpu}");

        let cuda_on_intel = wrong_torch_message(
            PortableKind::Intel,
            &TorchBuild {
                cuda: Some("13.0".into()),
                ..build("2.9.0+cu130")
            },
        );
        assert!(cuda_on_intel.contains("a CUDA build"), "{cuda_on_intel}");
        assert!(
            cuda_on_intel.contains("restore the XPU build"),
            "{cuda_on_intel}"
        );

        let nvidia = wrong_torch_message(PortableKind::NvidiaCu126, &build("2.15.0+cpu"));
        assert!(nvidia.contains("CPU-only build"), "{nvidia}");
        assert!(nvidia.contains("restore the CUDA build"), "{nvidia}");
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

    fn probe(version: &str, sees_gpu: bool) -> TorchProbe {
        TorchProbe {
            version: version.into(),
            cuda: None,
            hip: None,
            xpu: None,
            cuda_available: sees_gpu,
            xpu_available: false,
        }
    }

    #[test]
    fn cuda_check_fails_for_cpu_build_and_unavailable_gpu() {
        let cpu = probe("2.15.0+cpu", false);
        assert!(torch_gpu_problem(PortableKind::NvidiaModern, &cpu)
            .unwrap()
            .contains("CPU-only build"));
        let no_gpu = TorchProbe {
            cuda: Some("13.0".into()),
            ..probe("2.9.0+cu130", false)
        };
        assert!(torch_gpu_problem(PortableKind::NvidiaModern, &no_gpu)
            .unwrap()
            .contains("torch.cuda.is_available() is False"));
        let ok = TorchProbe {
            cuda: Some("13.0".into()),
            ..probe("2.9.0+cu130", true)
        };
        assert_eq!(torch_gpu_problem(PortableKind::NvidiaModern, &ok), None);
        assert_eq!(torch_gpu_problem(PortableKind::NvidiaCu126, &ok), None);
    }

    #[test]
    fn rocm_check_needs_a_hip_build_that_sees_the_gpu() {
        let ok = TorchProbe {
            hip: Some("7.2.26015".into()),
            ..probe("2.9.1+rocmsdk20260116", true)
        };
        assert_eq!(torch_gpu_problem(PortableKind::Amd, &ok), None);

        let no_gpu = TorchProbe {
            cuda_available: false,
            ..ok
        };
        let message = torch_gpu_problem(PortableKind::Amd, &no_gpu).unwrap();
        assert!(message.contains("can't see your AMD GPU"), "{message}");
        assert!(message.contains("HIP 7.2.26015"), "{message}");
        assert!(message.contains("Adrenalin"), "{message}");
        assert!(!message.contains("NVIDIA"), "{message}");

        // pip swapped the ROCm build for PyPI's CPU one: it can't see the GPU either.
        let cpu = probe("2.9.1", false);
        let message = torch_gpu_problem(PortableKind::Amd, &cpu).unwrap();
        assert!(message.contains("CPU-only build"), "{message}");
        assert!(message.contains("restore the ROCm build"), "{message}");
    }

    #[test]
    fn xpu_check_needs_an_xpu_build_that_sees_the_gpu() {
        let ok = TorchProbe {
            xpu: Some("20250101".into()),
            xpu_available: true,
            ..probe("2.9.0+xpu", false)
        };
        assert_eq!(torch_gpu_problem(PortableKind::Intel, &ok), None);

        let no_gpu = TorchProbe {
            xpu_available: false,
            // torch.cuda says nothing about an Intel GPU.
            cuda_available: true,
            ..ok
        };
        let message = torch_gpu_problem(PortableKind::Intel, &no_gpu).unwrap();
        assert!(
            message.contains("torch.xpu.is_available() is False"),
            "{message}"
        );
        assert!(message.contains("Intel Arc"), "{message}");
        assert!(!message.contains("NVIDIA"), "{message}");

        let cpu = probe("2.9.1+cpu", false);
        let message = torch_gpu_problem(PortableKind::Intel, &cpu).unwrap();
        assert!(message.contains("CPU-only build"), "{message}");
        assert!(message.contains("restore the XPU build"), "{message}");
    }

    #[test]
    fn probe_output_parses() {
        let p: TorchProbe = serde_json::from_str(
            r#"{"version": "2.9.0+cu130", "cuda": "13.0", "hip": null, "xpu": null, "cudaAvailable": true, "xpuAvailable": false}"#,
        )
        .unwrap();
        assert!(p.cuda_available);
        assert_eq!(p.cuda.as_deref(), Some("13.0"));
        assert_eq!(p.build().backend(), Some(TorchBackend::Cuda));

        let p: TorchProbe = serde_json::from_str(
            r#"{"version": "2.9.1+rocmsdk20260116", "cuda": null, "hip": "7.2.26015", "xpu": null, "cudaAvailable": true, "xpuAvailable": false}"#,
        )
        .unwrap();
        assert_eq!(p.build().backend(), Some(TorchBackend::Rocm));

        let p: TorchProbe = serde_json::from_str(
            r#"{"version": "2.9.0+xpu", "cuda": null, "hip": null, "xpu": "20250101", "cudaAvailable": false, "xpuAvailable": true}"#,
        )
        .unwrap();
        assert!(p.xpu_available);
        assert_eq!(p.build().backend(), Some(TorchBackend::Xpu));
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
