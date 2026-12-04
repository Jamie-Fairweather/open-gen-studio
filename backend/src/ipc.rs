//! Shared IPC event/status DTOs (and helpers) used by emitters + Specta export.
//!
//! Command bindings + most types come from tauri-specta (`npm run ipc:types` /
//! debug export). Types that only appear on events are registered via
//! `commands::specta_builder().typ::<…>()`. The GPU job events (`jobs://…`) and the
//! download events (`downloads://…`) are typed tauri-specta events, registered with
//! `.events(…)`, and emitted with `Event::emit`.

use crate::db::{Job, JobStatus, PageCursor};
use crate::prompt_tools::PromptToolResult;
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri_specta::Event;

/// `jobs://progress` payload (generate + prompt tools).
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://progress")]
#[serde(rename_all = "camelCase")]
pub struct JobProgress {
    /// Host job id this event belongs to.
    pub job_id: String,
    /// Stage id (`start`, `step`, `preview`, `done`, `error`, …).
    pub stage: String,
    /// Human-readable status line for the toast / runtime strip.
    pub message: String,
    /// Current sampler step when `stage` is `step`.
    #[serde(default)]
    pub step: Option<u32>,
    /// Sampler step count when `stage` is `step`.
    #[serde(default)]
    pub max: Option<u32>,
    /// Live-preview file under the gallery previews dir.
    #[serde(default)]
    pub preview_path: Option<String>,
    /// Prompt-tools text result when the job produced a string.
    #[serde(default)]
    pub text: Option<String>,
    /// Structured prompt-tools result (enhance / image-to-prompt).
    #[serde(default)]
    pub result: Option<PromptToolResult>,
}

impl JobProgress {
    /// Progress event with no step / preview / result yet.
    pub fn new(
        job_id: impl Into<String>,
        stage: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            job_id: job_id.into(),
            stage: stage.into(),
            message: message.into(),
            step: None,
            max: None,
            preview_path: None,
            text: None,
            result: None,
        }
    }
}

/// `loras://progress` payload.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoraProgress {
    /// Official or user LoRA pack id.
    pub lora_id: String,
    /// Recipe arch this variant is installing for.
    pub arch: crate::recipe::RecipeArch,
    /// Install stage (`download`, `done`, `error`, …).
    pub stage: String,
    /// Status line for the catalog toast.
    pub message: String,
    /// Weight filename when a specific file is in flight.
    #[serde(default)]
    pub filename: Option<String>,
}

/// `prompt-tools://progress` payload.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptToolsProgress {
    /// Ensure / run stage (`download`, `python`, `done`, `error`, …).
    pub stage: String,
    /// Status line for the tools toast.
    pub message: String,
    /// Weight id being installed or used.
    pub model_id: String,
    /// Provider that owns the weight (`qwenvl`, …).
    #[serde(default)]
    pub provider_id: Option<String>,
    /// Weight filename when a specific file is in flight.
    #[serde(default)]
    pub filename: Option<String>,
}

/// Return type of `comfyui_status`.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ComfyStatus {
    /// The ComfyUI process this app spawned is running (may still be booting).
    pub process_alive: bool,
    /// `/system_stats` on `port` answered and identified as the ComfyUI this app spawned.
    pub healthy: bool,
    /// Free port picked for this launch; `None` while none of ours is running.
    pub port: Option<u16>,
    /// DB row for this install, when one exists.
    pub runtime: Option<crate::db::RuntimeInstall>,
}

/// What the user asked the running GPU job to do. It keeps running, and holding the GPU lane,
/// until its work returns; the worker then records how it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum JobStopRequest {
    /// Pause: parked as `paused` if the work stopped, `completed` if it had already finished.
    Pause,
    /// Cancel: recorded as `cancelled` once the work stops.
    Cancel,
}

/// One entry in the serial ComfyUI work queue (`jobs://queue`).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobQueueItem {
    /// Host job id.
    pub job_id: String,
    /// Queue kind (`generate`, `prompt-tools`, …).
    pub kind: String,
    /// Short chip label.
    pub label: String,
    /// `running` or `paused` for the job holding the GPU lane, `queued` for the rest.
    pub status: JobStatus,
    /// Set while the running job was asked to pause or cancel and has not stopped yet. It
    /// keeps the GPU lane until then.
    pub stopping: Option<JobStopRequest>,
    /// Truncated positive prompt (generate / enhance), when known.
    pub prompt: Option<String>,
    /// Compact settings line, e.g. `1024×1024 · seed 0`.
    pub meta: Option<String>,
}

/// `jobs://queue` payload: generate + Prompt Tools jobs waiting for / holding the GPU lane.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://queue")]
#[serde(rename_all = "camelCase")]
pub struct JobQueueSnapshot {
    /// Queue in display order (running or paused first, then waiting in queue order).
    pub items: Vec<JobQueueItem>,
}

/// `jobs://updated` payload: a GPU job row after its status or fields changed.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://updated")]
pub struct JobUpdated(pub Job);

/// `jobs://history` (no payload): finished jobs changed, so History should reload.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[tauri_specta(event_name = "jobs://history")]
pub struct JobHistoryChanged;

/// Finished job row for the expand History view (with linked gallery items).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobHistoryItem {
    /// Host job id.
    pub job_id: String,
    /// Job kind (`generate`, `prompt-tools`, …).
    pub kind: String,
    /// Short history-row label.
    pub label: String,
    /// Terminal status (`completed`, `failed`, `cancelled`).
    pub status: JobStatus,
    /// Failure text when `status` is `failed`.
    pub error: Option<String>,
    /// Original submit params (JSON object as a string).
    pub params_json: String,
    /// Unix seconds when the job was created.
    pub created_at: i64,
    /// Unix seconds of the last status write.
    pub updated_at: i64,
    /// Gallery rows produced by this job (empty if none / deleted).
    pub gallery_items: Vec<crate::db::GalleryItem>,
}

/// One page of finished jobs for History (`list_job_history`), newest first.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct JobHistoryPage {
    /// This page's rows, each with only its own gallery rows.
    pub items: Vec<JobHistoryItem>,
    /// Pass back as `before` for the next page; `None` on the last page.
    pub next: Option<PageCursor>,
    /// Finished jobs across every page.
    pub total: u32,
    /// Failed or cancelled jobs across every page (what Purge removes).
    pub purgeable: u32,
}

/// One page of the gallery (`list_gallery`), newest first.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct GalleryPage {
    /// This page's rows.
    pub items: Vec<crate::db::GalleryItem>,
    /// Pass back as `before` for the next page; `None` on the last page.
    pub next: Option<PageCursor>,
}

/// First line of the consts appended after the Specta output; everything from here is ours.
const GENERATED_CONSTS_MARKER: &str = "/** Closed set of recipe arch ids";

/// Append Rust-owned consts (`RECIPE_ARCHES`, `RECIPE_ARCH_DEFAULTS`,
/// `FALLBACK_ARCH_DEFAULTS`, `DEFAULT_UPSCALE_MODEL_ID`, `IMAGE_TO_PROMPT_SECTIONS`)
/// to a Specta-generated TypeScript file.
///
/// # Errors
///
/// Returns an error if the file cannot be read or rewritten.
pub fn append_generated_consts(ts_path: &std::path::Path) -> Result<(), String> {
    use crate::recipe::RecipeArch;
    use std::fs;
    use std::io::Write;

    let mut body = fs::read_to_string(ts_path).map_err(|e| e.to_string())?;
    // Drop a previous stamp if regenerating over an existing file.
    if let Some(idx) = body.find(GENERATED_CONSTS_MARKER) {
        body.truncate(idx);
    } else if let Some(idx) = body.find("export const RECIPE_ARCHES") {
        body.truncate(idx);
    }
    body = body.trim_end().to_string();
    body.push('\n');

    let items = RecipeArch::ALL
        .iter()
        .map(|a| format!("  \"{}\"", a.as_str()))
        .collect::<Vec<_>>()
        .join(",\n");

    let mut file = fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(ts_path)
        .map_err(|e| e.to_string())?;

    writeln!(
        file,
        "{body}\n\
         /** Closed set of recipe arch ids - generated from `RecipeArch::ALL`. */\n\
         export const RECIPE_ARCHES = [\n{items}\n] as const satisfies readonly RecipeArch[]\n\n\
         {defaults}\n\n\
         {sections}",
        defaults = crate::recipe::typescript_defaults_consts().trim_end(),
        sections = crate::prompt_tools::typescript_sections_const().trim_end()
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

/// Export TypeScript bindings (commands + types + generated consts) into
/// `frontend/lib/generated/`. Only the `export-ipc` binary (`bun run ipc:types`)
/// should call this; tests use a temp dir so they never touch tracked files.
///
/// # Errors
///
/// Returns an error if Specta export fails or the generated files cannot be written.
pub fn export_typescript_bindings() -> Result<(), String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../frontend/lib/generated");
    export_typescript_bindings_to(&dir)
}

/// Write `bindings.ts` (+ generated consts) and the legacy `ipc.ts` re-export into `dir`.
fn export_typescript_bindings_to(dir: &Path) -> Result<(), String> {
    use specta_typescript::Typescript;

    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let out = dir.join("bindings.ts");

    let builder = crate::commands::specta_builder()
        .dangerously_cast_bigints_to_number()
        .disable_serde_phases();
    builder
        .export(Typescript::default(), &out)
        .map_err(|e| e.to_string())?;

    append_generated_consts(&out)?;

    // Keep legacy path as a thin re-export so old imports keep working during migration.
    fs::write(
        dir.join("ipc.ts"),
        "// Regenerated by `npm run ipc:types` - do not edit.\n\
         // Prefer `@/lib/generated/bindings` (commands + types).\n\
         export * from \"./bindings\"\n",
    )
    .map_err(|e| e.to_string())?;

    Ok(())
}

use std::fs;
use std::path::Path;

#[cfg(test)]
mod export_tests {
    use std::fs;

    /// Export into a temp dir (never `frontend/lib/generated/`) and check the
    /// files look like real bindings.
    #[test]
    fn export_ipc_types_to_temp_dir() {
        let dir = std::env::temp_dir().join(format!("ogs-ipc-export-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);

        super::export_typescript_bindings_to(&dir).expect("export TypeScript IPC bindings");

        let bindings = fs::read_to_string(dir.join("bindings.ts")).expect("bindings.ts written");
        assert!(bindings.contains("export const commands"));
        assert!(bindings.contains("export type RecipeArch"));
        assert_eq!(bindings.matches("export const RECIPE_ARCHES").count(), 1);
        assert!(bindings.contains("export type ArchDefaults"));
        assert_eq!(
            bindings
                .matches("export const RECIPE_ARCH_DEFAULTS")
                .count(),
            1
        );
        assert_eq!(
            bindings
                .matches("export const DEFAULT_UPSCALE_MODEL_ID")
                .count(),
            1
        );
        assert_eq!(
            bindings
                .matches("export const IMAGE_TO_PROMPT_SECTIONS")
                .count(),
            1
        );
        let ipc = fs::read_to_string(dir.join("ipc.ts")).expect("ipc.ts written");
        assert!(ipc.contains("export * from \"./bindings\""));

        let _ = fs::remove_dir_all(&dir);
    }
}
