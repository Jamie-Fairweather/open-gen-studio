use super::state::AppState;
use super::util::run_blocking;
use crate::comfy_queue;
use crate::db::Job;
use crate::download_manager::{self, DownloadSpec, EnsureOpts};
use crate::job_spawn;
use crate::job_workers::JobWorkerKind;
use crate::prompt_tools::{self, PromptToolWeightInfo};
use crate::relocating;
use tauri::{AppHandle, Emitter, Manager, State};

#[tauri::command]
#[specta::specta]
pub async fn list_prompt_tool_weights(app: AppHandle) -> Result<Vec<PromptToolWeightInfo>, String> {
    run_blocking(move || prompt_tools::list_weights(&app)).await
}

/// Enqueue Prompt Tools provider install via Download Manager.
#[tauri::command]
#[specta::specta]
pub async fn ensure_prompt_tools_provider(
    app: AppHandle,
    provider_id: String,
) -> Result<(), String> {
    run_blocking(move || {
        let _ = download_manager::ensure(
            &app,
            DownloadSpec::PromptTools {
                provider: provider_id,
            },
            EnsureOpts::default(),
        )?;
        Ok(())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn save_temp_tool_image(
    app: AppHandle,
    bytes: Vec<u8>,
    ext: String,
) -> Result<String, String> {
    run_blocking(move || prompt_tools::save_temp_image(&app, bytes, &ext)).await
}

/// Queue image→prompt utility job; returns job immediately; result via jobs://progress.
#[tauri::command]
#[specta::specta]
pub fn run_image_to_prompt(
    app: AppHandle,
    state: State<'_, AppState>,
    args: prompt_tools::RunImageToPromptArgs,
) -> Result<Job, String> {
    relocating::ensure_not_relocating()?;
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(crate::comfy::ENGINE)?
            .ok_or_else(|| "ComfyUI is not installed - open Settings to install".to_string())?
    };
    runtime.ensure_installed()?;

    let params = serde_json::to_string(&args).unwrap_or_else(|_| "{}".into());
    let job = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.create_job("prompt-tool", &params)?
    };
    let _ = app.emit("jobs://updated", &job);
    {
        let mut cancelled = state.cancelled_jobs.lock().map_err(|e| e.to_string())?;
        cancelled.remove(&job.id);
    }

    let app_bg = app.clone();
    let job_bg = job.clone();
    let runtime_bg = runtime.clone();
    let worker = state.job_workers.enter(&job.id, JobWorkerKind::PromptTool);
    std::thread::spawn(move || {
        let _worker = worker;
        let state = app_bg.state::<AppState>();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            comfy_queue::run_with_slot(
                &app_bg,
                &job_bg.id,
                "prompt-tool",
                "Image to Prompt",
                || {
                    prompt_tools::run_image_to_prompt(
                        &app_bg,
                        &state.db,
                        &state.processes,
                        &state.cancelled_jobs,
                        &job_bg,
                        &args,
                        &runtime_bg,
                    )
                },
            )
        }))
        .unwrap_or_else(|_| Err("Prompt Tools worker crashed".into()));
        job_spawn::finish_prompt_tool_job(&app_bg, &state, &job_bg, result);
    });

    Ok(job)
}

#[tauri::command]
#[specta::specta]
pub fn run_prompt_enhance(
    app: AppHandle,
    state: State<'_, AppState>,
    args: prompt_tools::RunPromptEnhanceArgs,
) -> Result<Job, String> {
    relocating::ensure_not_relocating()?;
    let runtime = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_runtime_by_engine(crate::comfy::ENGINE)?
            .ok_or_else(|| "ComfyUI is not installed - open Settings to install".to_string())?
    };
    runtime.ensure_installed()?;

    let params = serde_json::to_string(&args).unwrap_or_else(|_| "{}".into());
    let job = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.create_job("prompt-tool", &params)?
    };
    let _ = app.emit("jobs://updated", &job);
    {
        let mut cancelled = state.cancelled_jobs.lock().map_err(|e| e.to_string())?;
        cancelled.remove(&job.id);
    }

    let app_bg = app.clone();
    let job_bg = job.clone();
    let runtime_bg = runtime.clone();
    let worker = state.job_workers.enter(&job.id, JobWorkerKind::PromptTool);
    std::thread::spawn(move || {
        let _worker = worker;
        let state = app_bg.state::<AppState>();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            comfy_queue::run_with_slot(
                &app_bg,
                &job_bg.id,
                "prompt-tool",
                "Prompt Enhancer",
                || {
                    prompt_tools::run_prompt_enhance(
                        &app_bg,
                        &state.db,
                        &state.processes,
                        &state.cancelled_jobs,
                        &job_bg,
                        &args,
                        &runtime_bg,
                    )
                },
            )
        }))
        .unwrap_or_else(|_| Err("Prompt Tools worker crashed".into()));
        job_spawn::finish_prompt_tool_job(&app_bg, &state, &job_bg, result);
    });

    Ok(job)
}
