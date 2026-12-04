use crate::blueprints;
use crate::comfy::{self, ProcessState};
use crate::db::{Db, GalleryItem, Job, RuntimeInstall, RuntimeStatus};
use crate::generate::api::{cancel_prompt, download_view, queue_prompt};
use crate::generate::gallery::{
    gallery_day_dir, next_gallery_dest, remove_comfy_output, write_gallery_thumbnail,
};
use crate::generate::types::ComfyImageRef;
use crate::generate::wait::{connect_comfy_ws, job_cancelled, wait_for_outputs};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

/// A generate job fails only after ComfyUI shows no sign of working on it for this long.
/// There is no overall limit: a big model load or a slow sampler can take as long as it needs
/// while ComfyUI keeps reporting progress.
const GENERATE_IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);

/// What a finished generate job saved.
pub struct GenerateOutput {
    /// Gallery rows for the images that were saved.
    pub items: Vec<GalleryItem>,
    /// Set when only part of a batch was saved: which images are missing and why. The job
    /// still counts as completed, with this note as its message.
    pub warning: Option<String>,
}

/// Turn per-image save results into the job result. All saved is a plain success, some saved
/// is a success with a warning, and nothing saved is a failure.
fn batch_outcome<T>(
    saved: Vec<T>,
    mut failures: Vec<String>,
) -> Result<(Vec<T>, Option<String>), String> {
    if failures.is_empty() {
        return Ok((saved, None));
    }
    let total = saved.len() + failures.len();
    if saved.is_empty() {
        if total == 1 {
            return Err(failures.remove(0));
        }
        return Err(format!(
            "None of the {total} images could be saved: {}",
            failures.join("; ")
        ));
    }
    let warning = format!(
        "Saved {} of {total} images. Not saved: {}",
        saved.len(),
        failures.join("; ")
    );
    Ok((saved, Some(warning)))
}

/// `seed: 0` means “pick a random seed” (common Comfy / UI convention).
/// Returns true when a concrete seed was written (caller should persist params).
pub fn resolve_random_seeds(values: &mut HashMap<String, Value>) -> bool {
    let Some(seed) = values.get("seed") else {
        return false;
    };
    let is_zero = match seed {
        Value::Number(n) => {
            n.as_i64() == Some(0) || n.as_u64() == Some(0) || n.as_f64().is_some_and(|f| f == 0.0)
        }
        Value::String(s) => {
            let t = s.trim();
            t == "0" || t.parse::<f64>().is_ok_and(|f| f == 0.0)
        }
        _ => false,
    };
    if !is_zero {
        return false;
    }
    // Keep within JS-safe integer range for UI reuse.
    let random = (Uuid::new_v4().as_u128() % 9_007_199_254_740_991) as i64;
    // Avoid landing on 0 again (would look like “random” on reuse).
    let random = if random == 0 { 1 } else { random };
    values.insert("seed".into(), json!(random));
    true
}

/// Install every managed custom-node pack the compiled graph needs into the
/// same portable tree `start` loads. Returns true when a pack was missing
/// (Comfy must restart to register the new `class_type`).
fn ensure_workflow_extensions(app: &AppHandle, workflow: &Value) -> Result<bool, String> {
    let mut changed = false;
    for id in crate::pins::managed_pin_ids_for_workflow(workflow) {
        if !crate::upscale::managed_node_at_pin(app, id) {
            changed = true;
        }
        match id {
            "supir" => crate::upscale::ensure_supir_custom_node(app)?,
            _ => crate::upscale::ensure_pinned_node(app, id)?,
        }
    }
    Ok(changed)
}

fn persist_generate_values(db: &Mutex<Db>, job: &Job, values: &HashMap<String, Value>) {
    let Ok(mut params) = serde_json::from_str::<Value>(&job.params_json) else {
        return;
    };
    let Some(obj) = params.as_object_mut() else {
        return;
    };
    let map: serde_json::Map<String, Value> =
        values.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    obj.insert("values".into(), Value::Object(map));
    if let Ok(db) = db.lock() {
        let _ = db.update_job_params(&job.id, &params.to_string());
    }
}

/// Spawn our ComfyUI, wait until it answers as ours, and mark the runtime running on the port
/// it got (so the UI clears the "Starting runtime…" toast). Returns that port.
fn start_and_wait(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    runtime: &RuntimeInstall,
) -> Result<u16, String> {
    comfy::start(app, processes, runtime)?;
    let port = comfy::wait_until_healthy(processes, 90)?;
    {
        let db = db.lock().map_err(|e| e.to_string())?;
        if let Ok(updated) =
            db.update_runtime_status(&runtime.id, RuntimeStatus::Running, Some(port as i64), None)
        {
            let _ = app.emit("runtimes://updated", &updated);
        }
    }
    let _ = app.emit(
        "runtimes://progress",
        json!({
            "engine": comfy::ENGINE,
            "stage": "ready",
            "message": "Runtime is ready",
        }),
    );
    Ok(port)
}

/// Full generate pipeline (blocking) - call from a background thread.
pub fn run_generate(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancelled_jobs: &Mutex<HashSet<String>>,
    job: &Job,
    blueprint_id: &str,
    mut values: HashMap<String, Value>,
    runtime: &RuntimeInstall,
) -> Result<GenerateOutput, String> {
    if job_cancelled(cancelled_jobs, &job.id) {
        return Err("cancelled".into());
    }

    let detail = blueprints::get_detail(app, blueprint_id)?;
    if detail.model_count > 0 && detail.models_ready < detail.model_count {
        return Err(format!(
            "Blueprint models not installed ({}/{})",
            detail.models_ready, detail.model_count
        ));
    }

    if resolve_random_seeds(&mut values) {
        // Persist before GPU work so pause/resume / rehydrate keep the same seed.
        persist_generate_values(db, job, &values);
    }
    let (manifest, workflow) = {
        let (_dir, manifest) = blueprints::load_manifest(app, blueprint_id)?;
        if manifest.capabilities.loras {
            crate::loras::resolve_stack_for_generate(app, &manifest.arch, &mut values)?;
        } else if values
            .get("loras")
            .and_then(|v| v.as_array())
            .is_some_and(|a| !a.is_empty())
        {
            return Err("This blueprint does not support LoRAs".into());
        }
        if values.get("upscale").is_some() {
            let usdu = values
                .get("upscale")
                .and_then(|v| v.get("usdu"))
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let model_id = values
                .get("upscale")
                .and_then(|v| v.get("modelId"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let is_supir = model_id.starts_with("supir-");
            if is_supir {
                let _ = app.emit(
                    "jobs://progress",
                    crate::ipc::JobProgress::new(&job.id, "upscale", "Ensuring SUPIR…"),
                );
                crate::upscale::ensure_supir_custom_node(app)?;
            } else if usdu {
                let _ = app.emit(
                    "jobs://progress",
                    crate::ipc::JobProgress::new(
                        &job.id,
                        "upscale",
                        "Ensuring Ultimate SD Upscale…",
                    ),
                );
                crate::upscale::ensure_usdu_custom_node(app)?;
            }
            crate::upscale::resolve_for_generate(app, &mut values)?;
        }
        let mut workflow = crate::recipe::compile(&manifest, &values)?;
        // Per-job save prefix: an identical graph must never be answered from ComfyUI's cache.
        crate::recipe::stamp_output_prefix(&mut workflow, &manifest.id, &job.id);
        (manifest, workflow)
    };

    let extensions_changed = ensure_workflow_extensions(app, &workflow)?;

    // Only the ComfyUI we spawned counts; any other server (e.g. the user's own on 8188) is
    // never sent jobs or photos.
    let port = match comfy::healthy_port(processes)? {
        None => {
            if runtime.install_path.is_empty() {
                return Err("ComfyUI is not installed".into());
            }
            let _ = app.emit(
                "jobs://progress",
                crate::ipc::JobProgress::new(&job.id, "start", "Starting runtime…"),
            );
            start_and_wait(app, db, processes, runtime)?
        }
        Some(_) if extensions_changed => {
            let _ = app.emit(
                "jobs://progress",
                crate::ipc::JobProgress::new(&job.id, "start", "Reloading runtime for extensions…"),
            );
            comfy::stop(processes)?;
            // A restart gets a fresh port.
            start_and_wait(app, db, processes, runtime)?
        }
        Some(port) => port,
    };

    if job_cancelled(cancelled_jobs, &job.id) {
        return Err("cancelled".into());
    }

    let client_id = Uuid::new_v4().to_string();
    // Subscribe before /prompt so Comfy routes progress + latent previews here.
    let socket = connect_comfy_ws(port, &client_id).ok();
    let _ = app.emit(
        "jobs://progress",
        crate::ipc::JobProgress::new(&job.id, "queue", "Submitting prompt to ComfyUI…"),
    );

    let prompt_id = queue_prompt(port, &workflow, &client_id)?;
    let _ = app.emit(
        "jobs://progress",
        crate::ipc::JobProgress::new(&job.id, "run", "Generating…"),
    );

    let images = match wait_for_outputs(
        app,
        socket,
        port,
        &prompt_id,
        GENERATE_IDLE_TIMEOUT,
        cancelled_jobs,
        &job.id,
    ) {
        Ok(images) => images,
        Err(err) => {
            // Whatever went wrong (no progress, error, cancel), take the prompt off ComfyUI so
            // it does not keep the GPU and leave the next job stuck at 0%.
            if let Err(cleanup) = cancel_prompt(port, &prompt_id) {
                log::warn!("could not take prompt {prompt_id} off ComfyUI: {cleanup}");
            }
            return Err(err);
        }
    };
    if images.is_empty() {
        return Err("Comfy finished but returned no images".into());
    }

    let dir = gallery_day_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let prompt = values
        .get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let upscale_meta = values.get("upscale").cloned().unwrap_or(json!(null));
    let save_one = |image: &ComfyImageRef| -> Result<GalleryItem, String> {
        let ext = Path::new(&image.filename)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("png");
        let dest = next_gallery_dest(&dir, blueprint_id, ext);
        download_view(port, image, &dest)?;
        // Only drop Comfy's copy after we have a non-empty gallery file.
        if fs::metadata(&dest).map(|m| m.len() > 0).unwrap_or(false) {
            remove_comfy_output(runtime, image);
        }
        let meta = json!({
            "version": 1,
            "blueprintId": blueprint_id,
            "blueprintName": manifest.name,
            "category": manifest.category,
            "runtime": manifest.runtime,
            "prompt": prompt,
            "promptId": prompt_id,
            "filename": image.filename,
            "upscaleModel": upscale_meta.get("modelId").cloned().unwrap_or(json!(null)),
            "usduEnabled": upscale_meta.get("usdu").cloned().unwrap_or(json!(false)),
            // Full control map used for this generate (prompt, seed, size, steps, …).
            "values": values,
        })
        .to_string();
        let thumb_path = write_gallery_thumbnail(app, &dest)
            .ok()
            .map(|p| p.display().to_string());
        let db = db.lock().map_err(|e| e.to_string())?;
        db.add_gallery_item(
            Some(&job.id),
            &dest.display().to_string(),
            thumb_path.as_deref(),
            &meta,
        )
    };

    // One bad image must not throw away the rest of the batch.
    let mut saved = Vec::new();
    let mut failures = Vec::new();
    for image in images.iter() {
        match save_one(image) {
            Ok(item) => {
                let _ = app.emit("gallery://updated", &item);
                saved.push(item);
            }
            Err(err) => {
                log::warn!("job {}: could not save {}: {err}", job.id, image.filename);
                failures.push(format!("{}: {err}", image.filename));
            }
        }
    }
    let (items, warning) = batch_outcome(saved, failures)?;

    let message = if warning.is_some() {
        format!("Saved {} of {} image(s)", items.len(), images.len())
    } else {
        format!("Saved {} image(s)", items.len())
    };
    let _ = app.emit(
        "jobs://progress",
        crate::ipc::JobProgress::new(&job.id, "done", message),
    );

    Ok(GenerateOutput { items, warning })
}

#[cfg(test)]
mod tests {
    use super::batch_outcome;

    #[test]
    fn a_fully_saved_batch_has_no_warning() {
        assert_eq!(batch_outcome(vec![1, 2], vec![]), Ok((vec![1, 2], None)));
    }

    #[test]
    fn a_partly_saved_batch_succeeds_with_a_warning() {
        let (saved, warning) =
            batch_outcome(vec![1, 3], vec!["b.png: Comfy /view failed".into()]).unwrap();
        assert_eq!(saved, vec![1, 3]);
        assert_eq!(
            warning.as_deref(),
            Some("Saved 2 of 3 images. Not saved: b.png: Comfy /view failed")
        );
    }

    #[test]
    fn a_batch_with_nothing_saved_fails() {
        assert_eq!(
            batch_outcome::<u8>(vec![], vec!["a.png: HTTP 404".into()]),
            Err("a.png: HTTP 404".into())
        );
        assert_eq!(
            batch_outcome::<u8>(vec![], vec!["a.png: x".into(), "b.png: y".into()]),
            Err("None of the 2 images could be saved: a.png: x; b.png: y".into())
        );
    }
}
