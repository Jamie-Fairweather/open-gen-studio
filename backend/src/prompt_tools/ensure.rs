//! Provider readiness, the pip step of the Prompt Tools install, and the checks a tool
//! run makes before it submits (ComfyUI up to date, its nodes loaded). A run never installs.

use super::types::{
    PromptToolsWeightInfo, QWENVL_HF_FILES, QWENVL_HF_REPO, QWENVL_HF_REVISION, QWENVL_MODEL_ID,
    QWENVL_MODEL_NAME, QWENVL_PROVIDER_IDS,
};
use crate::comfy::supervisor::StartReason;
use crate::comfy::{self, ProcessState};
use crate::db::{Db, JobKind, RuntimeInstall};
use crate::generate;
use crate::ipc::{JobProgress, JobStage, PromptToolsProgress, PromptToolsStage};
use crate::model_assets::{InstalledModels, KnownFile};
use crate::pins;
use crate::upscale;
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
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

/// Report a tool run's step on `jobs://progress`, under its own job id, so the screens show
/// it on the tool that started the job (not whichever tool happens to be busy).
pub(crate) fn report_run(app: &AppHandle, job_id: &str, stage: JobStage, message: &str) {
    let _ = JobProgress::new(job_id, JobKind::PromptTools, stage, message).emit(app);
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

/// True for a tool provider id that names the QwenVL install (see [`QWENVL_PROVIDER_IDS`]).
pub fn is_qwenvl_provider(provider_id: &str) -> bool {
    QWENVL_PROVIDER_IDS.contains(&provider_id)
}

/// True when the install `provider_id` names is ready; false for an id that names none.
pub fn provider_ready(app: &AppHandle, provider_id: &str) -> bool {
    is_qwenvl_provider(provider_id) && qwenvl_ready(app)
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

pub fn list_weights(app: &AppHandle) -> Result<Vec<PromptToolsWeightInfo>, String> {
    let ready = qwenvl_ready(app);
    let name = "Qwen3-VL-8B Instruct (4-bit)".to_string();
    // Per-tool rows (shared weights today) so each tool can gate on its own provider id.
    Ok(vec![
        PromptToolsWeightInfo {
            id: "image-to-prompt".into(),
            name: name.clone(),
            description: "Required for Image to Prompt".into(),
            ready,
            provider: "qwenvl".into(),
        },
        PromptToolsWeightInfo {
            id: "prompt-enhance".into(),
            name,
            description: "Required for Prompt Enhancer".into(),
            ready,
            provider: "enhancer".into(),
        },
    ])
}

/// Port of our ComfyUI for a tool run, starting it first, or restarting it when custom nodes
/// were installed since it started (it loads them only at start).
pub(crate) fn start_comfy(
    app: &AppHandle,
    job_id: &str,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
) -> Result<u16, String> {
    comfy::supervisor::ensure_running(app, db, processes, runtime, |reason| {
        let message = match reason {
            StartReason::NotRunning => "Starting runtime…",
            StartReason::NodesChanged => "Restarting ComfyUI to load Prompt Tools nodes…",
            StartReason::LaunchOptionsChanged => "Restarting ComfyUI with your new settings…",
        };
        report_run(app, job_id, JobStage::Start, message);
    })
}

/// Fail before submitting a tool graph that ComfyUI can't run. ComfyUI imports custom nodes
/// before it answers at all, so a node still missing once it is up failed to import: waiting
/// or restarting would not bring it.
///
/// When the QwenVL nodes are the missing ones, the most likely cause is a broken or missing
/// Python package, so its deps marker is cleared: the tool then reads "not installed" and
/// installing it again re-runs pip (with ComfyUI stopped, keeping pip's output).
pub(crate) fn check_tool_nodes_loaded(
    app: &AppHandle,
    port: u16,
    workflow: &Value,
) -> Result<(), String> {
    let missing = generate::missing_node_types(port, workflow)?;
    if missing.is_empty() {
        return Ok(());
    }
    log::error!("ComfyUI lacks Prompt Tools node types {missing:?}");
    if missing
        .iter()
        .any(|n| pins::pin_id_for_class(n) == Some("qwenvl"))
    {
        clear_qwenvl_deps_marker(app);
    }
    Err(generate::missing_nodes_error(&missing))
}

fn clear_qwenvl_deps_marker(app: &AppHandle) {
    if let Ok(root) = portable_root(app) {
        let _ = fs::remove_file(root.join(QWENVL_DEPS_MARKER));
    }
}

/// Download link for one hub file, at the pinned commit its hash was taken from.
fn hf_resolve_url(filename: &str) -> String {
    format!("https://huggingface.co/{QWENVL_HF_REPO}/resolve/{QWENVL_HF_REVISION}/{filename}")
}

/// Marker for QwenVL's pip step; holds the constraints hash it ran under.
const QWENVL_DEPS_MARKER: &str = ".oga_qwenvl_hf_deps";

/// Install ComfyUI-QwenVL's Python requirements without touching the portable's torch.
///
/// Re-runs whenever the deps marker doesn't carry the current constraints hash (new
/// ComfyUI pin, or a legacy marker from the old `--upgrade` install). pip runs with ComfyUI
/// stopped ([`comfy::run_pip_install`]); ComfyUI starts again for the next job.
///
/// # Errors
/// The node's requirements.txt is missing, pip failed (with the end of its output), or the
/// GPU check after it failed.
pub fn install_qwenvl_python_deps(app: &AppHandle) -> Result<(), String> {
    let root = portable_root(app)?;
    // Prior GGUF path wrote `.oga_qwenvl_deps` after llama-cpp install.
    let marker = root.join(QWENVL_DEPS_MARKER);
    let constraints = comfy::ensure_pip_constraints(app, &root)?;
    if constraints.marker_current(&marker) {
        return Ok(());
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
    let constraints_arg = constraints.arg()?;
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
    let installed = comfy::run_pip_install(
        app,
        &root,
        "Prompt Tools (QwenVL)",
        &qwenvl_pip_args(staged_s, constraints_arg),
    );
    let _ = fs::remove_file(&staged);
    installed?;
    comfy::verify_torch_gpu(app, &root)?;
    constraints.write_marker(&marker)
}

/// `pip install` args for QwenVL. Never `--upgrade`: it applies to every line of the
/// third-party file, torch included. requirements.txt lists bare `transformers` and Comfy's
/// embed often has an older one; naming `transformers>=4.57.0` (Qwen3-VL's floor) still
/// makes pip upgrade just that package, and `-c` keeps its dependencies off torch & co.
fn qwenvl_pip_args<'a>(requirements: &'a str, constraints: &'a str) -> [&'a str; 5] {
    [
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
    fn hub_files_download_from_the_pinned_commit() {
        // The hashes are for one commit; a branch link would fail them after a re-upload.
        for (file, (filename, _)) in download_files().iter().zip(QWENVL_HF_FILES) {
            assert!(
                crate::providers::hf_link_names_commit(&file.url),
                "{}",
                file.url
            );
            assert!(
                file.url
                    .ends_with(&format!("/resolve/{QWENVL_HF_REVISION}/{filename}")),
                "{}",
                file.url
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
