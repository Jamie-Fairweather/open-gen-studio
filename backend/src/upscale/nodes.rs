use crate::app_paths;
use crate::archive_zip;
use crate::blueprints::UninstallSummary;
use crate::comfy;
use crate::download::{self, StepError};
use crate::git;
use crate::pins::{self, NodePin, MANAGED_NODES, NODE_PIN_MARKER};
use crate::upscale::types::SUPIR_NODE_NAME;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use tauri::AppHandle;

pub(crate) fn custom_nodes_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let portable = comfy::live_portable_root_for_app(app).map_err(|_| {
        "ComfyUI portable not found - install the runtime before custom upscale nodes".to_string()
    })?;
    let custom_dir = portable.join("ComfyUI").join("custom_nodes");
    fs::create_dir_all(&custom_dir).map_err(|e| e.to_string())?;
    Ok(custom_dir)
}

pub(crate) fn portable_root(app: &AppHandle) -> Result<PathBuf, String> {
    comfy::live_portable_root_for_app(app)
        .map_err(|_| "ComfyUI portable not found - install the runtime first".to_string())
}

/// Where managed custom node `pin_id` is installed, whether or not it is there. `None`
/// without a ComfyUI install or for an unknown pin id.
pub(crate) fn managed_node_dir(app: &AppHandle, pin_id: &str) -> Option<PathBuf> {
    let pin = pins::node_pin(pin_id)?;
    let root = portable_root(app).ok()?;
    Some(root.join("ComfyUI").join("custom_nodes").join(pin.folder))
}

/// Delete managed custom node `pin_id`'s folder from our ComfyUI and note it in `summary`:
/// one more removed, or its folder in `failed` when something holds a file open. Nothing
/// happens when it isn't installed. Its Python packages stay: they live in ComfyUI's own
/// Python, which other nodes share, and a reinstall finds them there.
pub(crate) fn remove_managed_node(app: &AppHandle, pin_id: &str, summary: &mut UninstallSummary) {
    if let Some(dest) = managed_node_dir(app, pin_id) {
        remove_node_folder(&dest, summary);
    }
}

/// Delete the custom node folder `dest` and note it in `summary` (see
/// [`remove_managed_node`]); also for a node the app no longer pins, such as the old
/// Prompt Tools node.
pub(crate) fn remove_node_folder(dest: &Path, summary: &mut UninstallSummary) {
    match remove_node_dir(dest) {
        Ok(false) => {}
        Ok(true) => summary.removed += 1,
        Err(e) => {
            log::warn!("uninstall: could not delete {}: {e}", dest.display());
            let folder = dest.file_name().unwrap_or_default().to_string_lossy();
            summary.failed.push(format!("custom_nodes/{folder}"));
        }
    }
}

/// Delete the custom node folder `dest` (a link is removed, never followed). Returns false
/// when there was nothing there. A running ComfyUI still has the node loaded, so it is
/// marked to restart before its next job, also when only part of the folder went.
fn remove_node_dir(dest: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(dest) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
        Ok(_) => {}
    }
    let removed = app_paths::remove_path(dest);
    comfy::mark_nodes_changed();
    removed.map(|()| true)
}

/// True when USDU folder exists and HEAD matches the app pin.
pub fn usdu_at_pin(app: &AppHandle) -> bool {
    pins::node_pin("usdu")
        .map(|p| node_at_pin(app, p))
        .unwrap_or(false)
}

/// Marker for SUPIR's pip step; holds the constraints hash it ran under.
const SUPIR_DEPS_MARKER: &str = ".oga_supir_deps";

/// Tag [`patch_supir_import_hack`] leaves in SUPIR's `sgm/util.py`.
const SUPIR_PATCH_TAG: &str = "OGA_SUPIR_IMPORT_FIX";

/// True when SUPIR can run: the node is at its pin, the import fix is applied and its
/// Python dependencies are installed under the current constraints. A clone whose pip step
/// failed, or whose packages went with a re-extract, is not ready.
pub fn supir_ready(app: &AppHandle) -> bool {
    let (Ok(root), Some(pin)) = (portable_root(app), pins::node_pin("supir")) else {
        return false;
    };
    supir_ready_in(&root, pin)
}

fn supir_ready_in(root: &Path, pin: &NodePin) -> bool {
    let dest = root.join("ComfyUI").join("custom_nodes").join(pin.folder);
    dest.is_dir()
        && dest_sha_at_pin(&dest, pin)
        && pin.submodules_ready(&dest)
        && supir_patched(&dest)
        && comfy::pip_deps_current(root, &root.join(SUPIR_DEPS_MARKER))
}

fn supir_patched(node_dir: &Path) -> bool {
    fs::read_to_string(node_dir.join("sgm").join("util.py"))
        .is_ok_and(|src| src.contains(SUPIR_PATCH_TAG))
}

pub fn managed_node_at_pin(app: &AppHandle, pin_id: &str) -> bool {
    pins::node_pin(pin_id)
        .map(|p| node_at_pin(app, p))
        .unwrap_or(false)
}

fn dest_sha_at_pin(dest: &Path, pin: &NodePin) -> bool {
    dir_at_commit(dest, pin.commit)
}

/// True when the custom node folder `dest` is installed at exactly `commit` (its
/// `.oga_node_pin` marker, or git's HEAD for a plain clone).
pub(crate) fn dir_at_commit(dest: &Path, commit: &str) -> bool {
    installed_node_sha(dest).is_ok_and(|h| sha_matches(&h, commit))
}

pub(crate) fn node_at_pin(app: &AppHandle, pin: &NodePin) -> bool {
    let Ok(dir) = custom_nodes_dir(app) else {
        return false;
    };
    let dest = dir.join(pin.folder);
    dest.is_dir() && dest_sha_at_pin(&dest, pin) && pin.submodules_ready(&dest)
}

/// Stored SHA (`.oga_node_pin` or `git rev-parse HEAD`) names exactly the pinned commit.
///
/// Both sides are always full 40-char SHAs (pins are full; we write the pin itself and
/// `rev-parse` prints full), so a "full-length prefix" is the whole SHA. No partial
/// match: a truncated or tampered marker (e.g. one character) must not count as at pin.
fn sha_matches(installed: &str, expected: &str) -> bool {
    let installed = installed.trim();
    !installed.is_empty()
        && installed.chars().all(|c| c.is_ascii_hexdigit())
        && installed.eq_ignore_ascii_case(expected.trim())
}

/// Prefer `.oga_node_pin` (zip installs); fall back to `git rev-parse` for git clones.
pub(crate) fn installed_node_sha(dest: &Path) -> Result<String, String> {
    let marker = dest.join(NODE_PIN_MARKER);
    if marker.is_file() {
        let s = fs::read_to_string(&marker).map_err(|e| e.to_string())?;
        let sha = s.trim();
        if !sha.is_empty() {
            return Ok(sha.to_string());
        }
    }
    git::head_sha(dest)
}

fn write_node_pin_marker(dest: &Path, commit: &str) -> Result<(), String> {
    fs::write(dest.join(NODE_PIN_MARKER), commit.as_bytes()).map_err(|e| e.to_string())
}

/// Clone / checkout kijai ComfyUI-SUPIR at the pinned commit + deps.
pub fn ensure_supir_custom_node(app: &AppHandle) -> Result<(), String> {
    let pin = pins::node_pin("supir").ok_or("SUPIR pin missing")?;
    ensure_pinned_custom_node(app, pin)?;
    prepare_supir(app)
}

/// Finish a SUPIR install once the node is cloned: apply the import fix, then install its
/// Python dependencies. Both are skipped when already done.
///
/// # Errors
/// When the node is missing or changed layout, or pip / the GPU check fails.
pub fn prepare_supir(app: &AppHandle) -> Result<(), String> {
    patch_supir_import_hack(app)?;
    install_supir_python_deps(app)
}

pub fn managed_nodes_pin_status(app: &AppHandle) -> Vec<pins::PinStatus> {
    MANAGED_NODES
        .iter()
        .map(|pin| {
            let dest = custom_nodes_dir(app).ok().map(|d| d.join(pin.folder));
            let dest_ok = dest.as_ref().is_some_and(|p| p.is_dir());
            let head = dest
                .as_ref()
                .filter(|p| p.is_dir())
                .and_then(|p| installed_node_sha(p).ok());
            let submodules_ready =
                dest_ok && dest.as_ref().is_some_and(|p| pin.submodules_ready(p));
            node_pin_status(pin, head.as_deref(), submodules_ready)
        })
        .collect()
}

/// Settings row for `pin`, given the installed checkout's HEAD (`None` when the extension
/// isn't on disk) and whether its pinned submodules are in place.
fn node_pin_status(pin: &NodePin, head: Option<&str>, submodules_ready: bool) -> pins::PinStatus {
    pins::PinStatus {
        id: pin.id.into(),
        label: pin.label.into(),
        expected: pins::short_sha(pin.commit).into(),
        installed: head.map(|h| pins::short_sha(h).to_string()),
        matches: submodules_ready && head.is_some_and(|h| sha_matches(h, pin.commit)),
    }
}

/// `get_obj_from_str` exactly as SUPIR's `sgm/util.py` has it at the pinned commit. The
/// patch replaces this text and nothing else.
const SUPIR_GET_OBJ_ORIGINAL: &str = r#"def get_obj_from_str(string, reload=False, invalidate_cache=True):
    module, cls = string.rsplit(".", 1)
    if invalidate_cache:
        importlib.invalidate_caches()
    if reload:
        module_imp = importlib.import_module(module)
        importlib.reload(module_imp)
    try:
        obj = getattr(importlib.import_module(module, package=os.path.basename(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))), cls)
    except:
        obj = getattr(importlib.import_module(module, package=os.path.dirname(os.path.dirname(os.path.abspath( __file__ )))), cls)
    return obj
"#;

/// What [`SUPIR_GET_OBJ_ORIGINAL`] becomes. Carries [`SUPIR_PATCH_TAG`].
const SUPIR_GET_OBJ_FIX: &str = r#"def get_obj_from_str(string, reload=False, invalidate_cache=True):
    # OGA_SUPIR_IMPORT_FIX - see upscale::patch_supir_import_hack
    import sys
    module, cls = string.rsplit(".", 1)
    if invalidate_cache:
        importlib.invalidate_caches()
    if reload:
        module_imp = importlib.import_module(module)
        importlib.reload(module_imp)
    if not module.startswith("."):
        return getattr(importlib.import_module(module), cls)
    package_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    candidates = [
        package_root.replace(".", "_x_"),
        os.path.basename(package_root),
    ]
    folder = os.path.basename(package_root)
    for key in list(sys.modules.keys()):
        if isinstance(key, str) and key.endswith(folder) and key not in candidates:
            candidates.append(key)
    last = None
    for pkg in candidates:
        try:
            return getattr(importlib.import_module(module, package=pkg), cls)
        except Exception as e:
            last = e
    if last is not None:
        raise last
    raise ModuleNotFoundError(module)
"#;

/// kijai SUPIR resolves relative yaml targets via `import_module(..., package=folder_name)`,
/// then falls back to `package=absolute_path`. Folder names with hyphens fail, and absolute
/// paths that contain dots (e.g. a reverse-DNS AppData dir) get split as packages -
/// yielding `No module named 'C:\\Users\\...\\com'`. Comfy registers the node as
/// `path.replace('.', '_x_')`; use that as the package for relative imports.
///
/// # Errors
/// When `sgm/util.py` is missing or is not the pinned code ([`patch_supir_util`]).
pub(crate) fn patch_supir_import_hack(app: &AppHandle) -> Result<(), String> {
    let util = custom_nodes_dir(app)?
        .join(SUPIR_NODE_NAME)
        .join("sgm")
        .join("util.py");
    if !util.is_file() {
        return Err("SUPIR sgm/util.py missing after clone".into());
    }
    let src = fs::read_to_string(&util).map_err(|e| e.to_string())?;
    let Some(patched) = patch_supir_util(&src)? else {
        return Ok(());
    };
    fs::write(&util, patched).map_err(|e| e.to_string())?;
    comfy::mark_nodes_changed();
    Ok(())
}

/// SUPIR's `sgm/util.py` source with the import fix applied, or `None` when it already is.
///
/// Replaces exactly [`SUPIR_GET_OBJ_ORIGINAL`], which must appear once: a SUPIR that changed
/// that code fails here, loudly, instead of being patched by guesswork.
fn patch_supir_util(src: &str) -> Result<Option<String>, String> {
    if src.contains(SUPIR_PATCH_TAG) {
        return Ok(None);
    }
    // A git clone may have turned the file's line endings into CRLF.
    let src = src.replace("\r\n", "\n");
    match src.matches(SUPIR_GET_OBJ_ORIGINAL).count() {
        1 => Ok(Some(src.replacen(
            SUPIR_GET_OBJ_ORIGINAL,
            SUPIR_GET_OBJ_FIX,
            1,
        ))),
        found => Err(format!(
            "SUPIR's sgm/util.py is not the version Open Gen Studio knows how to fix (the code \
             it replaces appears {found} times instead of once), so SUPIR could not load its \
             models. Reinstall SUPIR from Refine; if that doesn't help, update Open Gen Studio."
        )),
    }
}

/// Ensure a managed custom node (by pin id) is at the app-pinned commit.
pub fn ensure_pinned_node(app: &AppHandle, pin_id: &str) -> Result<(), String> {
    let pin = pins::node_pin(pin_id).ok_or_else(|| format!("unknown node pin: {pin_id}"))?;
    ensure_pinned_custom_node(app, pin)
}

/// Install a managed custom node at the pinned commit (GitHub zip, then git fallback).
///
/// Sends no events: whoever asked reports it (a download job's Catalog row when the job
/// ends, a generate on its own `jobs://progress`). The node is often one step of a bigger
/// install, such as SUPIR's node inside a SUPIR weights job, which is not a pack of its own.
pub fn ensure_pinned_custom_node(app: &AppHandle, pin: &NodePin) -> Result<(), String> {
    let custom_dir = custom_nodes_dir(app)?;
    fs::create_dir_all(&custom_dir).map_err(|e| e.to_string())?;
    let dest = custom_dir.join(pin.folder);
    let short = pins::short_sha(pin.commit);

    if node_at_pin(app, pin) {
        return Ok(());
    }
    // Zip installs omit git submodules. If the pin marker is already there,
    // only fetch the missing payload — don't wipe a working parent checkout.
    if dest.is_dir() && dest_sha_at_pin(&dest, pin) && !pin.submodules_ready(&dest) {
        ensure_node_submodules(app, pin, &dest)?;
        comfy::mark_nodes_changed();
        if node_at_pin(app, pin) {
            return Ok(());
        }
    }

    let mut errors: Vec<String> = Vec::new();
    // Only a failed zip falls back to git. A pause or cancel during the zip stops here: git
    // would carry on past it, losing the pause or failing with "zip: paused | git: …".
    match install_node_from_zip(app, pin, &custom_dir, &dest).map_err(download::classify) {
        Ok(()) => {}
        Err(stop @ (StepError::Paused | StepError::Cancelled)) => return Err(stop.into()),
        Err(StepError::Failed(e)) => {
            log::warn!(
                "zip install failed for {} ({short}), trying git: {e}",
                pin.folder
            );
            errors.push(format!("zip: {e}"));
            if let Err(git_err) = install_at_commit_from_git(pin.repo, pin.commit, &dest) {
                errors.push(format!("git: {git_err}"));
                return Err(format!(
                    "failed to install {}@{short}: {}",
                    pin.folder,
                    errors.join(" | ")
                ));
            }
            ensure_node_submodules(app, pin, &dest)?;
        }
    }

    // The folder changed under a ComfyUI that may be running; it must restart to load it.
    comfy::mark_nodes_changed();
    if !node_at_pin(app, pin) {
        return Err(format!(
            "{} is not at pinned commit {short} after install",
            pin.folder
        ));
    }
    Ok(())
}

fn install_node_from_zip(
    app: &AppHandle,
    pin: &NodePin,
    custom_dir: &Path,
    dest: &Path,
) -> Result<(), StepError> {
    let url = archive_zip::github_commit_zip_url(pin.repo, pin.commit)?;
    let zip_path = custom_dir.join(format!(".oga_{}_pin.zip", pin.id));
    let extract_to = custom_dir.join(format!(".oga_{}_extract", pin.id));
    archive_zip::download_and_extract_zip(app, &url, pin.zip_sha256, &zip_path, &extract_to)?;
    let nested = archive_zip::single_top_level_dir(&extract_to)?;
    if dest.exists() {
        fs::remove_dir_all(dest).map_err(|e| e.to_string())?;
    }
    // A rename, or a copy across drives (whatever is left goes with the extract folder).
    comfy::move_tree(&nested, dest)?;
    let _ = fs::remove_dir_all(&extract_to);
    write_node_pin_marker(dest, pin.commit)?;
    ensure_node_submodules(app, pin, dest)?;
    Ok(())
}

fn ensure_node_submodules(app: &AppHandle, pin: &NodePin, dest: &Path) -> Result<(), StepError> {
    for sub in pin.submodules {
        if dest.join(sub.path).join(sub.ready_file).is_file() {
            continue;
        }
        let url = archive_zip::github_commit_zip_url(sub.repo, sub.commit)?;
        let zip_path = dest.join(format!(".oga_{}_sub.zip", pin.id));
        let extract_to = dest.join(format!(".oga_{}_sub_extract", pin.id));
        archive_zip::download_and_extract_zip(app, &url, sub.zip_sha256, &zip_path, &extract_to)?;
        let nested = archive_zip::single_top_level_dir(&extract_to)?;
        let sub_dest = dest.join(sub.path);
        if sub_dest.exists() {
            fs::remove_dir_all(&sub_dest).map_err(|e| e.to_string())?;
        }
        if let Some(parent) = sub_dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        comfy::move_tree(&nested, &sub_dest)?;
        let _ = fs::remove_dir_all(&extract_to);
        if !sub_dest.join(sub.ready_file).is_file() {
            return Err(format!(
                "{} submodule {} is missing {}",
                pin.folder, sub.path, sub.ready_file
            )
            .into());
        }
    }
    Ok(())
}

/// Clone `repo` into `dest` at exactly `commit` with [`git::clone_at_commit`] (replacing
/// whatever is there) and mark the folder as installed at that commit.
///
/// # Errors
/// When the repo or commit is not a valid pin, or git fails, times out or is stopped.
pub(crate) fn install_at_commit_from_git(
    repo: &str,
    commit: &str,
    dest: &Path,
) -> Result<(), String> {
    git::clone_at_commit(repo, commit, dest)?;
    write_node_pin_marker(dest, commit)
}

/// Install SUPIR's Python requirements without touching the portable's torch.
///
/// Its requirements.txt is unpinned; staging comments out torch & co and `-c` keeps
/// dependencies on the portable's versions. The marker stores the constraints hash,
/// so a new ComfyUI pin or a legacy `ok` marker re-runs pip plus the GPU check.
pub(crate) fn install_supir_python_deps(app: &AppHandle) -> Result<(), String> {
    let root = portable_root(app)?;
    let marker = root.join(SUPIR_DEPS_MARKER);
    let constraints = comfy::ensure_pip_constraints(app, &root)?;
    if constraints.marker_current(&marker) {
        return Ok(());
    }

    let reqs = root
        .join("ComfyUI")
        .join("custom_nodes")
        .join(SUPIR_NODE_NAME)
        .join("requirements.txt");
    if !reqs.is_file() {
        return Err("SUPIR requirements.txt missing after clone".into());
    }
    // Stage into python_embeded — unpackaged pip cannot open MSIX-redirected Roaming paths.
    let staged = comfy::stage_requirements_for_pip(&root, &reqs)?;
    let staged_s = staged
        .to_str()
        .ok_or("invalid staged SUPIR requirements path")?;

    let installed = comfy::run_pip_install(
        app,
        &root,
        "SUPIR",
        &["-c", constraints.arg()?, "-r", staged_s],
    );
    let _ = fs::remove_file(&staged);
    installed?;

    comfy::verify_torch_gpu(app, &root)?;
    constraints.write_marker(&marker)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("oga-node-{name}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn removing_a_node_deletes_its_whole_folder_and_only_once() {
        let base = temp_dir("remove");
        let node = base.join("ComfyUI-SUPIR");
        fs::create_dir_all(node.join("sgm")).unwrap();
        fs::write(node.join("sgm").join("util.py"), b"code").unwrap();
        write_node_pin_marker(&node, "abcdef0123456789").unwrap();
        fs::write(base.join("other-node.py"), b"keep").unwrap();

        assert!(remove_node_dir(&node).unwrap());
        assert!(!node.exists());
        assert!(base.join("other-node.py").is_file(), "a neighbour stays");
        // Gone already: nothing to report.
        assert!(!remove_node_dir(&node).unwrap());
        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(windows)]
    #[test]
    fn removing_a_node_that_is_a_junction_keeps_what_it_points_to() {
        let base = temp_dir("remove-junction");
        let elsewhere = base.join("elsewhere");
        fs::create_dir_all(&elsewhere).unwrap();
        fs::write(elsewhere.join("mine.py"), b"the user's own").unwrap();
        let node = base.join("ComfyUI-SUPIR");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&node)
            .arg(&elsewhere)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "mklink /J failed");

        assert!(remove_node_dir(&node).unwrap());
        assert!(!node.exists());
        assert!(elsewhere.join("mine.py").is_file());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn installed_node_sha_prefers_marker_over_git() {
        let dir = temp_dir("marker");
        write_node_pin_marker(&dir, "abcdef0123456789").unwrap();
        assert_eq!(installed_node_sha(&dir).unwrap(), "abcdef0123456789");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha_matches_only_the_full_pinned_commit() {
        let pin = pins::node_pin("usdu").expect("usdu pin").commit;
        assert!(sha_matches(pin, pin));
        assert!(sha_matches(&format!("{}\n", pin.to_ascii_uppercase()), pin));
        // The old rule accepted a prefix in either direction, so "c" counted as at pin.
        assert!(!sha_matches(&pin[..1], pin));
        assert!(!sha_matches(pins::short_sha(pin), pin));
        assert!(!sha_matches(&pin[..39], pin));
        assert!(!sha_matches(&format!("{pin}00"), pin));
        assert!(!sha_matches("", pin));
        assert!(!sha_matches("deadbeef", pin));
    }

    #[test]
    fn node_pin_status_names_the_extension_for_settings() {
        let pin = pins::node_pin("usdu").expect("usdu pin");
        let at_pin = node_pin_status(pin, Some(pin.commit), true);
        assert_eq!(at_pin.id, "usdu");
        // Settings shows this, never the internal id.
        assert_eq!(at_pin.label, "Ultimate SD Upscale");
        assert_eq!(at_pin.expected, pins::short_sha(pin.commit));
        assert_eq!(
            at_pin.installed.as_deref(),
            Some(pins::short_sha(pin.commit))
        );
        assert!(at_pin.matches);

        let missing = node_pin_status(pin, None, false);
        assert_eq!(missing.installed, None);
        assert!(!missing.matches);

        // At the commit but a submodule is missing: not ready yet.
        assert!(!node_pin_status(pin, Some(pin.commit), false).matches);
        assert!(!node_pin_status(pin, Some("deadbeef"), true).matches);
    }

    #[test]
    fn one_char_marker_is_not_at_pin() {
        let dir = temp_dir("short-marker");
        let pin = pins::node_pin("supir").expect("supir pin");
        write_node_pin_marker(&dir, &pin.commit[..1]).unwrap();
        assert!(!dest_sha_at_pin(&dir, pin));
        write_node_pin_marker(&dir, pin.commit).unwrap();
        assert!(dest_sha_at_pin(&dir, pin));
        let _ = fs::remove_dir_all(&dir);
    }

    /// The pinned `sgm/util.py` around the function the patch replaces.
    fn pinned_supir_util() -> String {
        format!(
            "import importlib\nimport os\n\n\n{SUPIR_GET_OBJ_ORIGINAL}\n\n\
             def append_zero(x):\n    return torch.cat([x, x.new_zeros([1])])\n"
        )
    }

    #[test]
    fn the_supir_patch_replaces_only_the_pinned_function() {
        let src = pinned_supir_util();
        let patched = patch_supir_util(&src).unwrap().expect("patched");
        assert!(patched.contains(SUPIR_PATCH_TAG));
        assert!(!patched.contains(SUPIR_GET_OBJ_ORIGINAL));
        assert!(patched.starts_with("import importlib\nimport os\n\n\n"));
        assert!(patched.ends_with(
            "raise ModuleNotFoundError(module)\n\n\ndef append_zero(x):\n    \
             return torch.cat([x, x.new_zeros([1])])\n"
        ));
        // Already patched: nothing to do.
        assert_eq!(patch_supir_util(&patched), Ok(None));
        // A clone with CRLF line endings patches the same.
        let crlf = src.replace('\n', "\r\n");
        assert_eq!(patch_supir_util(&crlf).unwrap(), Some(patched));
    }

    #[test]
    fn the_supir_patch_fails_loudly_when_the_code_changed() {
        let changed = pinned_supir_util().replace("except:", "except Exception:");
        let err = patch_supir_util(&changed).unwrap_err();
        assert!(err.contains("appears 0 times"), "{err}");
        let twice = format!("{0}\n{0}", pinned_supir_util());
        assert!(patch_supir_util(&twice)
            .unwrap_err()
            .contains("appears 2 times"));
    }

    #[test]
    fn supir_is_ready_only_once_patched_and_its_deps_are_installed() {
        use sha2::{Digest, Sha256};
        let root = temp_dir("supir-ready");
        let pin = pins::node_pin("supir").expect("supir pin");
        let node = root.join("ComfyUI").join("custom_nodes").join(pin.folder);
        fs::create_dir_all(node.join("sgm")).unwrap();
        // The clone alone (what the runtime used to leave behind) is not an install.
        write_node_pin_marker(&node, pin.commit).unwrap();
        fs::write(
            node.join("sgm").join("util.py"),
            "def get_obj_from_str():\n",
        )
        .unwrap();
        assert!(!supir_ready_in(&root, pin));

        fs::write(
            node.join("sgm").join("util.py"),
            format!("# {SUPIR_PATCH_TAG}\n"),
        )
        .unwrap();
        assert!(!supir_ready_in(&root, pin), "pip step never ran");

        let embed = root.join("python_embeded");
        fs::create_dir_all(&embed).unwrap();
        let constraints = b"torch==2.9.0+cu130\n";
        fs::write(embed.join(pins::PIP_CONSTRAINTS_FILE), constraints).unwrap();
        // What `PipConstraints::write_marker` stores after a pip run.
        let marker = format!("constraints-sha256={:x}", Sha256::digest(constraints));
        fs::write(root.join(SUPIR_DEPS_MARKER), marker).unwrap();
        assert!(supir_ready_in(&root, pin));

        write_node_pin_marker(&node, &pin.commit[..7]).unwrap();
        assert!(!supir_ready_in(&root, pin), "off its pin");
        let _ = fs::remove_dir_all(&root);
    }
}
