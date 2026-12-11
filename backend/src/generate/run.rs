use crate::blueprints;
use crate::comfy::supervisor::StartReason;
use crate::comfy::{self, ProcessState};
use crate::db::{Db, GalleryItem, Job, JobKind, RuntimeInstall};
use crate::generate::api::{
    cancel_prompt, check_nodes_loaded, download_view, fetch_view, queue_prompt, write_view,
};
use crate::generate::controlnet::{check_control_image, stage_control_image};
use crate::generate::gallery::{
    gallery_day_dir, next_gallery_dest, remove_comfy_output, write_gallery_thumbnail,
};
use crate::generate::img2img::{
    check_start_image, saved_values, set_saved_size, stage_start_image, start_image_source_id,
};
use crate::generate::keep_untouched::{self, KeepUntouchedRun, Kept};
use crate::generate::style_reference::{check_style_image, stage_style_image};
use crate::generate::types::ComfyImageRef;
use crate::generate::wait::{connect_comfy_ws, wait_for_outputs};
use crate::gpu_jobs::vram::{self, ModelKind};
use crate::gpu_jobs::CancelToken;
use crate::ipc::{
    CustomNodesUpdated, GalleryAdded, GalleryMetadata, GenerateParams, JobProgress, JobStage,
    UpscaleUpdated, GALLERY_METADATA_VERSION,
};
use crate::safety::{self, image_check};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;
use tauri_specta::Event;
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
    /// The "done" line for the job, e.g. `Saved 2 of 3 image(s)`.
    pub message: String,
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
    // Keep within the seed control's range (JS-safe integers) for UI reuse.
    let random = (Uuid::new_v4().as_u128() % u128::from(crate::recipe::SEED_MAX)) as i64;
    // Avoid landing on 0 again (would look like “random” on reuse).
    let random = if random == 0 { 1 } else { random };
    values.insert("seed".into(), json!(random));
    true
}

/// Install every managed custom-node pack the compiled graph needs (Ultimate SD Upscale when
/// the toggle is on, the ControlNet preprocessors with their packages and weights, and
/// IP-Adapter for a style reference) into the same portable tree ComfyUI loads, on first use.
/// This is the only place a generate installs nodes. Each install marks ComfyUI for a
/// restart, so [`comfy::supervisor::ensure_running`] restarts it before the graph is
/// submitted.
fn ensure_workflow_extensions(app: &AppHandle, job: &Job, workflow: &Value) -> Result<(), String> {
    for id in crate::pins::managed_pin_ids_for_workflow(workflow) {
        let ready = match id {
            crate::pins::CONTROLNET_AUX_NODE_ID => crate::control_models::preprocessors_ready(app),
            _ => crate::upscale::managed_node_at_pin(app, id),
        };
        if ready {
            continue;
        }
        let label = crate::pins::node_pin(id).map_or(id, |pin| pin.label);
        let _ = JobProgress::new(job, JobStage::Upscale, format!("Installing {label}…")).emit(app);
        match id {
            crate::pins::CONTROLNET_AUX_NODE_ID => {
                crate::control_models::ensure_preprocessors(app)?
            }
            _ => crate::upscale::ensure_pinned_node(app, id)?,
        }
        // Refine's card for the node reads installed now. Only Ultimate SD Upscale is an
        // upscale row; the preprocessors and IP-Adapter are custom-node rows (their
        // panels offer Uninstall). Prompt Tools reads its state from the download queue.
        if id == crate::upscale::USDU_NODE_ID {
            let _ = UpscaleUpdated(id.into()).emit(app);
        } else if crate::control_models::custom_node(id).is_ok() {
            let _ = CustomNodesUpdated(id.into()).emit(app);
        }
    }
    Ok(())
}

/// Error when `values` sends LoRAs to a Blueprint that does not take them.
pub(super) fn check_lora_support(
    takes_loras: bool,
    values: &HashMap<String, Value>,
) -> Result<(), String> {
    let sends_loras = values
        .get("loras")
        .and_then(|v| v.as_array())
        .is_some_and(|a| !a.is_empty());
    if sends_loras && !takes_loras {
        return Err("This blueprint does not support LoRAs".into());
    }
    Ok(())
}

/// Refuse a generate from an Official Blueprint whose prompt the prompt filter refuses
/// ([`crate::safety`]), from a Blueprint that doesn't make images, or whose number settings
/// are out of range, whose LoRA, upscale or ControlNet model files are not installed, whose
/// Vary start image, inpaint mask or ControlNet control image can't be read (or that an
/// img2img, inpaint or edit Blueprint gets without what it needs), or that asks for a
/// ControlNet, an inpaint or an edit its arch can't take, so it
/// fails when it is queued instead of after waiting its turn on the GPU. The run checks
/// again (`recipe::compile` checks the settings; a file can go while the job waits) and
/// installs any custom nodes it needs itself.
///
/// # Errors
/// A refused prompt, the first setting that is out of range, or the first model or image that
/// is missing.
pub fn check_before_queue(
    app: &AppHandle,
    blueprint_id: &str,
    values: &HashMap<String, Value>,
) -> Result<(), String> {
    let blueprints::Located {
        manifest, source, ..
    } = blueprints::locate(app, blueprint_id)?;
    safety::check_prompt(source, values)?;
    crate::recipe::check_makes_images(&manifest)?;
    crate::recipe::check_flow(&manifest, values)?;
    check_start_image(app, values)?;
    check_control_image(app, &manifest, values)?;
    check_style_image(app, &manifest, values)?;
    crate::recipe::check_values(&manifest, values)?;
    check_lora_support(manifest.capabilities.loras, values)?;
    if manifest.capabilities.loras {
        let target = crate::loras::StackTarget::of(&manifest, source);
        crate::loras::check_stack_for_generate(app, target, values)?;
    }
    crate::upscale::check_installed(app, values)
}

fn persist_generate_values(db: &Mutex<Db>, job: &Job, values: &HashMap<String, Value>) {
    let Ok(mut params) = GenerateParams::parse(&job.params_json) else {
        return;
    };
    params.values = values.clone().into();
    if let Ok(db) = db.lock() {
        let _ = db.update_job_params(&job.id, &params.to_json());
    }
}

/// One GPU job's run: the app and its state, the job, its stop token and the runtime.
pub(super) struct JobRun<'a> {
    pub(super) app: &'a AppHandle,
    pub(super) db: &'a Mutex<Db>,
    pub(super) processes: &'a Mutex<ProcessState>,
    pub(super) cancel: &'a CancelToken,
    pub(super) job: &'a Job,
    pub(super) runtime: &'a RuntimeInstall,
}

/// What ComfyUI made for one job's graph.
pub(super) struct ComfyRun {
    port: u16,
    /// ComfyUI's id for the prompt, stored with each saved image.
    pub(super) prompt_id: String,
    images: Vec<ComfyImageRef>,
}

impl ComfyRun {
    /// The bytes of the first image ComfyUI made, read through `/view` into the job's own
    /// file under `tmp/` (wiped at launch) and deleted from there again. ComfyUI's copy stays
    /// until [`Self::discard_outputs`] or [`save_run_images`]: for a result that is checked
    /// before it is saved, or that is not a gallery image at all (Select by name's mask).
    pub(super) fn first_image_bytes(&self, run: &JobRun) -> Result<Vec<u8>, String> {
        let image = self
            .images
            .first()
            .ok_or("Comfy finished but returned no images")?;
        let dest = crate::app_paths::app_data_dir(run.app)?
            .join("tmp")
            .join(format!("{}_result.png", run.job.id));
        download_view(self.port, image, &dest)?;
        let bytes = fs::read(&dest).map_err(|e| e.to_string());
        let _ = fs::remove_file(&dest);
        bytes
    }

    /// Delete ComfyUI's copies of every image this run made, for a result that is not saved
    /// to the gallery.
    pub(super) fn discard_outputs(&self, runtime: &RuntimeInstall) {
        for image in &self.images {
            remove_comfy_output(runtime, image);
        }
    }
}

/// Full generate pipeline (blocking) - the GPU worker calls it through the job runner.
/// Returns `Err("cancelled")` soon after `cancel` is set, and saves no image after that.
/// Each saved image records where the job sits in its batch (`params.batch`) and, for a job
/// Chat queued, its chat message and the user's words (`params.chat`, `params.instruction`).
/// A chat Edit with `params.keep_untouched` on saves the blend "keep untouched areas" makes
/// ([`keep_untouched`]).
pub fn run_generate(
    app: &AppHandle,
    db: &Mutex<Db>,
    processes: &Mutex<ProcessState>,
    cancel: &CancelToken,
    job: &Job,
    params: &GenerateParams,
    runtime: &RuntimeInstall,
) -> Result<GenerateOutput, String> {
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    let blueprint_id = params.blueprint_id.as_str();
    let mut values = params.values.0.clone();

    let detail = blueprints::get_detail(app, blueprint_id)?;
    if detail.model_count > 0 && detail.models_ready < detail.model_count {
        return Err(format!(
            "Blueprint models not installed ({}/{})",
            detail.models_ready, detail.model_count
        ));
    }

    if resolve_random_seeds(&mut values) {
        // Persist before GPU work so pause/resume and a restart keep the same seed.
        persist_generate_values(db, job, &values);
    }
    let blueprints::Located {
        manifest, source, ..
    } = blueprints::locate(app, blueprint_id)?;
    // Checked at queue time too; again here for a job queued before an update or resumed.
    safety::check_prompt(source, &values)?;
    check_lora_support(manifest.capabilities.loras, &values)?;
    if manifest.capabilities.loras {
        let target = crate::loras::StackTarget::of(&manifest, source);
        crate::loras::resolve_stack_for_generate(app, target, &mut values)?;
    }
    // Decided (and on first use installed) before any GPU work, so a missing classifier
    // never leaves finished images waiting.
    let image_check = if image_check::applies(source, image_check::uses_a_picture(&values)?) {
        let model = image_check::ensure_model(app, || {
            let _ = JobProgress::new(
                job,
                JobStage::Upscale,
                format!("Installing {}…", image_check::MODEL_LABEL),
            )
            .emit(app);
        })?;
        Some(image_check::ImageCheck::new(model))
    } else {
        None
    };
    if values.contains_key("upscale") {
        crate::upscale::resolve_for_generate(app, &mut values)?;
    }
    // A Vary's start image (and inpaint mask), copied into ComfyUI's input folder for this
    // run only: deleted when `_start_image` drops, however the run ends. The stored values
    // keep their paths.
    let mut compile_values = values.clone();
    let _start_image = stage_start_image(app, &mut compile_values)?;
    // The same for a ControlNet's control image.
    let _control_image = stage_control_image(app, &manifest, &mut compile_values)?;
    // And a style reference's picture.
    let _style_image = stage_style_image(app, &manifest, &mut compile_values)?;
    let mut workflow = crate::recipe::compile(&manifest, &compile_values)?;
    // Per-job save prefix: an identical graph must never be answered from ComfyUI's cache.
    crate::recipe::stamp_output_prefix(&mut workflow, &manifest.id, &job.id);

    let run = JobRun {
        app,
        db,
        processes,
        cancel,
        job,
        runtime,
    };
    let comfy = run_workflow(&run, &workflow)?;

    let record = generate_record(params, &manifest, &values, &compile_values);
    let check = image_check
        .as_ref()
        .map(|c| c as &dyn image_check::Classifier);
    // A chat Edit's pictures go through "keep untouched areas" as they are saved, unless its
    // graph already put back what it didn't change. The original is looked up now, so a
    // picture deleted while the job ran counts as gone.
    let keep = keep_untouched::plan(db, params, &manifest, &values);
    save_run_images(&run, &comfy, blueprint_id, check, keep.as_ref(), |image| {
        GalleryMetadata {
            prompt_id: comfy.prompt_id.clone(),
            filename: image.filename.clone(),
            ..record.clone()
        }
    })
}

/// What every picture of one generate run records, all but ComfyUI's prompt id and its file
/// name. `values` are the values the run resolved, and `compile_values` what the graph was
/// compiled from (the start image staged in ComfyUI's input folder). A job Chat queued also
/// records its chat message and the user's words.
fn generate_record(
    params: &GenerateParams,
    manifest: &blueprints::ManifestFile,
    values: &HashMap<String, Value>,
    compile_values: &HashMap<String, Value>,
) -> GalleryMetadata {
    let prompt = values
        .get("prompt")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let upscale = values.get("upscale");
    let upscale_model = upscale
        .and_then(|u| u.get("modelId"))
        .and_then(|v| v.as_str())
        .map(str::to_string);
    let usdu_enabled = upscale
        .and_then(|u| u.get("usdu"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    GalleryMetadata {
        version: GALLERY_METADATA_VERSION,
        blueprint_id: params.blueprint_id.clone(),
        blueprint_name: manifest.name.clone(),
        category: manifest.category,
        runtime: manifest.runtime.clone(),
        prompt,
        prompt_id: String::new(),
        filename: String::new(),
        upscale_model,
        usdu_enabled,
        // An inpaint comes back at its start image's size (plus the outpaint), and an edit
        // at its picture's shape: record that.
        values: saved_values(manifest, values, compile_values).into(),
        batch: params.batch.clone(),
        source_id: start_image_source_id(values),
        background_removed: false,
        model_sha256: crate::recipe::main_model_sha256(&manifest.models),
        instruction: None,
        keep_untouched: None,
        chat: None,
    }
    .from_chat(params.chat.as_ref(), params.instruction.as_deref())
}

/// Install the custom nodes `workflow` needs, start ComfyUI (or restart it to load them),
/// free the card when the chat model (or something unknown) is on it ([`vram::make_room`]),
/// submit the graph and wait for its images. On any failure the prompt is taken off ComfyUI,
/// so it never keeps the GPU.
pub(super) fn run_workflow(run: &JobRun, workflow: &Value) -> Result<ComfyRun, String> {
    let JobRun {
        app,
        db,
        processes,
        cancel,
        job,
        runtime,
    } = *run;
    // Node installs (git, pip, downloads) run under the job's control and stop on Pause or
    // Cancel; this check covers the gap before ComfyUI is started or reloaded.
    ensure_workflow_extensions(app, job, workflow)?;
    if cancel.stop_requested() {
        return Err("cancelled".into());
    }

    // Only the ComfyUI we spawned counts; any other server (e.g. the user's own on 8188) is
    // never sent jobs or photos. It restarts here when nodes were installed or the Settings
    // launch options changed since it started.
    let port = comfy::supervisor::ensure_running(app, db, processes, runtime, |reason| {
        let message = match reason {
            StartReason::NotRunning => "Starting runtime…",
            StartReason::NodesChanged => "Restarting runtime to load new nodes…",
            StartReason::LaunchOptionsChanged => "Restarting runtime with your new settings…",
        };
        let _ = JobProgress::new(job, JobStage::Start, message).emit(app);
    })?;

    if cancel.stop_requested() {
        return Err("cancelled".into());
    }
    // Generate, upscale and segment runs load an image model: the chat model goes first, one
    // model kind on the card at a time.
    if vram::needs_free(vram::global().loaded(), ModelKind::Image) {
        let _ = JobProgress::new(job, JobStage::Start, vram::LOADING_MODELS).emit(app);
    }
    vram::make_room(port, ModelKind::Image);
    check_nodes_loaded(port, workflow)?;

    let client_id = Uuid::new_v4().to_string();
    // Subscribe before /prompt so Comfy routes progress + latent previews here.
    let socket = connect_comfy_ws(port, &client_id).ok();
    let _ = JobProgress::new(job, JobStage::Queue, "Submitting prompt to ComfyUI…").emit(app);

    let prompt_id = queue_prompt(port, workflow, &client_id)?;
    let running = match job.kind {
        JobKind::Upscale => "Upscaling…",
        JobKind::SelectMask => "Selecting…",
        JobKind::RemoveBackground => "Removing the background…",
        JobKind::Generate | JobKind::PromptTools | JobKind::Chat => "Generating…",
    };
    let _ = JobProgress::new(job, JobStage::Run, running).emit(app);

    let images = match wait_for_outputs(
        app,
        socket,
        port,
        &prompt_id,
        GENERATE_IDLE_TIMEOUT,
        cancel,
        job,
    ) {
        Ok(images) => images,
        Err(err) => {
            // ComfyUI died under the job (out of memory, say): say that, with its log tail,
            // instead of the socket error it left behind.
            if let Some(crash) = comfy::crash_message(processes) {
                log::warn!("job {} wait failed after ComfyUI exited: {err}", job.id);
                return Err(crash);
            }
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
    Ok(ComfyRun {
        port,
        prompt_id,
        images,
    })
}

/// Why one image of a run was not saved.
#[derive(Debug, PartialEq)]
enum NotSaved {
    /// Saving it failed (download, disk, DB): the job names the file with the error.
    Failed(String),
    /// The image check blocked it (or couldn't run): the job says so in plain words.
    Blocked(String),
}

impl From<String> for NotSaved {
    fn from(err: String) -> Self {
        Self::Failed(err)
    }
}

/// One picture ComfyUI made, as its `/view` serves it.
trait View {
    /// Its bytes, read into memory.
    fn bytes(&self) -> Result<Vec<u8>, String>;
    /// Streamed straight into the file `dest`.
    fn save_to(&self, dest: &Path) -> Result<(), String>;
}

/// Picture `image` on the ComfyUI at `port`.
struct ComfyView<'a> {
    port: u16,
    image: &'a ComfyImageRef,
}

impl View for ComfyView<'_> {
    fn bytes(&self) -> Result<Vec<u8>, String> {
        fetch_view(self.port, self.image)
    }

    fn save_to(&self, dest: &Path) -> Result<(), String> {
        download_view(self.port, self.image, dest)
    }
}

/// "Keep untouched areas" for one picture of a chat Edit ([`KeepUntouchedRun::keep`]).
type KeepPass<'a> = &'a dyn Fn(&[u8]) -> Result<Kept, String>;

/// What saving one picture wrote.
#[derive(Debug, PartialEq)]
struct Saved {
    /// The gallery file.
    dest: PathBuf,
    /// How "keep untouched areas" went, for a chat Edit. Its `blend` has been moved into
    /// the gallery file.
    kept: Option<Kept>,
    /// The picture as ComfyUI made it, when the gallery file is the blend instead: kept in
    /// the thread's folder.
    raw_edit: Option<Vec<u8>>,
}

/// Save one picture `view` serves to the gallery path `dest` gives for a file extension:
/// every save of a run goes through here.
///
/// With neither `check` nor `keep`, the picture streams straight to its file. Otherwise it is
/// read into memory first:
/// - `check` (an Official Blueprint's job that started from a picture) scores it, and a
///   blocked one writes nothing (no gallery number is taken) and `discard` deletes
///   ComfyUI's copy;
/// - `keep` (a chat Edit) blends it into the thread's original. The blend is what the user
///   keeps, so `check` scores it again (decision 8), and a blocked blend is never written
///   either. A pass that skipped saves the picture as it came.
fn save_image(
    view: &dyn View,
    ext: &str,
    check: Option<&dyn image_check::Classifier>,
    keep: Option<KeepPass>,
    dest: impl FnOnce(&str) -> Result<PathBuf, String>,
    discard: impl FnOnce(),
) -> Result<Saved, NotSaved> {
    let plain = |dest: PathBuf, kept| Saved {
        dest,
        kept,
        raw_edit: None,
    };
    if check.is_none() && keep.is_none() {
        let dest = dest(ext)?;
        view.save_to(&dest)?;
        return Ok(plain(dest, None));
    }
    let edit = view.bytes()?;
    let screen = |bytes: &[u8]| match check.map(|check| image_check::screen(check, bytes)) {
        Some(Err(blocked)) => Err(NotSaved::Blocked(blocked)),
        _ => Ok(()),
    };
    let mut discard = Some(discard);
    let mut blocked = |why| {
        if let Some(discard) = discard.take() {
            discard();
        }
        why
    };
    screen(&edit).map_err(&mut blocked)?;
    let Some(keep) = keep else {
        let dest = dest(ext)?;
        write_view(&dest, &edit)?;
        return Ok(plain(dest, None));
    };
    let mut kept = keep(&edit)?;
    let Some(blend) = kept.blend.take() else {
        // Skipped: the gallery gets the picture as it came, already checked.
        let dest = dest(ext)?;
        write_view(&dest, &edit)?;
        return Ok(plain(dest, Some(kept)));
    };
    screen(&blend).map_err(&mut blocked)?;
    let dest = dest("png")?;
    write_view(&dest, &blend)?;
    Ok(Saved {
        dest,
        kept: Some(kept),
        raw_edit: Some(edit),
    })
}

/// `meta` with what "keep untouched areas" did (`kept`, for a chat Edit): its record, and the
/// gallery file's real size in `values` (the blend is at the original's full size, not the
/// size the edit was made at). Other pictures' records are left as they are.
fn with_kept(mut meta: GalleryMetadata, kept: Option<&Kept>) -> GalleryMetadata {
    if let Some(kept) = kept {
        meta.keep_untouched = Some(kept.record.clone());
        if let Some(size) = kept.size {
            set_saved_size(&mut meta.values.0, size);
        }
    }
    meta
}

/// Move every image of `comfy` into today's gallery folder (named `{file_prefix}_NNNNN_`),
/// record it with the metadata `record` writes for it, and announce it. One bad image never
/// throws away the rest of a batch; nothing is saved once the job is cancelled.
///
/// With `check` (an Official Blueprint's job that started from a picture), each image is
/// scored before anything reaches the gallery, and a blocked one is never saved. With `keep`
/// (a chat Edit), the gallery gets each image blended by "keep untouched areas", with the
/// pass's record and the blend's size in its metadata and in the copy of the record in the
/// file; the raw edit and the change mask go to the thread's folder ([`save_image`]).
pub(super) fn save_run_images(
    run: &JobRun,
    comfy: &ComfyRun,
    file_prefix: &str,
    check: Option<&dyn image_check::Classifier>,
    keep: Option<&KeepUntouchedRun>,
    record: impl Fn(&ComfyImageRef) -> GalleryMetadata,
) -> Result<GenerateOutput, String> {
    let JobRun {
        app,
        db,
        cancel,
        job,
        runtime,
        ..
    } = *run;
    let dir = gallery_day_dir(app)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // "Don't embed prompt in images" covers the app's own record as well as ComfyUI's.
    let embed = {
        let db = db.lock().map_err(|e| e.to_string())?;
        comfy::LaunchOptions::load(&db).is_ok_and(|o| !o.disable_metadata)
    };
    let pass = keep.map(|run| move |edit: &[u8]| run.keep(edit));
    let pass = pass.as_ref().map(|pass| pass as KeepPass);

    let save_one = |image: &ComfyImageRef| -> Result<GalleryItem, NotSaved> {
        let ext = Path::new(&image.filename)
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("png");
        // The number is taken in the DB before the file is written, so it is never handed
        // out again, even when this image is deleted (or its save fails).
        let next_dest = |ext: &str| {
            next_gallery_dest(&dir, file_prefix, ext, |folder, prefix, at_least| {
                let db = db.lock().map_err(|e| e.to_string())?;
                db.next_gallery_number(folder, prefix, at_least)
            })
        };
        let view = ComfyView {
            port: comfy.port,
            image,
        };
        let saved = save_image(&view, ext, check, pass, next_dest, || {
            remove_comfy_output(runtime, image)
        })?;
        let dest = &saved.dest;
        // Only drop Comfy's copy after we have a non-empty gallery file.
        if fs::metadata(dest).map(|m| m.len() > 0).unwrap_or(false) {
            remove_comfy_output(runtime, image);
        }
        let meta = with_kept(record(image), saved.kept.as_ref());
        let meta = serde_json::to_string(&meta).map_err(|e| e.to_string())?;
        // The file keeps its own copy of the record, so a rescan of the gallery folder can
        // list it again with its prompt if its row is lost. Never worth losing the image over.
        if embed {
            if let Err(e) = crate::gallery_record::embed_record(dest, &meta) {
                log::warn!(
                    "job {}: could not write the record into {}: {e}",
                    job.id,
                    dest.display()
                );
            }
        }
        let thumb_path = write_gallery_thumbnail(app, dest)
            .ok()
            .map(|p| p.display().to_string());
        let item = db.lock().map_err(|e| e.to_string())?.add_gallery_item(
            Some(&job.id),
            &dest.display().to_string(),
            thumb_path.as_deref(),
            &meta,
        )?;
        // The blend is saved; its raw edit and change mask are extras for the chat, never
        // worth losing it over.
        let change_mask = saved.kept.as_ref().and_then(|k| k.change_mask.as_deref());
        if let (Some(run), Some(raw), Some(mask)) = (keep, saved.raw_edit.as_deref(), change_mask) {
            let kept = crate::app_paths::app_data_dir(app).and_then(|library| {
                keep_untouched::keep_files(db, &library, run.chat(), &item.id, (raw, ext), mask)
            });
            if let Err(e) = kept {
                log::warn!(
                    "job {}: could not keep the raw edit and change mask: {e}",
                    job.id
                );
            }
        }
        Ok(item)
    };

    let mut saved = Vec::new();
    let mut failures = Vec::new();
    for image in comfy.images.iter() {
        // Cancel may land while the images are saved: the user gave up on the job, so nothing
        // more goes into the gallery. Pause does not stop this: the GPU work is already done,
        // so a pause now is a no-op and the job completes (parking it would run it again on
        // Resume and save the same images twice).
        if cancel.cancel_requested() {
            return Err("cancelled".into());
        }
        match save_one(image) {
            Ok(item) => {
                let _ = GalleryAdded(item.clone()).emit(app);
                saved.push(item);
            }
            Err(NotSaved::Failed(err)) => {
                log::warn!("job {}: could not save {}: {err}", job.id, image.filename);
                failures.push(format!("{}: {err}", image.filename));
            }
            Err(NotSaved::Blocked(why)) => {
                log::warn!("job {}: {} not saved: {why}", job.id, image.filename);
                failures.push(why);
            }
        }
    }
    let (items, warning) = batch_outcome(saved, failures)?;

    let message = if warning.is_some() {
        format!("Saved {} of {} image(s)", items.len(), comfy.images.len())
    } else {
        format!("Saved {} image(s)", items.len())
    };
    // The job runner sends "done" with this message once the job is recorded as completed.
    Ok(GenerateOutput {
        items,
        warning,
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::{
        batch_outcome, check_lora_support, generate_record, save_image, with_kept, NotSaved, View,
    };
    use crate::blueprints::ManifestFile;
    use crate::chat::keep_untouched::KeepUntouchedParams;
    use crate::generate::keep_untouched::tests::{
        png_of, restyled, run_against, scene, with_patch,
    };
    use crate::ipc::{ChatJobRef, GenerateParams};
    use crate::safety::image_check::{tests::Fixed, Classifier, IMAGE_BLOCKED};
    use image::imageops::{self, FilterType};
    use image::{GenericImageView, RgbImage};
    use serde_json::json;
    use std::cell::Cell;
    use std::collections::HashMap;
    use std::fs;
    use std::path::Path;

    /// A gallery folder and a stand-in for ComfyUI's output file. Removed on drop.
    struct Folders {
        root: std::path::PathBuf,
    }

    impl Folders {
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("ogs-check-{}", uuid::Uuid::new_v4().simple()));
            fs::create_dir_all(root.join("gallery")).unwrap();
            fs::create_dir_all(root.join("output")).unwrap();
            fs::write(root.join("output").join("x_00001_.png"), b"png").unwrap();
            Self { root }
        }

        fn comfy_copy(&self) -> std::path::PathBuf {
            self.root.join("output").join("x_00001_.png")
        }

        fn gallery_files(&self) -> usize {
            fs::read_dir(self.root.join("gallery")).unwrap().count()
        }
    }

    impl Drop for Folders {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    /// A picture `/view` serves from memory, noting whether it was read or streamed.
    struct FakeView {
        bytes: Vec<u8>,
        read: Cell<bool>,
        streamed: Cell<bool>,
    }

    impl FakeView {
        fn new(bytes: &[u8]) -> Self {
            Self {
                bytes: bytes.to_vec(),
                read: Cell::new(false),
                streamed: Cell::new(false),
            }
        }
    }

    impl View for FakeView {
        fn bytes(&self) -> Result<Vec<u8>, String> {
            self.read.set(true);
            Ok(self.bytes.clone())
        }

        fn save_to(&self, dest: &Path) -> Result<(), String> {
            self.streamed.set(true);
            fs::write(dest, &self.bytes).map_err(|e| e.to_string())
        }
    }

    /// An image check that blocks exactly the picture `0` and keeps every other.
    struct Blocks(Vec<u8>);

    impl Classifier for Blocks {
        fn nsfw(&self, image: &[u8]) -> Result<f32, String> {
            Ok(if image == self.0.as_slice() {
                0.9
            } else {
                0.01
            })
        }
    }

    impl Folders {
        /// The gallery path a save asks for, with extension `ext`.
        fn dest(&self, ext: &str) -> std::path::PathBuf {
            self.root.join("gallery").join(format!("x_00001_.{ext}"))
        }
    }

    #[test]
    fn a_blocked_image_is_never_saved_and_comfyuis_copy_is_deleted() {
        let folders = Folders::new();
        let mut numbered = false;
        let result = save_image(
            &FakeView::new(b"png"),
            "png",
            Some(&Fixed(Ok(0.9))),
            None,
            |ext| {
                numbered = true;
                Ok(folders.dest(ext))
            },
            || fs::remove_file(folders.comfy_copy()).unwrap(),
        );
        assert_eq!(result, Err(NotSaved::Blocked(IMAGE_BLOCKED.into())));
        assert!(!numbered, "no gallery number is taken for a blocked image");
        assert_eq!(folders.gallery_files(), 0);
        assert!(!folders.comfy_copy().exists());

        // The job's History entry is the plain message, not a file name.
        assert_eq!(
            batch_outcome::<u8>(vec![], vec![IMAGE_BLOCKED.into()]),
            Err(IMAGE_BLOCKED.into())
        );
    }

    #[test]
    fn a_check_that_cannot_run_saves_nothing_either() {
        let folders = Folders::new();
        let result = save_image(
            &FakeView::new(b"png"),
            "png",
            Some(&Fixed(Err("model gone".into()))),
            None,
            |ext| Ok(folders.dest(ext)),
            || fs::remove_file(folders.comfy_copy()).unwrap(),
        );
        assert!(matches!(result, Err(NotSaved::Blocked(_))), "{result:?}");
        assert_eq!(folders.gallery_files(), 0);
        assert!(!folders.comfy_copy().exists());
    }

    #[test]
    fn a_clean_image_is_written_to_the_gallery() {
        let folders = Folders::new();
        let view = FakeView::new(b"png bytes");
        let saved = save_image(
            &view,
            "png",
            Some(&Fixed(Ok(0.01))),
            None,
            |ext| Ok(folders.dest(ext)),
            || panic!("a kept image keeps ComfyUI's copy until it is saved"),
        )
        .unwrap();
        assert_eq!(saved.dest, folders.dest("png"));
        assert_eq!((saved.kept, saved.raw_edit), (None, None));
        assert_eq!(fs::read(&saved.dest).unwrap(), b"png bytes");
        assert!(view.read.get() && !view.streamed.get());
    }

    #[test]
    fn an_image_with_no_check_and_no_pass_streams_to_its_file() {
        let folders = Folders::new();
        let view = FakeView::new(b"webp bytes");
        let saved = save_image(
            &view,
            "webp",
            None,
            None,
            |ext| Ok(folders.dest(ext)),
            || panic!("nothing to discard"),
        )
        .unwrap();
        assert_eq!(saved.dest, folders.dest("webp"));
        assert_eq!(fs::read(&saved.dest).unwrap(), b"webp bytes");
        assert!(view.streamed.get() && !view.read.get());
    }

    /// An original, and a chat Edit of it that changed one patch, as ComfyUI sends it.
    fn original_and_edit() -> (RgbImage, Vec<u8>) {
        let original = scene(256, 192);
        let edit = imageops::resize(&with_patch(&original), 224, 168, FilterType::Triangle);
        (original, png_of(&edit))
    }

    #[test]
    fn both_save_paths_run_keep_untouched_and_save_the_blend() {
        let (original, edit) = original_and_edit();
        let run = run_against(&original, None);
        for check in [None, Some(&Fixed(Ok(0.01)) as &dyn Classifier)] {
            let folders = Folders::new();
            let calls = Cell::new(0);
            let pass = |bytes: &[u8]| {
                calls.set(calls.get() + 1);
                run.keep(bytes)
            };
            let view = FakeView::new(&edit);
            let saved = save_image(
                &view,
                "webp",
                check,
                Some(&pass),
                |ext| Ok(folders.dest(ext)),
                || panic!("a kept blend keeps ComfyUI's copy until it is saved"),
            )
            .unwrap();
            assert_eq!(calls.get(), 1, "check: {}", check.is_some());
            // Read into memory, never streamed past the pass.
            assert!(view.read.get() && !view.streamed.get());
            // The gallery file is the blend, a PNG at the original's full size.
            assert_eq!(saved.dest, folders.dest("png"));
            let file = image::open(&saved.dest).unwrap();
            assert_eq!(file.dimensions(), original.dimensions());
            assert_eq!(file.to_rgb8().get_pixel(5, 180), original.get_pixel(5, 180));
            let kept = saved.kept.unwrap();
            assert!(kept.record.applied);
            assert!(kept.change_mask.is_some());
            assert_eq!(kept.blend, None, "moved into the gallery file");
            // The raw edit is handed back for the thread's folder.
            assert_eq!(saved.raw_edit.as_deref(), Some(edit.as_slice()));
        }
    }

    #[test]
    fn a_skipped_pass_saves_the_edit_as_it_came() {
        let original = scene(256, 192);
        let edit = png_of(&restyled(&original));
        let run = run_against(&original, None);
        let folders = Folders::new();
        let saved = save_image(
            &FakeView::new(&edit),
            "png",
            None,
            Some(&|bytes: &[u8]| run.keep(bytes)),
            |ext| Ok(folders.dest(ext)),
            || panic!("nothing to discard"),
        )
        .unwrap();
        assert_eq!(fs::read(&saved.dest).unwrap(), edit);
        let kept = saved.kept.unwrap();
        assert!(!kept.record.applied);
        assert_eq!(
            kept.record.skipped_reason.as_deref(),
            Some("most of the picture changed")
        );
        assert_eq!(saved.raw_edit, None);
    }

    #[test]
    fn a_checked_chat_edit_checks_the_edit_and_the_blend_and_never_writes_a_blocked_blend() {
        let (original, edit) = original_and_edit();
        let run = run_against(&original, None);
        let blend = run.keep(&edit).unwrap().blend.unwrap();

        // The edit passes, the blend is blocked: nothing is written.
        let folders = Folders::new();
        let result = save_image(
            &FakeView::new(&edit),
            "png",
            Some(&Blocks(blend)),
            Some(&|bytes: &[u8]| run.keep(bytes)),
            |ext| Ok(folders.dest(ext)),
            || fs::remove_file(folders.comfy_copy()).unwrap(),
        );
        assert_eq!(result, Err(NotSaved::Blocked(IMAGE_BLOCKED.into())));
        assert_eq!(folders.gallery_files(), 0);
        assert!(!folders.comfy_copy().exists());

        // A blocked edit never reaches the pass.
        let folders = Folders::new();
        let result = save_image(
            &FakeView::new(&edit),
            "png",
            Some(&Blocks(edit.clone())),
            Some(&|_: &[u8]| panic!("a blocked edit is never blended")),
            |ext| Ok(folders.dest(ext)),
            || fs::remove_file(folders.comfy_copy()).unwrap(),
        );
        assert_eq!(result, Err(NotSaved::Blocked(IMAGE_BLOCKED.into())));
        assert_eq!(folders.gallery_files(), 0);
    }

    #[test]
    fn the_record_and_the_copy_in_the_png_say_the_blends_size() {
        let (original, edit) = original_and_edit();
        let run = run_against(&original, None);
        let folders = Folders::new();
        let saved = save_image(
            &FakeView::new(&edit),
            "png",
            None,
            Some(&|bytes: &[u8]| run.keep(bytes)),
            |ext| Ok(folders.dest(ext)),
            || {},
        )
        .unwrap();
        // The record as the run made it says the size the edit was made at.
        let [_, (params, mut values)] = generate_and_edit();
        values.insert("width".into(), json!(224));
        values.insert("height".into(), json!(168));
        let record = generate_record(&params, &blueprint(), &values, &values);
        let meta = with_kept(record, saved.kept.as_ref());
        crate::gallery_record::embed_record(&saved.dest, &serde_json::to_string(&meta).unwrap())
            .unwrap();

        let size = image::image_dimensions(&saved.dest).unwrap();
        assert_eq!(size, (256, 192));
        let embedded: serde_json::Value =
            serde_json::from_str(&crate::gallery_record::read_record(&saved.dest).unwrap())
                .unwrap();
        for stored in [serde_json::to_value(&meta).unwrap(), embedded] {
            assert_eq!(stored["values"]["width"], 256);
            assert_eq!(stored["values"]["height"], 192);
            assert_eq!(stored["keepUntouched"]["applied"], true);
            assert_eq!(stored["keepUntouched"]["originalId"], "g0");
            assert_eq!(stored["chat"]["threadId"], "t1");
            assert_eq!(stored["instruction"], "make the raincoat red leather");
            // The settings ride on the params only.
            assert!(stored["values"].get("keepUntouched").is_none());
        }
    }

    #[test]
    fn other_pictures_records_are_left_as_they_are() {
        let [(params, values), _] = generate_and_edit();
        let record = generate_record(&params, &blueprint(), &values, &values);
        let meta = with_kept(record.clone(), None);
        assert_eq!(
            serde_json::to_value(&meta).unwrap(),
            serde_json::to_value(&record).unwrap()
        );
        assert_eq!(meta.keep_untouched, None);
    }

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

    fn chat_ref() -> ChatJobRef {
        ChatJobRef {
            thread_id: "t1".into(),
            message_id: "m1".into(),
        }
    }

    /// A generate's values and its params as Chat queues them, for a plain generate and for
    /// an edit of gallery picture `g0`.
    fn generate_and_edit() -> [(GenerateParams, HashMap<String, serde_json::Value>); 2] {
        let generate: HashMap<String, serde_json::Value> =
            serde_json::from_value(json!({ "prompt": "a fox in a red raincoat", "seed": 7 }))
                .unwrap();
        let edit: HashMap<String, serde_json::Value> = serde_json::from_value(json!({
            "prompt": "make the raincoat red leather",
            "seed": 7,
            "img2img": { "path": "C:/gallery/a.png", "sourceId": "g0", "edit": true },
        }))
        .unwrap();
        [generate, edit].map(|values| {
            let params = GenerateParams {
                blueprint_id: "t".into(),
                values: values.clone().into(),
                batch: None,
                chat: Some(chat_ref()),
                instruction: Some("make the raincoat red leather".into()),
                keep_untouched: Some(KeepUntouchedParams::default()),
            };
            (params, values)
        })
    }

    fn blueprint() -> ManifestFile {
        serde_json::from_value(json!({
            "id": "t", "name": "T", "category": "image", "runtime": "comfyui", "arch": "sdxl"
        }))
        .unwrap()
    }

    #[test]
    fn a_chat_generate_or_edit_records_its_chat_message_and_the_users_words() {
        let manifest = blueprint();
        for (params, values) in generate_and_edit() {
            let meta = generate_record(&params, &manifest, &values, &values);
            assert_eq!(meta.chat, Some(chat_ref()));
            assert_eq!(
                meta.instruction.as_deref(),
                Some("make the raincoat red leather")
            );
            // The prompt is what the agent wrote, as for any generate.
            assert_eq!(meta.prompt, values["prompt"].as_str().unwrap());
            let stored = serde_json::to_value(&meta).unwrap();
            // V18's generated `gallery_items.chat_thread_id` column reads this key.
            assert_eq!(stored.pointer("/chat/threadId"), Some(&json!("t1")));
            assert_eq!(stored["instruction"], "make the raincoat red leather");
        }
        let [_, (edit, values)] = generate_and_edit();
        let meta = generate_record(&edit, &manifest, &values, &values);
        assert_eq!(meta.source_id.as_deref(), Some("g0"), "an edit links back");
    }

    #[test]
    fn keep_untouched_settings_ride_on_the_params_never_in_values() {
        let [_, (edit, values)] = generate_and_edit();
        let stored: serde_json::Value = serde_json::from_str(&edit.to_json()).unwrap();
        assert_eq!(stored["keepUntouched"]["on"], true);
        assert_eq!(stored["keepUntouched"]["analysisPx"], 1024);
        assert!(stored["values"].get("keepUntouched").is_none());
        let back = GenerateParams::parse(&edit.to_json()).unwrap();
        assert_eq!(back.keep_untouched, Some(KeepUntouchedParams::default()));

        // Nor does the gallery record's `values` (or anywhere else in it) carry them: the
        // pass's outcome goes in `keepUntouched` once a picture is saved.
        let meta = generate_record(&edit, &blueprint(), &values, &values);
        let stored = serde_json::to_value(&meta).unwrap();
        assert!(stored["values"].get("keepUntouched").is_none());
        assert_eq!(stored["keepUntouched"], json!(null));
    }

    #[test]
    fn an_image_mode_generate_or_edit_has_no_chat_fields() {
        let manifest = blueprint();
        for (params, values) in generate_and_edit() {
            let image = GenerateParams {
                chat: None,
                // Words with no chat marker are never written on their own.
                ..params
            };
            let meta = generate_record(&image, &manifest, &values, &values);
            assert_eq!(meta.chat, None);
            assert_eq!(meta.instruction, None);
            let stored = serde_json::to_value(&meta).unwrap();
            assert_eq!(stored["chat"], json!(null));
            assert_eq!(stored["blueprintId"], "t");
            assert_eq!(stored["values"]["seed"], 7);
        }
    }

    #[test]
    fn loras_only_go_to_a_blueprint_that_takes_them() {
        let with = |loras: serde_json::Value| HashMap::from([("loras".to_string(), loras)]);
        let stack = with(json!([{ "id": "detail", "strength": 1 }]));

        assert!(check_lora_support(true, &stack).is_ok());
        assert_eq!(
            check_lora_support(false, &stack),
            Err("This blueprint does not support LoRAs".into())
        );
        // No LoRAs (or an empty stack) is fine either way.
        assert!(check_lora_support(false, &with(json!([]))).is_ok());
        assert!(check_lora_support(false, &HashMap::new()).is_ok());
    }
}
