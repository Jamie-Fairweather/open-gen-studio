//! Provider readiness, weight downloads, pip deps, and Comfy node checks.

use super::types::{
    EnsureOutcome, PromptToolWeightInfo, Provider, QWENVL_HF_FILES, QWENVL_HF_REPO,
    QWENVL_MODEL_ID, QWENVL_MODEL_NAME,
};
use crate::comfy::{self, ProcessState};
use crate::db::{Db, RuntimeInstall};
use crate::download;
use crate::ipc::{PromptToolsProgress, PromptToolsStage};
use crate::model_assets::{self, InstalledModels, KnownFile};
use crate::upscale;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use tauri::AppHandle;
use tauri_specta::Event;

pub(crate) fn emit_progress(
    app: &AppHandle,
    stage: PromptToolsStage,
    message: &str,
    provider_id: Option<&str>,
    filename: Option<&str>,
) {
    let _ = PromptToolsProgress {
        stage,
        message: message.into(),
        model_id: QWENVL_MODEL_ID.into(),
        provider_id: provider_id.map(str::to_string),
        filename: filename.map(str::to_string),
    }
    .emit(app);
}

/// Report a failed Prompt Tools install (the download job's error) to the tools screens.
pub fn emit_install_error(app: &AppHandle, err: &str) {
    emit_progress(app, PromptToolsStage::Error, err, Some("qwenvl"), None);
}

/// Report a finished Prompt Tools install (the download job, or a run's own check).
pub fn emit_install_done(app: &AppHandle) {
    emit_progress(
        app,
        PromptToolsStage::Done,
        "Qwen3-VL-8B ready",
        Some("qwenvl"),
        Some(QWENVL_MODEL_NAME),
    );
}

fn portable_root(app: &AppHandle) -> Result<PathBuf, String> {
    comfy::live_portable_root_for_app(app)
        .map_err(|_| "ComfyUI portable not found - install the runtime before Prompt Tools".into())
}

/// The QwenVL weights folder relative to the models folder. Matches ComfyUI-QwenVL
/// `ensure_model()`: `models/LLM/Qwen-VL/<repo_name>`.
fn qwenvl_rel_dir() -> PathBuf {
    ["LLM", "Qwen-VL", QWENVL_MODEL_NAME].iter().collect()
}

fn qwenvl_model_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let dir = comfy::models_dir(app)?.join(qwenvl_rel_dir());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

/// Every QwenVL hub file: where it goes under the models folder and its download URL.
pub(crate) fn download_files() -> Vec<KnownFile> {
    let dir = qwenvl_rel_dir();
    QWENVL_HF_FILES
        .iter()
        .map(|(f, _)| KnownFile {
            rel: dir.join(f),
            url: hf_resolve_url(f),
        })
        .collect()
}

/// True when every QwenVL hub file is installed ([`InstalledModels::file_ready`]).
fn weights_ready(installed: &InstalledModels) -> bool {
    download_files()
        .iter()
        .all(|f| installed.file_ready(&f.rel, &f.url))
}

pub fn qwenvl_weights_ready(app: &AppHandle) -> bool {
    InstalledModels::load(app).is_ok_and(|installed| weights_ready(&installed))
}

/// `(filename, url, dest, sha256)` for Download Manager expansion.
pub fn qwenvl_http_files(
    app: &AppHandle,
) -> Result<Vec<(String, String, PathBuf, &'static str)>, String> {
    let dir = qwenvl_model_dir(app)?;
    Ok(QWENVL_HF_FILES
        .iter()
        .map(|&(f, sha256)| (f.to_string(), hf_resolve_url(f), dir.join(f), sha256))
        .collect())
}

pub fn provider_ready(app: &AppHandle, provider_id: &str) -> bool {
    match provider_id {
        "qwenvl" | "qwen3-vl-8b" | "enhancer" | "instruct-gguf" | "joycaption" => qwenvl_ready(app),
        _ => false,
    }
}

/// QwenVL is installed: the node at its pin, its Python dependencies installed under the
/// current constraints, and every weight file. A clone whose pip step failed, or whose
/// packages went with a re-extract, is not ready.
fn qwenvl_ready(app: &AppHandle) -> bool {
    node_ready(app, "qwenvl") && qwenvl_deps_ready(app) && qwenvl_weights_ready(app)
}

fn node_ready(app: &AppHandle, pin_id: &str) -> bool {
    upscale::managed_node_at_pin(app, pin_id)
}

fn qwenvl_deps_ready(app: &AppHandle) -> bool {
    portable_root(app)
        .is_ok_and(|root| comfy::pip_deps_current(&root, &root.join(QWENVL_DEPS_MARKER)))
}

pub fn list_weights(app: &AppHandle) -> Result<Vec<PromptToolWeightInfo>, String> {
    let ready = qwenvl_ready(app);
    let name = "Qwen3-VL-8B Instruct (4-bit)".to_string();
    // Per-tool rows (shared weights today) so each tool can gate on its own provider id.
    Ok(vec![
        PromptToolWeightInfo {
            id: "image-to-prompt".into(),
            name: name.clone(),
            description: "Required for Image to Prompt".into(),
            ready,
            provider: "qwenvl".into(),
        },
        PromptToolWeightInfo {
            id: "prompt-enhance".into(),
            name,
            description: "Required for Prompt Enhancer".into(),
            ready,
            provider: "enhancer".into(),
        },
    ])
}

fn ensure_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

pub fn ensure_provider(app: &AppHandle, provider_id: &str) -> Result<EnsureOutcome, String> {
    let _gate = ensure_lock()
        .lock()
        .map_err(|e| format!("prompt-tools ensure lock: {e}"))?;
    let mut restart_comfy = false;
    match provider_id {
        "qwenvl" | "qwen3-vl-8b" | "enhancer" | "instruct-gguf" | "joycaption" => {
            let was_ready = node_ready(app, "qwenvl");
            emit_progress(
                app,
                PromptToolsStage::Install,
                "Installing Prompt Tools…",
                None,
                None,
            );
            upscale::ensure_pinned_node(app, "qwenvl")?;
            if !was_ready {
                restart_comfy = true;
            }
            if install_qwenvl_python_deps(app)? {
                restart_comfy = true;
            }
            let _ = ensure_qwenvl_weights(app)?;
            if !was_ready {
                restart_comfy = true;
            }
        }
        other => return Err(format!("unknown prompt-tools provider: {other}")),
    }
    emit_install_done(app);
    Ok(EnsureOutcome { restart_comfy })
}

pub(crate) fn provider_required_nodes(_provider: Provider) -> &'static [&'static str] {
    &["AILab_QwenVL", "AILab_QwenVL_PromptEnhancer", "PreviewAny"]
}

fn comfy_has_node_type(port: u16, class_type: &str) -> bool {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
    {
        Ok(c) => c,
        Err(_) => return false,
    };
    let url = format!("http://127.0.0.1:{port}/object_info/{class_type}");
    match client.get(&url).send() {
        Ok(res) if res.status().is_success() => res
            .json::<Value>()
            .ok()
            .and_then(|v| v.as_object().map(|o| o.contains_key(class_type)))
            .unwrap_or(false),
        _ => false,
    }
}

fn missing_node_types<'a>(port: u16, required: &[&'a str]) -> Vec<&'a str> {
    required
        .iter()
        .copied()
        .filter(|c| !comfy_has_node_type(port, c))
        .collect()
}

/// Comfy can answer /system_stats before custom nodes finish importing - poll.
fn wait_for_node_types<'a>(
    app: &AppHandle,
    port: u16,
    required: &[&'a str],
    attempts: u32,
) -> Vec<&'a str> {
    let mut missing = missing_node_types(port, required);
    if missing.is_empty() {
        return missing;
    }
    emit_progress(
        app,
        PromptToolsStage::Wait,
        "Waiting for Prompt Tools nodes to finish loading…",
        None,
        None,
    );
    for i in 0..attempts {
        missing = missing_node_types(port, required);
        if missing.is_empty() {
            return missing;
        }
        if i + 1 < attempts {
            std::thread::sleep(Duration::from_secs(2));
        }
    }
    missing
}

fn clear_qwenvl_deps_marker(app: &AppHandle) {
    if let Ok(root) = portable_root(app) {
        let _ = fs::remove_file(root.join(QWENVL_DEPS_MARKER));
    }
}

fn missing_nodes_error(missing: &[&str], after_restart: bool) -> String {
    let list = missing.join(", ");
    if after_restart {
        format!(
            "ComfyUI is missing required nodes after restart: {list}. \
             Custom node failed to import - check Comfy logs for ComfyUI-QwenVL errors, \
             or use Settings → Reinstall ComfyUI."
        )
    } else {
        format!(
            "ComfyUI is missing required nodes: {list}. \
             Custom node may have failed to import - check Comfy logs."
        )
    }
}

/// Start Comfy if needed; restart once when required custom nodes are not loaded yet.
pub(crate) fn ensure_comfy_with_nodes(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
    required: &[&str],
    force_restart: bool,
) -> Result<u16, String> {
    let port = if force_restart {
        emit_progress(
            app,
            PromptToolsStage::Restart,
            "Restarting ComfyUI to load Prompt Tools nodes…",
            None,
            None,
        );
        comfy::supervisor::restart(app, db, processes, runtime)?
    } else if let Some(port) = comfy::healthy_port(processes)? {
        port
    } else {
        emit_progress(
            app,
            PromptToolsStage::Start,
            "Starting runtime…",
            None,
            None,
        );
        comfy::supervisor::ensure_running(app, db, processes, runtime)?
    };
    let missing = wait_for_node_types(app, port, required, 20);
    if missing.is_empty() {
        return Ok(port);
    }
    if force_restart {
        if missing.iter().any(|n| n.starts_with("AILab_QwenVL")) {
            clear_qwenvl_deps_marker(app);
        }
        return Err(missing_nodes_error(&missing, true));
    }
    emit_progress(
        app,
        PromptToolsStage::Restart,
        &format!(
            "Restarting ComfyUI to load missing nodes ({})…",
            missing.join(", ")
        ),
        None,
        None,
    );
    let port = comfy::supervisor::restart(app, db, processes, runtime)?;
    let still_missing = wait_for_node_types(app, port, required, 20);
    if !still_missing.is_empty() {
        if still_missing.iter().any(|n| n.starts_with("AILab_QwenVL")) {
            clear_qwenvl_deps_marker(app);
        }
        return Err(missing_nodes_error(&still_missing, false));
    }
    Ok(port)
}

fn hf_resolve_url(filename: &str) -> String {
    format!("https://huggingface.co/{QWENVL_HF_REPO}/resolve/main/{filename}")
}

/// Download HF transformers weights into models/LLM/Qwen-VL/<name>. Returns true if anything new.
fn ensure_qwenvl_weights(app: &AppHandle) -> Result<bool, String> {
    let installed = InstalledModels::load(app)?;
    if weights_ready(&installed) {
        return Ok(false);
    }
    let dir = qwenvl_model_dir(app)?;
    let rel_dir = qwenvl_rel_dir();
    let mut changed = false;
    let total = QWENVL_HF_FILES.len();
    for (i, &(filename, sha256)) in QWENVL_HF_FILES.iter().enumerate() {
        let dest = dir.join(filename);
        let url = hf_resolve_url(filename);
        if installed.file_ready(&rel_dir.join(filename), &url) {
            continue;
        }
        // On disk but not recorded (e.g. fetched by the QwenVL node itself): when a fresh
        // probe shows it is already the finished download, record it rather than fetching
        // gigabytes again, as a Download Manager step does.
        if download::already_downloaded(&url, &dest, Some(sha256)) {
            model_assets::record_download(app, &url, &dest, Some(sha256))?;
            continue;
        }
        let resume = download::part_path(&dest).is_file();
        emit_progress(
            app,
            PromptToolsStage::Download,
            &format!(
                "{} {filename} ({}/{})…",
                if resume { "Resuming" } else { "Downloading" },
                i + 1,
                total
            ),
            None,
            Some(filename),
        );
        download::download_file(app, &url, &dest, Some(sha256))?;
        if !download::local_file_complete(&dest) {
            return Err(format!(
                "download incomplete for {filename} - reopen Downloads / retry Image→Prompt to resume"
            ));
        }
        changed = true;
    }
    if !qwenvl_weights_ready(app) {
        return Err("Qwen3-VL-8B download finished but weights look incomplete".into());
    }
    Ok(changed)
}

/// Marker for QwenVL's pip step; holds the constraints hash it ran under.
const QWENVL_DEPS_MARKER: &str = ".oga_qwenvl_hf_deps";

/// Install ComfyUI-QwenVL's Python requirements without touching the portable's torch.
///
/// Re-runs whenever the deps marker doesn't carry the current constraints hash (new
/// ComfyUI pin, or a legacy marker from the old `--upgrade` install). Returns true
/// when pip ran, so callers know to restart ComfyUI.
pub fn install_qwenvl_python_deps(app: &AppHandle) -> Result<bool, String> {
    let root = portable_root(app)?;
    // Prior GGUF path wrote `.oga_qwenvl_deps` after llama-cpp install.
    let marker = root.join(QWENVL_DEPS_MARKER);
    let constraints = comfy::ensure_pip_constraints(app, &root)?;
    if constraints.marker_current(&marker) {
        return Ok(false);
    }
    let reqs = root
        .join("ComfyUI")
        .join("custom_nodes")
        .join("ComfyUI-QwenVL")
        .join("requirements.txt");
    if !reqs.is_file() {
        return Err(
            "ComfyUI-QwenVL requirements.txt missing - reinstall Prompt Tools / custom node".into(),
        );
    }
    let staged = comfy::stage_requirements_for_pip(&root, &reqs)?;
    let staged_s = staged
        .to_str()
        .ok_or("invalid staged QwenVL requirements path")?;
    emit_progress(
        app,
        PromptToolsStage::Install,
        "Installing Python dependencies…",
        None,
        Some("requirements.txt"),
    );
    // Killed (with what it started) when the job is paused or cancelled.
    let status = download::run_status(
        comfy::command_portable_python(&root)?.args(qwenvl_pip_args(staged_s, constraints.arg()?)),
    );
    let _ = std::fs::remove_file(&staged);
    let status = status.map_err(|e| format!("failed to run pip for QwenVL: {e}"))?;
    if !status.success() {
        return Err("QwenVL requirements.txt pip install failed".into());
    }
    comfy::verify_torch_cuda(app, &root)?;
    constraints.write_marker(&marker)?;
    Ok(true)
}

/// pip args for QwenVL. Never `--upgrade`: it applies to every line of the third-party
/// file, torch included. requirements.txt lists bare `transformers` and Comfy's embed
/// often has an older one; naming `transformers>=4.57.0` (Qwen3-VL's floor) still makes
/// pip upgrade just that package, and `-c` keeps its dependencies off torch & co.
fn qwenvl_pip_args<'a>(requirements: &'a str, constraints: &'a str) -> [&'a str; 10] {
    [
        "-s",
        "-m",
        "pip",
        "install",
        "--disable-pip-version-check",
        "-c",
        constraints,
        "transformers>=4.57.0",
        "-r",
        requirements,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qwenvl_pip_never_upgrades_and_always_constrains() {
        let args = qwenvl_pip_args("reqs.txt", "constraints.txt");
        assert!(!args
            .iter()
            .any(|a| a.starts_with("--upgrade") || *a == "-U"));
        let c = args.iter().position(|a| *a == "-c").expect("-c flag");
        assert_eq!(args[c + 1], "constraints.txt");
        let r = args.iter().position(|a| *a == "-r").expect("-r flag");
        assert_eq!(args[r + 1], "reqs.txt");
    }

    #[test]
    fn every_hub_file_pins_a_sha256() {
        for (filename, sha256) in QWENVL_HF_FILES {
            assert!(
                crate::download::is_sha256_hex(sha256),
                "{filename} has no valid sha256"
            );
        }
    }

    #[test]
    fn weights_are_ready_only_when_every_file_is_recorded() {
        let root = crate::user_packs::tests::temp_root("qwenvl-ledger");
        let files = download_files();
        assert_eq!(files.len(), QWENVL_HF_FILES.len());
        let mut rows = Vec::new();
        for f in &files {
            let key = crate::db::asset_key(f.rel.to_str().unwrap()).unwrap();
            assert!(
                key.starts_with("LLM/Qwen-VL/Qwen3-VL-8B-Instruct/"),
                "{key}"
            );
            let dest = root.join(&f.rel);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::write(&dest, b"x").unwrap();
            rows.push(crate::db::ModelAsset {
                rel_path: key,
                url: f.url.clone(),
                size: 1,
                sha256: None,
                completed_at: 0,
            });
        }
        assert!(!weights_ready(&InstalledModels::empty(&root)));
        assert!(weights_ready(&InstalledModels::new(
            root.clone(),
            rows.clone()
        )));
        rows.pop();
        assert!(!weights_ready(&InstalledModels::new(root.clone(), rows)));
        let _ = fs::remove_dir_all(&root);
    }
}
