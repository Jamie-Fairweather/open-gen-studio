//! Which Prompt Tools models are installed, which one a run uses, and the checks a tool run
//! makes before it submits (ComfyUI started, its nodes loaded). A run never installs: the
//! Download Manager does, through each model's Catalog row.

use super::models::{active_model, recommended_model, PromptToolsModelId};
use super::types::{PromptToolsModelInfo, PromptToolsModels};
use crate::comfy::supervisor::StartReason;
use crate::comfy::{self, ProcessState};
use crate::commands::AppState;
use crate::db::{Db, RuntimeInstall};
use crate::generate;
use crate::gpu;
use crate::ipc::{JobProgress, JobStage};
use crate::model_assets::{InstalledModels, KnownFile};
use serde_json::Value;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Setting that holds the model the user chose for Prompt Tools (a [`PromptToolsModelId`]).
/// Written only by [`set_active_model`].
const SETTING_ACTIVE_MODEL: &str = "prompt_tools_model";

/// Report a tool run's step on `jobs://progress`, under its own job id, so the screens show
/// it on the tool that started the job (not whichever tool happens to be busy).
pub(crate) fn report_run(app: &AppHandle, job_id: &str, stage: JobStage, message: &str) {
    let _ = JobProgress::prompt_tools(job_id, stage, message).emit(app);
}

/// Report that a tool run has written `written` tokens of at most `most`, as a `step` event
/// that keeps the run's line (`message`), so the screen can move a bar under it.
pub(crate) fn report_tokens(app: &AppHandle, job_id: &str, message: &str, written: u32, most: u32) {
    let _ = token_progress(job_id, message, written, most).emit(app);
}

/// The `step` event [`report_tokens`] sends.
fn token_progress(job_id: &str, message: &str, written: u32, most: u32) -> JobProgress {
    JobProgress {
        step: Some(written),
        max: Some(most),
        ..JobProgress::prompt_tools(job_id, JobStage::Step, message)
    }
}

/// Every Prompt Tools model file: where it goes under the models folder and its link.
pub(crate) fn download_files() -> Vec<KnownFile> {
    PromptToolsModelId::ALL
        .iter()
        .map(|m| m.known_file())
        .collect()
}

/// `(label, url, dest, sha256)` of `model`'s file, for its Catalog row's download step.
///
/// # Errors
/// When the models folder can't be found or created.
pub fn http_files(
    app: &AppHandle,
    model: PromptToolsModelId,
) -> Result<Vec<(String, String, PathBuf, &'static str)>, String> {
    let dest = comfy::models_dir(app)?.join(model.rel_path());
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    Ok(vec![(
        model.clip_name().to_string(),
        model.url(),
        dest,
        model.sha256(),
    )])
}

/// The installed models, largest first.
fn installed_models(installed: &InstalledModels) -> Vec<PromptToolsModelId> {
    PromptToolsModelId::ALL
        .into_iter()
        .filter(|m| m.ready(installed))
        .collect()
}

/// True when `model` is installed.
pub fn model_ready(app: &AppHandle, model: PromptToolsModelId) -> bool {
    InstalledModels::load(app).is_ok_and(|installed| model.ready(&installed))
}

/// The GPU memory the recommendation goes by (detected once per launch).
fn vram_bytes() -> Option<u64> {
    gpu::vram_bytes(&gpu::detect_gpus())
}

/// The model the user chose, as saved; `None` when nothing (or something unknown) is saved.
fn saved_model(app: &AppHandle) -> Result<Option<PromptToolsModelId>, String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    Ok(db
        .get_setting(SETTING_ACTIVE_MODEL)?
        .as_deref()
        .and_then(PromptToolsModelId::parse))
}

/// The installed model a run uses when it names none (see [`active_model`]); `None` when
/// no model is installed.
///
/// # Errors
/// When the library can't be read.
fn resolve_active_model(app: &AppHandle) -> Result<Option<PromptToolsModelId>, String> {
    let installed = installed_models(&InstalledModels::load(app)?);
    if installed.is_empty() {
        return Ok(None);
    }
    Ok(active_model(
        saved_model(app)?,
        recommended_model(vram_bytes()),
        &installed,
    ))
}

/// Save `model` as the one Prompt Tools use. Refused while it isn't installed.
///
/// # Errors
/// When the model isn't installed or the library can't be written.
pub fn set_active_model(app: &AppHandle, model: PromptToolsModelId) -> Result<(), String> {
    if !model_ready(app, model) {
        return Err(format!(
            "{} isn't installed. Install it first, then choose it.",
            model.name()
        ));
    }
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.set_setting(SETTING_ACTIVE_MODEL, model.as_str())
}

/// The model list the screens show, given what is `installed`, the saved choice and the
/// GPU memory.
fn models_view(
    installed: &[PromptToolsModelId],
    saved: Option<PromptToolsModelId>,
    vram_bytes: Option<u64>,
) -> PromptToolsModels {
    let recommended = recommended_model(vram_bytes);
    PromptToolsModels {
        models: PromptToolsModelId::ALL
            .into_iter()
            .map(|id| PromptToolsModelInfo {
                id,
                name: id.name().into(),
                download_bytes: id.download_bytes(),
                vram_gb: id.vram_gb(),
                ready: installed.contains(&id),
                recommended: id == recommended,
                license: id.license().to_license(),
            })
            .collect(),
        recommended,
        active: active_model(saved, recommended, installed),
        vram_bytes,
    }
}

/// The Prompt Tools models, which suits this PC, and which one runs use.
///
/// # Errors
/// When the library can't be read.
pub fn list_models(app: &AppHandle) -> Result<PromptToolsModels, String> {
    let installed = installed_models(&InstalledModels::load(app)?);
    Ok(models_view(&installed, saved_model(app)?, vram_bytes()))
}

/// The model a run of `requested` uses: that one when it is installed, the active one when
/// none is named. Refused, in plain words, when it isn't installed or no model is.
///
/// # Errors
/// When the model isn't installed, none is, or the library can't be read.
pub fn model_for_run(
    app: &AppHandle,
    requested: Option<PromptToolsModelId>,
) -> Result<PromptToolsModelId, String> {
    match requested {
        Some(model) if model_ready(app, model) => Ok(model),
        Some(model) => Err(format!(
            "{} isn't installed. Install it from Image to Prompt or Prompt Enhancer, or choose \
             another model.",
            model.name()
        )),
        None => resolve_active_model(app)?.ok_or_else(|| {
            "No Prompt Tools model is installed. Install one from Image to Prompt or Prompt \
             Enhancer first."
                .into()
        }),
    }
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
            StartReason::NodesChanged => "Restarting ComfyUI to load newly installed nodes…",
            StartReason::LaunchOptionsChanged => "Restarting ComfyUI with your new settings…",
        };
        report_run(app, job_id, JobStage::Start, message);
    })
}

/// Fail before submitting a tool graph that ComfyUI can't run. The graphs use only
/// ComfyUI's built-in nodes, so a missing one means ComfyUI is older than our pin (or
/// broken): [`generate::missing_nodes_error`] says so. `feature` names who asked
/// (`"Prompt Tools"`, `"Chat"`) in the log.
pub(crate) fn check_tool_nodes_loaded(
    port: u16,
    workflow: &Value,
    feature: &str,
) -> Result<(), String> {
    let missing = generate::missing_node_types(port, workflow)?;
    if missing.is_empty() {
        return Ok(());
    }
    log::error!("{}", missing_nodes_log(feature, &missing));
    Err(generate::missing_nodes_error(&missing))
}

/// The log line for `feature`'s graph missing the node types `missing`.
fn missing_nodes_log(feature: &str, missing: &[String]) -> String {
    format!("ComfyUI lacks {feature} node types {missing:?}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::JobKind;
    use PromptToolsModelId::{Qwen4B, Qwen9B};

    const GB: u64 = 1024 * 1024 * 1024;

    #[test]
    fn tokens_written_go_to_the_tool_as_a_step_under_its_running_line() {
        let p = token_progress("job-1", "Thinking before answering…", 312, 4096);
        assert_eq!(p.job_id, "job-1");
        assert_eq!(p.kind, JobKind::PromptTools);
        assert_eq!(p.stage, JobStage::Step);
        assert_eq!(p.message, "Thinking before answering…");
        assert_eq!((p.step, p.max), (Some(312), Some(4096)));
        assert_eq!(p.reasoning, None);
    }

    #[test]
    fn the_missing_nodes_log_names_who_asked() {
        let missing = vec!["TextGenerateV2".to_string()];
        assert_eq!(
            missing_nodes_log("Chat", &missing),
            r#"ComfyUI lacks Chat node types ["TextGenerateV2"]"#
        );
        assert!(missing_nodes_log("Prompt Tools", &missing).contains("Prompt Tools node types"));
    }

    #[test]
    fn the_view_flags_the_recommended_model_and_the_active_one() {
        // A 24 GB card with only the 4B installed: the 9B is recommended, the 4B runs.
        let view = models_view(&[Qwen4B], None, Some(24 * GB));
        assert_eq!(view.recommended, Qwen9B);
        assert_eq!(view.active, Some(Qwen4B));
        assert_eq!(view.vram_bytes, Some(24 * GB));
        let rows: Vec<(PromptToolsModelId, bool, bool)> = view
            .models
            .iter()
            .map(|m| (m.id, m.ready, m.recommended))
            .collect();
        assert_eq!(rows, [(Qwen9B, false, true), (Qwen4B, true, false)]);
        assert_eq!(view.models[0].vram_gb, 12);
        assert_eq!(view.models[1].vram_gb, 8);
        assert!(view.models.iter().all(|m| m.download_bytes > 0));

        // Unknown VRAM, nothing installed: the 4B is recommended and nothing runs.
        let view = models_view(&[], Some(Qwen9B), None);
        assert_eq!(view.recommended, Qwen4B);
        assert_eq!(view.active, None);

        // Both installed: the saved choice runs.
        let view = models_view(&[Qwen9B, Qwen4B], Some(Qwen4B), Some(16 * GB));
        assert_eq!(view.active, Some(Qwen4B));
    }

    #[test]
    fn download_files_are_both_models() {
        let files = download_files();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0], Qwen9B.known_file());
        assert_eq!(files[1], Qwen4B.known_file());
    }
}
