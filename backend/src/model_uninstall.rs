//! Safe removal of a pack's model files, shared by Uninstall and Delete of Blueprints and
//! LoRAs, and by Uninstall of upscale models and the Prompt Tools models (and the old one).
//!
//! A file is deleted only when all of these hold:
//! - it is a plain path inside the models folder, also when links are followed
//!   ([`safe_path`]);
//! - the install ledger recorded it as a download and it is still that file (same size), so
//!   a file the user placed or replaced is never touched;
//! - no other pack of any kind (Blueprint, LoRA, upscaler, ControlNet, Prompt Tools, the
//!   image safety check) that is installed, or still has a download queued, running or
//!   paused, lists it.
//!
//! First, removal is refused while a GPU job in the queue still uses the pack, and the
//! pack's own downloads are cancelled. ComfyUI is asked to unload its models, since on
//! Windows it holds loaded files open. A file that still can't be deleted doesn't stop the
//! rest: it is reported in [`UninstallSummary::failed`] and stays installed.
//!
//! Settings > Storage uses the same rules for "unused model files" ([`orphaned_models`]):
//! recorded downloads that no pack of any kind lists any more (a Blueprint edited or deleted,
//! an Official one an update dropped, or a file a Delete couldn't remove while it was locked).
//! The image safety check's classifier is listed as a pack of its own ([`PackRef::SafetyCheck`])
//! so it is never one of them: Official Blueprints need it, and it would only download again.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use serde_json::Value;
use tauri::{AppHandle, Manager};

use crate::blueprints::{self, UninstallSummary};
use crate::commands::AppState;
use crate::db::Job;
use crate::download_manager::DownloadSpec;
use crate::model_assets::{self, file_identity, InstalledModels, KnownFile};
use crate::prompt_tools::PromptToolsModelId;
use crate::safety::image_check;
use crate::{comfy, download_manager, generate, gpu_jobs, loras, prompt_tools, relocating};
use crate::{safe_path, upscale};

/// How long a running download of the pack gets to stop before removal is refused.
pub(crate) const DOWNLOAD_STOP_WAIT: Duration = Duration::from_secs(10);
/// Tries per file: a file ComfyUI just let go of can take a moment to close.
const REMOVE_ATTEMPTS: u32 = 3;
/// Pause between tries.
const REMOVE_RETRY_DELAY: Duration = Duration::from_millis(500);

/// One pack of any kind, as the protect set sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PackRef {
    /// A Blueprint, by its list id (plain, or `official@<id>`).
    Blueprint(String),
    /// One arch variant of a LoRA pack.
    Lora {
        /// Pack id.
        id: String,
        /// Variant arch (`flux`, `sdxl`, …).
        arch: String,
    },
    /// An upscaler catalog entry (a SUPIR or SeedVR2 entry includes its companion file).
    Upscale(&'static str),
    /// A ControlNet or style reference catalog entry.
    ControlModel(&'static str),
    /// One Prompt Tools model.
    PromptTools(PromptToolsModelId),
    /// The Prompt Tools model older builds installed (Qwen3-VL), while its files are there.
    LegacyPromptTools,
    /// The image safety check's classifier ([`crate::safety::image_check`]), which every
    /// Official Blueprint needs. Nothing uninstalls it; it is listed so it is never unused.
    SafetyCheck,
}

/// A pack and every model file it needs. The pack is installed when all of them are.
#[derive(Debug, Clone)]
pub(crate) struct PackFiles {
    /// Which pack.
    pub(crate) pack: PackRef,
    /// Its files under the models folder.
    pub(crate) files: Vec<KnownFile>,
}

/// The pack being uninstalled or deleted.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Target<'a> {
    /// A Blueprint, by its list id.
    Blueprint(&'a str),
    /// A LoRA pack: one arch variant, or every variant (`arch: None`).
    Lora {
        /// Pack id.
        id: &'a str,
        /// The one variant to remove, or `None` for all of them.
        arch: Option<&'a str>,
    },
    /// An upscale catalog model, by its catalog id.
    Upscale(&'a str),
    /// A ControlNet or style reference catalog entry, by its catalog id.
    ControlModel(&'a str),
    /// One Prompt Tools model.
    PromptTools(PromptToolsModelId),
    /// The Prompt Tools model older builds installed (Qwen3-VL).
    LegacyPromptTools,
}

impl Target<'_> {
    /// Whether `pack` is (part of) this target, so it doesn't protect its own files.
    fn owns(&self, pack: &PackRef) -> bool {
        match (self, pack) {
            (Target::Blueprint(id), PackRef::Blueprint(other)) => id == other,
            (Target::Lora { id, arch }, PackRef::Lora { id: other, arch: a }) => {
                id == other && arch.is_none_or(|arch| arch == a)
            }
            (Target::Upscale(id), PackRef::Upscale(other)) => id == other,
            (Target::ControlModel(id), PackRef::ControlModel(other)) => id == other,
            (Target::PromptTools(model), PackRef::PromptTools(other)) => model == other,
            (Target::LegacyPromptTools, PackRef::LegacyPromptTools) => true,
            _ => false,
        }
    }

    /// Whether a download job for `spec` installs (part of) this target.
    fn owns_download(&self, spec: &DownloadSpec) -> bool {
        match (self, spec) {
            (Target::Blueprint(id), DownloadSpec::Blueprint { id: other }) => id == other,
            (Target::Lora { id, arch }, DownloadSpec::Lora { id: other, arch: a }) => {
                id == other && arch.is_none_or(|arch| arch == a.as_str())
            }
            (Target::Upscale(id), DownloadSpec::Upscale { id: other }) => id == other,
            (Target::ControlModel(id), DownloadSpec::ControlModel { id: other }) => id == other,
            // A provider id older builds used asks for the model it now names.
            (Target::PromptTools(model), DownloadSpec::PromptTools { provider }) => {
                PromptToolsModelId::from_provider(provider) == Some(*model)
            }
            _ => false,
        }
    }

    /// Whether the GPU job `job` will load this target when it runs.
    fn used_by(&self, job: &Job) -> bool {
        match self {
            Target::Blueprint(_) | Target::Lora { .. } => self.generate_uses(job),
            Target::Upscale(id) => job_upscale_model(job).is_some_and(|model| model == *id),
            Target::ControlModel(id) => job_control_models(job).contains(id),
            // A chat reply runs on a Prompt Tools model too.
            Target::PromptTools(model) => {
                matches!(
                    job.kind,
                    gpu_jobs::JobKind::PromptTools | gpu_jobs::JobKind::Chat
                ) && job_prompt_tools_model(job).is_none_or(|m| m == *model)
            }
            // Nothing runs the old model any more.
            Target::LegacyPromptTools => false,
        }
    }

    /// Whether the generate job `job` uses this Blueprint or LoRA.
    fn generate_uses(&self, job: &Job) -> bool {
        if job.kind != gpu_jobs::JobKind::Generate {
            return false;
        }
        let Ok(params) = serde_json::from_str::<Value>(&job.params_json) else {
            return false;
        };
        match self {
            Target::Blueprint(id) => params.get("blueprintId").and_then(Value::as_str) == Some(id),
            Target::Lora { id, .. } => params
                .get("values")
                .and_then(|v| v.get("loras"))
                .and_then(Value::as_array)
                .is_some_and(|stack| {
                    stack
                        .iter()
                        .any(|entry| entry.get("id").and_then(Value::as_str) == Some(id))
                }),
            Target::Upscale(_)
            | Target::ControlModel(_)
            | Target::PromptTools(_)
            | Target::LegacyPromptTools => false,
        }
    }
}

/// The Prompt Tools model the GPU job `job` runs, from its params' `model`: a Prompt Tools
/// run's, or the chat model a chat reply runs on (`ChatLlmParams::model`). `None` for another
/// kind of job, or a job whose params don't name one, such as a Prompt Tools job queued
/// before runs named their model (which could run either, so both count as used).
pub(crate) fn job_prompt_tools_model(job: &Job) -> Option<PromptToolsModelId> {
    if !matches!(
        job.kind,
        gpu_jobs::JobKind::PromptTools | gpu_jobs::JobKind::Chat
    ) {
        return None;
    }
    let params = serde_json::from_str::<Value>(&job.params_json).ok()?;
    PromptToolsModelId::parse(params.get("model")?.as_str()?)
}

/// The ControlNet, style reference and Select by name catalog ids the GPU job `job` will
/// load: a generate's ControlNet model (`values.controlnet.model`) and, when it sends a style
/// reference, every style row (which one depends on its Blueprint's arch, so none may go);
/// the Select by name model for a Select by name or Remove background job.
pub(crate) fn job_control_models(job: &Job) -> Vec<&'static str> {
    match job.kind {
        gpu_jobs::JobKind::Generate => {}
        gpu_jobs::JobKind::SelectMask | gpu_jobs::JobKind::RemoveBackground => {
            return vec![crate::control_models::SEGMENTATION_ENTRY_ID];
        }
        gpu_jobs::JobKind::PromptTools | gpu_jobs::JobKind::Upscale | gpu_jobs::JobKind::Chat => {
            return Vec::new();
        }
    }
    let Some(values) = serde_json::from_str::<Value>(&job.params_json)
        .ok()
        .and_then(|params| params.get("values").cloned())
    else {
        return Vec::new();
    };
    let model = values
        .get(crate::recipe::CONTROLNET_KEY)
        .and_then(|c| c.get("model"))
        .and_then(Value::as_str);
    let style = values
        .get(crate::recipe::STYLE_REFERENCE_KEY)
        .is_some_and(|s| !s.is_null());
    crate::control_models::ids_used(model, style)
}

/// The upscale catalog id the GPU job `job` will load: a generate's Refine
/// (`values.upscale`) or an Upscale job's model. An empty or missing id is the default
/// model. `None` for a job that upscales nothing.
pub(crate) fn job_upscale_model(job: &Job) -> Option<String> {
    let params = serde_json::from_str::<Value>(&job.params_json).ok()?;
    let request = match job.kind {
        gpu_jobs::JobKind::Generate => params.get("values")?.get("upscale")?,
        gpu_jobs::JobKind::Upscale => params.get("upscale")?,
        gpu_jobs::JobKind::PromptTools
        | gpu_jobs::JobKind::SelectMask
        | gpu_jobs::JobKind::RemoveBackground
        | gpu_jobs::JobKind::Chat => return None,
    };
    let id = request
        .get("modelId")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(if id.is_empty() {
        upscale::DEFAULT_UPSCALE_ID.to_string()
    } else {
        id.to_string()
    })
}

/// The managed custom nodes (pin ids) the GPU job `job` will run: Ultimate SD Upscale when
/// it refines with it (never after SUPIR or SeedVR2, which refine by themselves on ComfyUI's
/// own nodes), the ControlNet preprocessors when a generate makes its control image from a
/// photo, and IP-Adapter when it sends a style reference (which node that runs depends on
/// its Blueprint's arch, so it counts either way).
pub(crate) fn job_custom_nodes(job: &Job) -> Vec<&'static str> {
    let Ok(params) = serde_json::from_str::<Value>(&job.params_json) else {
        return Vec::new();
    };
    let values = params.get("values");
    let upscale = match job.kind {
        gpu_jobs::JobKind::Generate => values.and_then(|v| v.get("upscale")),
        gpu_jobs::JobKind::Upscale => params.get("upscale"),
        gpu_jobs::JobKind::PromptTools
        | gpu_jobs::JobKind::SelectMask
        | gpu_jobs::JobKind::RemoveBackground
        | gpu_jobs::JobKind::Chat => return Vec::new(),
    };
    let mut nodes = Vec::new();
    let usdu = upscale.and_then(|u| u.get("usdu")).and_then(Value::as_bool) == Some(true);
    if usdu && !job_upscale_model(job).is_some_and(|id| upscale::model_refines_itself(&id)) {
        nodes.push(upscale::USDU_NODE_ID);
    }
    if job.kind == gpu_jobs::JobKind::Generate {
        let preprocess = values
            .and_then(|v| v.get(crate::recipe::CONTROLNET_KEY))
            .and_then(|c| c.get("preprocess"))
            .and_then(Value::as_bool);
        if preprocess == Some(true) {
            nodes.push(crate::pins::CONTROLNET_AUX_NODE_ID);
        }
        if values
            .and_then(|v| v.get(crate::recipe::STYLE_REFERENCE_KEY))
            .is_some_and(|s| !s.is_null())
        {
            nodes.push(crate::pins::IPADAPTER_NODE_ID);
        }
    }
    nodes
}

/// Files no pack may lose, by [`file_identity`]: every file of each installed pack that is
/// not the target (of any kind), and every file an unfinished download writes to.
pub(crate) fn protected_files(
    packs: &[PackFiles],
    target: Target<'_>,
    installed: &InstalledModels,
    downloading: &[PathBuf],
) -> HashSet<String> {
    let mut protected: HashSet<String> = downloading
        .iter()
        .filter_map(|dest| dest.strip_prefix(installed.root()).ok())
        .filter_map(file_identity)
        .collect();
    for pack in packs {
        if target.owns(&pack.pack) {
            continue;
        }
        if pack
            .files
            .iter()
            .all(|f| installed.file_ready(&f.rel, &f.url))
        {
            protected.extend(pack.files.iter().filter_map(|f| file_identity(&f.rel)));
        }
    }
    protected
}

/// A file the plan deletes.
#[derive(Debug)]
struct Doomed {
    /// Path under the models folder, as the summary reports it.
    rel: String,
    /// Where it is on disk.
    dest: PathBuf,
    /// Its ledger rows, dropped once it is gone.
    keys: Vec<String>,
}

/// What to do with each of the target's files.
#[derive(Debug, Default)]
struct Plan {
    doomed: Vec<Doomed>,
    kept: u32,
    skipped: u32,
}

/// Sort the target's `candidates` (paths under `root` from the pack's manifest) into
/// delete, keep (another pack needs it) and skip (not a download the app recorded, or
/// reachable only through a link that leaves the library). Files not on disk are ignored.
fn plan_removal(
    root: &Path,
    candidates: &[PathBuf],
    protected: &HashSet<String>,
    installed: &InstalledModels,
) -> Plan {
    let mut plan = Plan::default();
    let mut seen = HashSet::new();
    for rel in candidates {
        let Some(id) = file_identity(rel) else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        let dest = match safe_path::contained_join(root, rel) {
            Ok(dest) => dest,
            Err(e) => {
                log::warn!("uninstall: not deleting {}: {e}", rel.display());
                plan.skipped += 1;
                continue;
            }
        };
        if !dest.is_file() {
            continue;
        }
        if protected.contains(&id) {
            plan.kept += 1;
            continue;
        }
        let Some(keys) = installed.recorded_download(rel) else {
            plan.skipped += 1;
            continue;
        };
        plan.doomed.push(Doomed {
            rel: display_rel(rel),
            dest,
            keys: keys.to_vec(),
        });
    }
    plan
}

/// `rel` with `/` separators, as the summary shows it.
fn display_rel(rel: &Path) -> String {
    crate::db::asset_key(&rel.to_string_lossy()).unwrap_or_else(|_| rel.display().to_string())
}

/// Delete each doomed file with `remove`, going on past failures. Returns the summary and
/// the ledger rows of the files that are gone.
fn remove_planned(
    plan: Plan,
    mut remove: impl FnMut(&Path) -> io::Result<()>,
) -> (UninstallSummary, Vec<String>) {
    let mut summary = UninstallSummary {
        kept: plan.kept,
        skipped: plan.skipped,
        ..UninstallSummary::default()
    };
    let mut forget = Vec::new();
    for doomed in plan.doomed {
        match remove(&doomed.dest) {
            Ok(()) => {
                summary.removed += 1;
                forget.extend(doomed.keys);
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => forget.extend(doomed.keys),
            Err(e) => {
                log::warn!("uninstall: could not delete {}: {e}", doomed.dest.display());
                summary.failed.push(doomed.rel);
            }
        }
    }
    (summary, forget)
}

/// Delete `path`, trying again briefly when it is locked.
fn remove_with_retry(path: &Path) -> io::Result<()> {
    let mut attempt = 1;
    loop {
        match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound && attempt < REMOVE_ATTEMPTS => {
                attempt += 1;
                thread::sleep(REMOVE_RETRY_DELAY);
            }
            other => return other,
        }
    }
}

/// The packs the app itself ships, the same in every library: upscalers, ControlNet and
/// style reference models, each Prompt Tools model and the image safety check.
fn built_in_packs() -> Vec<PackFiles> {
    let mut packs = upscale::pack_files();
    packs.extend(crate::control_models::pack_files());
    packs.extend(PromptToolsModelId::ALL.into_iter().map(|model| PackFiles {
        pack: PackRef::PromptTools(model),
        files: vec![model.known_file()],
    }));
    packs.push(PackFiles {
        pack: PackRef::SafetyCheck,
        files: vec![image_check::known_file()],
    });
    packs
}

/// Every pack of every kind, with its files.
fn all_packs(app: &AppHandle) -> Vec<PackFiles> {
    let mut packs = blueprints::pack_files(app);
    packs.extend(loras::pack_files(app));
    packs.extend(built_in_packs());
    // Listed so "unused model files" leaves the old model to its own Storage row.
    match InstalledModels::load(app) {
        Ok(installed) => packs.push(PackFiles {
            pack: PackRef::LegacyPromptTools,
            files: prompt_tools::legacy_pack_files(&installed),
        }),
        Err(e) => log::warn!("uninstall: couldn't list the old Prompt Tools files: {e}"),
    }
    packs
}

/// Refuse while a GPU job in the queue (waiting, running or paused) will load `target`.
fn refuse_if_queued_jobs_use(
    app: &AppHandle,
    target: Target<'_>,
    name: &str,
) -> Result<(), String> {
    refuse_if_queued_jobs(app, name, |job| target.used_by(job))
}

/// Refuse while a GPU job in the queue (waiting, running or paused) `uses` what is being
/// removed, called `name` in the message.
///
/// # Errors
/// When such a job is queued, or the library can't be read.
pub(crate) fn refuse_if_queued_jobs(
    app: &AppHandle,
    name: &str,
    uses: impl Fn(&Job) -> bool,
) -> Result<(), String> {
    let jobs = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.list_active_jobs()?
    };
    match jobs.iter().filter(|job| uses(job)).count() {
        0 => Ok(()),
        1 => Err(format!(
            "{name} is used by a job in the queue. Let it finish or cancel it, then try again."
        )),
        n => Err(format!(
            "{name} is used by {n} jobs in the queue. Let them finish or cancel them, then try again."
        )),
    }
}

/// Remove managed custom node `pin_id` (called `name` in messages) from our ComfyUI. Refused
/// while the data folder moves or a GPU job in the queue (waiting, running or paused) runs
/// the node ([`job_custom_nodes`]); the node's own install (`own_download`) is cancelled
/// first. A folder that can't be deleted is listed in [`UninstallSummary::failed`]. Its
/// Python packages stay (see [`upscale::remove_managed_node`]).
///
/// # Errors
/// While the data folder moves, a queued job runs the node, or its download won't stop; or
/// when the library can't be read.
pub(crate) fn uninstall_custom_node(
    app: &AppHandle,
    pin_id: &str,
    name: &str,
    own_download: impl Fn(&DownloadSpec) -> bool,
) -> Result<UninstallSummary, String> {
    relocating::ensure_not_relocating()?;
    refuse_if_queued_jobs(app, name, |job| job_custom_nodes(job).contains(&pin_id))?;
    download_manager::cancel_matching(app, own_download, DOWNLOAD_STOP_WAIT)
        .map_err(|e| format!("Can't remove {name} yet. {e}"))?;
    let mut summary = UninstallSummary::default();
    upscale::remove_managed_node(app, pin_id, &mut summary);
    Ok(summary)
}

/// Ask our ComfyUI (when it runs) to unload its models, so it lets go of their files.
fn unload_comfy_models(app: &AppHandle) {
    let state = app.state::<AppState>();
    if let Ok(Some(port)) = comfy::healthy_port(&state.processes) {
        if let Err(e) = generate::free_vram(port) {
            log::warn!("uninstall: could not ask ComfyUI to unload models: {e}");
        }
    }
}

/// Remove the model files `candidates` (paths under the models folder, from the manifest
/// of `target`, called `name` in messages) that nothing else needs. See the module docs.
///
/// # Errors
/// While the data folder moves, a queued GPU job uses the pack, or its download won't
/// stop; or when the library can't be read. Files that can't be deleted are no error:
/// they are listed in [`UninstallSummary::failed`].
pub(crate) fn uninstall(
    app: &AppHandle,
    target: Target<'_>,
    name: &str,
    candidates: &[PathBuf],
) -> Result<UninstallSummary, String> {
    relocating::ensure_not_relocating()?;
    refuse_if_queued_jobs_use(app, target, name)?;
    download_manager::cancel_matching(app, |spec| target.owns_download(spec), DOWNLOAD_STOP_WAIT)
        .map_err(|e| format!("Can't remove {name} yet. {e}"))?;

    let installed = InstalledModels::load(app)?;
    let downloading = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        download_manager::unfinished_download_dests(&db)?
    };
    let protected = protected_files(&all_packs(app), target, &installed, &downloading);
    let plan = plan_removal(installed.root(), candidates, &protected, &installed);
    if !plan.doomed.is_empty() {
        unload_comfy_models(app);
    }
    let (summary, forget) = remove_planned(plan, remove_with_retry);
    model_assets::forget(app, &forget);
    Ok(summary)
}

/// A downloaded model file that no pack lists any more (its Blueprint was edited or deleted,
/// or an update dropped it), so nothing will ever load or remove it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OrphanFile {
    /// Path under the models folder, `/`-separated.
    pub(crate) rel: String,
    /// Size on disk.
    pub(crate) bytes: u64,
}

/// Every file any pack of any kind lists, installed or not, and every file an unfinished
/// download writes to, by [`file_identity`].
fn listed_files(packs: &[PackFiles], root: &Path, downloading: &[PathBuf]) -> HashSet<String> {
    let mut listed: HashSet<String> = downloading
        .iter()
        .filter_map(|dest| dest.strip_prefix(root).ok())
        .filter_map(file_identity)
        .collect();
    for pack in packs {
        listed.extend(pack.files.iter().filter_map(|f| file_identity(&f.rel)));
    }
    listed
}

/// Plan deleting the recorded downloads that nothing lists. Files the user placed or
/// replaced since are never in it ([`plan_removal`]).
fn plan_orphans(installed: &InstalledModels, packs: &[PackFiles], downloading: &[PathBuf]) -> Plan {
    let listed = listed_files(packs, installed.root(), downloading);
    let mut plan = plan_removal(
        installed.root(),
        &installed.recorded_files(),
        &listed,
        installed,
    );
    // Listed files are simply not orphans; they are not "kept" from anything.
    plan.kept = 0;
    plan
}

/// Refuse when some Blueprint or LoRA packs couldn't be read (`unreadable`): their files
/// would look unused, and deleting them would break packs that are only unreadable for now
/// (a hand-edited manifest, a pack from a newer version, a missing Official folder).
fn refuse_unreadable_packs(unreadable: &[String]) -> Result<(), String> {
    if unreadable.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Some Blueprints or LoRAs couldn't be read, so unused model files can't be worked \
         out safely. Fix or remove them first: {}",
        unreadable.join(", ")
    ))
}

/// The orphan plan for the open library: its ledger, packs and unfinished downloads.
fn load_orphan_plan(app: &AppHandle) -> Result<Plan, String> {
    let unreadable: Vec<String> = blueprints::unreadable_packs(app)
        .into_iter()
        .chain(loras::unreadable_packs(app))
        .collect();
    refuse_unreadable_packs(&unreadable)?;
    let installed = InstalledModels::load(app)?;
    let downloading = {
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        download_manager::unfinished_download_dests(&db)?
    };
    Ok(plan_orphans(&installed, &all_packs(app), &downloading))
}

/// Downloaded model files no pack lists (BP-17), for Settings > Storage.
///
/// # Errors
/// When the library can't be read.
pub(crate) fn orphaned_models(app: &AppHandle) -> Result<Vec<OrphanFile>, String> {
    Ok(load_orphan_plan(app)?
        .doomed
        .into_iter()
        .map(|d| OrphanFile {
            bytes: fs::metadata(&d.dest).map(|m| m.len()).unwrap_or(0),
            rel: d.rel,
        })
        .collect())
}

/// Delete the downloaded model files no pack lists, and their ledger rows. A file that
/// can't be deleted (held open) is reported in [`UninstallSummary::failed`] and stays
/// listed for next time.
///
/// # Errors
/// While the data folder moves, or when the library can't be read.
pub(crate) fn remove_orphaned_models(app: &AppHandle) -> Result<UninstallSummary, String> {
    relocating::ensure_not_relocating()?;
    let plan = load_orphan_plan(app)?;
    if !plan.doomed.is_empty() {
        unload_comfy_models(app);
    }
    let (summary, forget) = remove_planned(plan, remove_with_retry);
    model_assets::forget(app, &forget);
    Ok(summary)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::ModelAsset;
    use crate::user_packs::tests::temp_root;

    /// Write `rel` under `root` with `bytes`.
    fn put(root: &Path, rel: &str, bytes: &[u8]) -> PathBuf {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        path
    }

    fn rel(s: &str) -> PathBuf {
        s.split('/').collect()
    }

    fn file(s: &str) -> KnownFile {
        KnownFile {
            rel: rel(s),
            url: format!("https://example.com/{s}"),
        }
    }

    fn blueprint(id: &str, files: &[&str]) -> PackFiles {
        PackFiles {
            pack: PackRef::Blueprint(id.into()),
            files: files.iter().map(|f| file(f)).collect(),
        }
    }

    /// A ledger that recorded every file in `rels` at its size on disk.
    fn ledger(root: &Path, rels: &[&str]) -> InstalledModels {
        let rows = rels.iter().map(|r| ModelAsset {
            rel_path: (*r).into(),
            url: format!("https://example.com/{r}"),
            size: fs::metadata(root.join(rel(r))).unwrap().len(),
            sha256: None,
            completed_at: 1,
        });
        InstalledModels::new(root.to_path_buf(), rows.collect::<Vec<_>>())
    }

    const ENCODERS: [&str; 2] = ["vae/ae.safetensors", "text_encoders/t5xxl.safetensors"];

    /// Flux Dev and Chroma share the VAE and the T5 text encoder.
    fn flux_packs() -> Vec<PackFiles> {
        let dev: Vec<&str> = ENCODERS
            .iter()
            .copied()
            .chain(["unet/dev.safetensors"])
            .collect();
        let chroma: Vec<&str> = ENCODERS
            .iter()
            .copied()
            .chain(["unet/chroma.safetensors"])
            .collect();
        vec![blueprint("flux-dev", &dev), blueprint("chroma", &chroma)]
    }

    fn dev_candidates() -> Vec<PathBuf> {
        ENCODERS
            .iter()
            .chain(&["unet/dev.safetensors"])
            .map(|r| rel(r))
            .collect()
    }

    /// Plan and remove the Dev files with plain `fs::remove_file`.
    fn uninstall_dev(
        root: &Path,
        installed: &InstalledModels,
        downloading: &[PathBuf],
    ) -> UninstallSummary {
        let target = Target::Blueprint("flux-dev");
        let protected = protected_files(&flux_packs(), target, installed, downloading);
        let plan = plan_removal(root, &dev_candidates(), &protected, installed);
        remove_planned(plan, |p| fs::remove_file(p)).0
    }

    #[test]
    fn shared_encoders_stay_while_another_installed_blueprint_needs_them() {
        let root = temp_root("uninstall-shared-installed");
        let all: Vec<&str> = ENCODERS
            .iter()
            .copied()
            .chain(["unet/dev.safetensors", "unet/chroma.safetensors"])
            .collect();
        for r in &all {
            put(&root, r, b"weights");
        }
        let summary = uninstall_dev(&root, &ledger(&root, &all), &[]);
        assert_eq!(summary.removed, 1);
        assert_eq!(summary.kept, 2);
        assert!(!root.join(rel("unet/dev.safetensors")).exists());
        for r in ENCODERS {
            assert!(root.join(rel(r)).is_file(), "{r} kept");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn shared_encoders_stay_while_another_blueprint_is_still_downloading() {
        // E2E-17: Chroma is mid-install (its unet not there yet), so it is not
        // installed, but its queued download still needs the encoders.
        let root = temp_root("uninstall-shared-installing");
        let present: Vec<&str> = ENCODERS
            .iter()
            .copied()
            .chain(["unet/dev.safetensors"])
            .collect();
        for r in &present {
            put(&root, r, b"weights");
        }
        let installed = ledger(&root, &present);
        let downloading: Vec<PathBuf> = ENCODERS
            .iter()
            .chain(&["unet/chroma.safetensors"])
            .map(|r| root.join(rel(r)))
            .collect();
        let summary = uninstall_dev(&root, &installed, &downloading);
        assert_eq!((summary.removed, summary.kept), (1, 2));
        for r in ENCODERS {
            assert!(root.join(rel(r)).is_file(), "{r} kept");
        }

        // Once nothing needs them any more they go.
        put(&root, "unet/dev.safetensors", b"weights");
        let summary = uninstall_dev(&root, &ledger(&root, &present), &[]);
        assert_eq!((summary.removed, summary.kept), (3, 0));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn supir_keeps_the_sdxl_checkpoint_an_sdxl_blueprint_also_lists() {
        // RECIPE-12: uninstalling the SDXL Blueprint (RealVisXL V5.0, the checkpoint SUPIR
        // shares) must not delete the checkpoint SUPIR needs.
        let root = temp_root("uninstall-supir");
        let sdxl = "checkpoints/RealVisXL_V5.0_fp16.safetensors";
        let supir = "model_patches/SUPIR-v0Q_fp16.safetensors";
        put(&root, sdxl, b"sdxl");
        put(&root, supir, b"supir");
        let installed = ledger(&root, &[sdxl, supir]);
        let packs = vec![
            blueprint("sdxl-base", &[sdxl]),
            PackFiles {
                pack: PackRef::Upscale("supir-v0q"),
                files: vec![file(supir), file(sdxl)],
            },
        ];
        let target = Target::Blueprint("sdxl-base");
        let protected = protected_files(&packs, target, &installed, &[]);
        let plan = plan_removal(&root, &[rel(sdxl)], &protected, &installed);
        let (summary, forget) = remove_planned(plan, |p| fs::remove_file(p));
        assert_eq!((summary.removed, summary.kept), (0, 1));
        assert!(forget.is_empty());
        assert!(root.join(rel(sdxl)).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn other_lora_variants_protect_their_file_but_the_removed_arch_does_not() {
        let root = temp_root("uninstall-lora");
        let shared = "loras/style.safetensors";
        put(&root, shared, b"lora");
        let installed = ledger(&root, &[shared]);
        let variant = |arch: &str| PackFiles {
            pack: PackRef::Lora {
                id: "style".into(),
                arch: arch.into(),
            },
            files: vec![file(shared)],
        };
        let packs = vec![variant("flux"), variant("sdxl")];
        let one = Target::Lora {
            id: "style",
            arch: Some("flux"),
        };
        assert!(protected_files(&packs, one, &installed, &[])
            .contains(&file_identity(&rel(shared)).unwrap()));
        let all = Target::Lora {
            id: "style",
            arch: None,
        };
        assert!(protected_files(&packs, all, &installed, &[]).is_empty());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn files_the_app_did_not_download_are_skipped() {
        let root = temp_root("uninstall-unrecorded");
        put(&root, "unet/mine.safetensors", b"user placed");
        put(&root, "vae/changed.safetensors", b"downloaded");
        let installed = ledger(&root, &["vae/changed.safetensors"]);
        // The user replaced the downloaded file with their own since.
        put(
            &root,
            "vae/changed.safetensors",
            b"the user's own, longer file",
        );
        let plan = plan_removal(
            &root,
            &[
                rel("unet/mine.safetensors"),
                rel("vae/changed.safetensors"),
                rel("vae/gone.safetensors"),
            ],
            &HashSet::new(),
            &installed,
        );
        let (summary, _) = remove_planned(plan, |p| fs::remove_file(p));
        assert_eq!(
            summary,
            UninstallSummary {
                removed: 0,
                kept: 0,
                skipped: 2,
                failed: vec![],
            }
        );
        assert!(root.join(rel("unet/mine.safetensors")).is_file());
        assert!(root.join(rel("vae/changed.safetensors")).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn a_locked_file_does_not_stop_the_rest() {
        // BP-11: ComfyUI holds a loaded model open; the other files still go and the locked
        // one is reported and stays in the ledger.
        let root = temp_root("uninstall-locked");
        let files = [
            "unet/a.safetensors",
            "vae/locked.safetensors",
            "clip/c.safetensors",
        ];
        for f in files {
            put(&root, f, b"weights");
        }
        let installed = ledger(&root, &files);
        let candidates: Vec<PathBuf> = files.iter().map(|f| rel(f)).collect();
        let plan = plan_removal(&root, &candidates, &HashSet::new(), &installed);
        let (summary, forget) = remove_planned(plan, |p| {
            if p.ends_with("locked.safetensors") {
                Err(io::Error::new(io::ErrorKind::PermissionDenied, "in use"))
            } else {
                fs::remove_file(p)
            }
        });
        assert_eq!(summary.removed, 2);
        assert_eq!(summary.failed, vec!["vae/locked.safetensors".to_string()]);
        assert_eq!(forget, vec!["unet/a.safetensors", "clip/c.safetensors"]);
        assert!(root.join(rel("vae/locked.safetensors")).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn paths_that_differ_only_in_case_are_one_file() {
        let root = temp_root("uninstall-case");
        put(&root, "vae/ae.safetensors", b"weights");
        put(&root, "unet/other.safetensors", b"weights");
        // Recorded under one spelling, listed under another.
        let installed = ledger(&root, &["vae/ae.safetensors", "unet/other.safetensors"]);
        let packs = vec![blueprint(
            "other",
            &["VAE/ae.safetensors", "unet/other.safetensors"],
        )];
        let target = Target::Blueprint("mine");
        let protected = protected_files(&packs, target, &installed, &[]);
        let plan = plan_removal(&root, &[rel("vae/ae.safetensors")], &protected, &installed);
        assert_eq!((plan.kept, plan.doomed.len()), (1, 0));

        // With nothing protecting it, a differently-cased candidate still finds the ledger
        // row (and drops that row once the file is gone).
        let plan = plan_removal(
            &root,
            &[rel("VAE/AE.safetensors")],
            &HashSet::new(),
            &installed,
        );
        let (summary, forget) = remove_planned(plan, |p| fs::remove_file(p));
        assert_eq!(summary.removed, 1);
        assert_eq!(forget, vec!["vae/ae.safetensors"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn does_not_delete_through_a_junction() {
        let base = temp_root("uninstall-junction");
        let (root, elsewhere) = (base.join("models"), base.join("elsewhere"));
        let target = put(&elsewhere, "ae.safetensors", b"weights");
        fs::create_dir_all(&root).unwrap();
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(root.join("vae"))
            .arg(&elsewhere)
            .output()
            .unwrap()
            .status;
        assert!(status.success(), "mklink /J failed");
        // Even a ledger row can't make it deletable.
        let installed = ledger(&root, &["vae/ae.safetensors"]);
        let plan = plan_removal(
            &root,
            &[rel("vae/ae.safetensors")],
            &HashSet::new(),
            &installed,
        );
        assert!(plan.doomed.is_empty());
        assert_eq!(plan.skipped, 1);
        assert!(target.is_file());
        let _ = fs::remove_dir(root.join("vae"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn orphans_are_recorded_downloads_no_pack_lists() {
        // BP-17: a Blueprint edited to another model (or deleted, or dropped from Official)
        // leaves its old download behind; nothing else would ever remove it.
        let root = temp_root("uninstall-orphans");
        let files = [
            "unet/old.safetensors",
            "unet/dev.safetensors",
            "vae/ae.safetensors",
            "loras/partial.safetensors",
        ];
        for f in files {
            put(&root, f, b"weights");
        }
        put(&root, "unet/mine.safetensors", b"user placed");
        let installed = ledger(&root, &files);
        // Dev lists its unet and the VAE; a pack still lists files that aren't there.
        let packs = vec![blueprint(
            "flux-dev",
            &[
                "unet/dev.safetensors",
                "vae/ae.safetensors",
                "clip/missing.safetensors",
            ],
        )];
        // A download is still writing to the LoRA's path.
        let downloading = vec![root.join(rel("loras/partial.safetensors"))];

        let plan = plan_orphans(&installed, &packs, &downloading);
        let doomed: Vec<&str> = plan.doomed.iter().map(|d| d.rel.as_str()).collect();
        assert_eq!(doomed, vec!["unet/old.safetensors"]);
        assert_eq!((plan.kept, plan.skipped), (0, 0));

        let (summary, forget) = remove_planned(plan, |p| fs::remove_file(p));
        assert_eq!(summary.removed, 1);
        assert_eq!(forget, vec!["unet/old.safetensors"]);
        assert!(!root.join(rel("unet/old.safetensors")).exists());
        for kept in [
            "unet/dev.safetensors",
            "vae/ae.safetensors",
            "loras/partial.safetensors",
            "unet/mine.safetensors",
        ] {
            assert!(root.join(rel(kept)).is_file(), "{kept} kept");
        }
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn retired_official_blueprints_leave_only_their_own_files_unused() {
        // T10: an update dropped Qwen Image Distill, SD 1.5, SD 3.5 Large (and Turbo) and
        // Flux.1 Schnell; T11 dropped NoobAI XL V-Pred. Their downloads show in Storage as
        // unused, so the user can delete them, except the files a shipped Blueprint still
        // lists.
        let root = temp_root("uninstall-retired-official");
        let unused = [
            "diffusion_models/qwen_image_distill_full_fp8_e4m3fn.safetensors",
            "checkpoints/v1-5-pruned-emaonly.safetensors",
            "checkpoints/sd3.5_large.safetensors",
            "checkpoints/sd3.5_large_turbo.safetensors",
            "text_encoders/clip_g.safetensors",
            "diffusion_models/flux1-schnell.safetensors",
            "checkpoints/NoobAI-XL-Vpred-v1.0.safetensors",
        ];
        let still_listed = [
            // Qwen Image 2512 (and Fast).
            "text_encoders/qwen_2.5_vl_7b_fp8_scaled.safetensors",
            "vae/qwen_image_vae.safetensors",
            // Flux.1 Dev and Chroma.
            "text_encoders/clip_l.safetensors",
            "text_encoders/t5xxl_fp8_e4m3fn_scaled.safetensors",
            "vae/ae.safetensors",
        ];
        let all: Vec<&str> = unused.iter().chain(&still_listed).copied().collect();
        for f in &all {
            put(&root, f, b"weights");
        }
        let installed = ledger(&root, &all);
        let official = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/blueprints");
        let packs = blueprints::pack_files_in(Some(&official), None);
        assert!(packs.len() > 10, "read {}", official.display());

        let plan = plan_orphans(&installed, &packs, &[]);
        let mut doomed: Vec<&str> = plan.doomed.iter().map(|d| d.rel.as_str()).collect();
        doomed.sort_unstable();
        let mut want = unused.to_vec();
        want.sort_unstable();
        assert_eq!(doomed, want);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn retired_sd35_controlnets_show_as_unused() {
        // #300: the SD 3.5 ControlNets left the catalog with the SD 3.5 Blueprints. Copies the
        // app downloaded show in Storage as unused, so the user can delete them; a ControlNet
        // the catalog still has keeps its file.
        let root = temp_root("uninstall-retired-controlnets");
        let unused = [
            "controlnet/sd3.5_large_controlnet_blur.safetensors",
            "controlnet/sd3.5_large_controlnet_canny.safetensors",
            "controlnet/sd3.5_large_controlnet_depth.safetensors",
        ];
        let still_listed = "controlnet/xinsir-controlnet-union-sdxl-promax.safetensors";
        let all: Vec<&str> = unused.iter().copied().chain([still_listed]).collect();
        for f in &all {
            put(&root, f, b"weights");
        }
        let installed = ledger(&root, &all);

        let plan = plan_orphans(&installed, &crate::control_models::pack_files(), &[]);
        let mut doomed: Vec<&str> = plan.doomed.iter().map(|d| d.rel.as_str()).collect();
        doomed.sort_unstable();
        assert_eq!(doomed, unused);

        let (summary, forget) = remove_planned(plan, |p| fs::remove_file(p));
        assert_eq!(summary.removed, 3);
        assert_eq!(forget, unused);
        assert!(root.join(rel(still_listed)).is_file());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn retired_official_lora_packs_leave_their_files_unused() {
        // #299 dropped the Official age slider, Cinematic Shot and Lenovo UltraReal LoRA
        // packs. Their downloads show in Storage as unused, so the user can delete them,
        // except a file a Mine pack of theirs still lists. The Lightning helper's file stays.
        let root = temp_root("uninstall-retired-loras");
        let unused = [
            "loras/age_krea2_loraholic.safetensors",
            "loras/age_loraholic.safetensors",
            "loras/zy_Cinematic_Shot_K2.safetensors",
            "loras/zy_CinematicShot_zit.safetensors",
            "loras/CinematicStyle_v1.safetensors",
            "loras/CinematicStyleFlux_v1.safetensors",
            "loras/lenovo_krea2.safetensors",
            "loras/lenovo_flux2.safetensors",
            "loras/IDunnohowtonameLora.safetensors",
        ];
        let still_listed = [
            // The Official helper.
            "loras/Qwen-Image-Edit-2511-Lightning-4steps-V1.0-bf16.safetensors",
            // A retired pack's file that the user's own pack also lists.
            "loras/lenovo_z.safetensors",
        ];
        let all: Vec<&str> = unused.iter().chain(&still_listed).copied().collect();
        for f in &all {
            put(&root, f, b"weights");
        }
        let installed = ledger(&root, &all);
        let user = root.join("user-loras");
        fs::create_dir_all(user.join("my-lenovo")).unwrap();
        fs::write(
            user.join("my-lenovo").join("manifest.json"),
            r#"{"id":"my-lenovo","name":"Mine","variants":[{"arch":"z-image","filename":"lenovo_z.safetensors"}]}"#,
        )
        .unwrap();
        let official = Path::new(env!("CARGO_MANIFEST_DIR")).join("../content/loras");
        let packs = loras::pack_files_in(Some(&official), Some(&user));

        let plan = plan_orphans(&installed, &packs, &[]);
        let mut doomed: Vec<&str> = plan.doomed.iter().map(|d| d.rel.as_str()).collect();
        doomed.sort_unstable();
        let mut want = unused.to_vec();
        want.sort_unstable();
        assert_eq!(doomed, want);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_image_safety_model_is_never_an_unused_file() {
        // #474: the classifier every Official Blueprint needs was listed by no catalog, so
        // Storage always offered it as unused (and it would only download again).
        let root = temp_root("uninstall-safety-model");
        let safety = image_check::MODEL_REL_PATH;
        let stray = "unet/old.safetensors";
        for f in [safety, stray] {
            put(&root, f, b"weights");
        }
        let installed = ledger(&root, &[safety, stray]);

        let plan = plan_orphans(&installed, &built_in_packs(), &[]);
        let doomed: Vec<&str> = plan.doomed.iter().map(|d| d.rel.as_str()).collect();
        assert_eq!(doomed, vec![stray]);

        // Nothing uninstalls it either: no target owns its pack, so while it is installed
        // it protects its file.
        let listed = built_in_packs()
            .into_iter()
            .find(|p| p.pack == PackRef::SafetyCheck)
            .unwrap();
        let ready = InstalledModels::new(
            root.clone(),
            vec![ModelAsset {
                rel_path: safety.into(),
                url: image_check::MODEL_URL.into(),
                size: fs::metadata(root.join(rel(safety))).unwrap().len(),
                sha256: None,
                completed_at: 1,
            }],
        );
        let protected = protected_files(&[listed], Target::Blueprint("flux-dev"), &ready, &[]);
        assert!(protected.contains(&file_identity(&rel(safety)).unwrap()));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn orphans_are_not_worked_out_while_a_pack_is_unreadable() {
        assert!(refuse_unreadable_packs(&[]).is_ok());
        let err = refuse_unreadable_packs(&["C:/lib/blueprints/user/broken".into()]).unwrap_err();
        assert!(err.contains("couldn't be read"), "{err}");
        assert!(err.contains("blueprints/user/broken"), "{err}");
    }

    #[test]
    fn a_replaced_orphan_is_not_the_apps_to_delete() {
        let root = temp_root("uninstall-orphan-replaced");
        put(&root, "unet/old.safetensors", b"weights");
        let installed = ledger(&root, &["unet/old.safetensors"]);
        put(
            &root,
            "unet/old.safetensors",
            b"the user's own, longer file",
        );
        let plan = plan_orphans(&installed, &[], &[]);
        assert!(plan.doomed.is_empty());
        assert_eq!(plan.skipped, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn targets_match_their_own_downloads_and_jobs_only() {
        use crate::recipe::RecipeArch::{Flux, Sdxl};
        let blueprint = |id: &str| DownloadSpec::Blueprint { id: id.into() };
        let lora = |id: &str, arch| DownloadSpec::Lora {
            id: id.into(),
            arch,
        };
        let bp = Target::Blueprint("flux-dev");
        assert!(bp.owns_download(&blueprint("flux-dev")));
        assert!(!bp.owns_download(&blueprint("flux-dev-2")));
        assert!(!bp.owns_download(&lora("flux-dev", Flux)));

        let one = Target::Lora {
            id: "style",
            arch: Some("flux"),
        };
        let all = Target::Lora {
            id: "style",
            arch: None,
        };
        assert!(one.owns_download(&lora("style", Flux)));
        assert!(!one.owns_download(&lora("style", Sdxl)));
        assert!(all.owns_download(&lora("style", Sdxl)));
        assert!(!all.owns_download(&lora("style2", Flux)));
        // A pack id that starts like this one's (the old text keys matched by prefix).
        assert!(!all.owns_download(&lora("style:x", Flux)));
        assert!(!all.owns_download(&blueprint("style")));

        use gpu_jobs::JobKind::{Generate, PromptTools};
        let job = |kind, params: &str| Job {
            id: "j".into(),
            status: crate::db::JobStatus::Queued,
            kind,
            params_json: params.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        };
        let generate = job(
            Generate,
            r#"{"blueprintId":"flux-dev","values":{"loras":[{"id":"style","strength":1}]}}"#,
        );
        assert!(bp.used_by(&generate));
        assert!(one.used_by(&generate));
        assert!(!Target::Blueprint("chroma").used_by(&generate));
        assert!(!Target::Lora {
            id: "other",
            arch: None
        }
        .used_by(&generate));
        assert!(!bp.used_by(&job(PromptTools, r#"{"blueprintId":"flux-dev"}"#)));
        assert!(!bp.used_by(&job(Generate, "not json")));
    }

    #[test]
    fn a_job_runs_the_custom_nodes_its_settings_need() {
        use gpu_jobs::JobKind::{Generate, PromptTools, Upscale};
        let job = |kind, params: &str| Job {
            id: "j".into(),
            status: crate::db::JobStatus::Queued,
            kind,
            params_json: params.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        };
        let nodes = |kind, params: &str| job_custom_nodes(&job(kind, params));
        let none: [&str; 0] = [];

        assert_eq!(
            nodes(Generate, r#"{"blueprintId":"flux-dev","values":{}}"#),
            none
        );
        // Refine with Ultimate SD Upscale, on a generate and on an Upscale job.
        assert_eq!(
            nodes(
                Generate,
                r#"{"values":{"upscale":{"modelId":"4x-ultrasharp","usdu":true}}}"#
            ),
            ["usdu"]
        );
        assert_eq!(
            nodes(
                Upscale,
                r#"{"sourceId":"g","upscale":{"modelId":"4x-ultrasharp","usdu":true}}"#
            ),
            ["usdu"]
        );
        assert_eq!(
            nodes(
                Upscale,
                r#"{"upscale":{"modelId":"4x-ultrasharp","usdu":false}}"#
            ),
            none
        );
        // SUPIR and SeedVR2 run on ComfyUI's own nodes and refine by themselves.
        for model in ["supir-v0q", "seedvr2-3b"] {
            assert_eq!(
                nodes(
                    Upscale,
                    &format!(r#"{{"upscale":{{"modelId":"{model}","usdu":true}}}}"#)
                ),
                none,
                "{model}"
            );
        }
        // A control image made from a photo runs the preprocessors; a ready-made map doesn't.
        let control = |preprocess: bool| {
            format!(
                r#"{{"values":{{"controlnet":{{"path":"c.png","controlType":"depth","model":"m.safetensors","preprocess":{preprocess}}}}}}}"#
            )
        };
        assert_eq!(nodes(Generate, &control(true)), ["controlnet_aux"]);
        assert_eq!(nodes(Generate, &control(false)), none);
        // Any style reference counts for IP-Adapter: the Blueprint's arch picks the node.
        assert_eq!(
            nodes(
                Generate,
                r#"{"values":{"styleReference":{"path":"s.png"},"upscale":{"usdu":true}}}"#
            ),
            ["usdu", "ipadapter"]
        );
        assert_eq!(
            nodes(Generate, r#"{"values":{"styleReference":null}}"#),
            none
        );
        assert_eq!(nodes(PromptTools, r#"{"upscale":{"usdu":true}}"#), none);
        assert_eq!(nodes(Generate, "not json"), none);
    }

    #[test]
    fn upscalers_and_prompt_tools_match_their_own_packs_downloads_and_jobs() {
        use gpu_jobs::JobKind::{Generate, PromptTools, Upscale};
        let upscale = |id: &str| DownloadSpec::Upscale { id: id.into() };
        let tools = |provider: &str| DownloadSpec::PromptTools {
            provider: provider.into(),
        };
        let sr = Target::Upscale("4x-ultrasharp");
        assert!(sr.owns(&PackRef::Upscale("4x-ultrasharp")));
        assert!(!sr.owns(&PackRef::Upscale("supir-v0q")));
        assert!(!sr.owns(&PackRef::PromptTools(PromptToolsModelId::Qwen4B)));
        assert!(sr.owns_download(&upscale("4x-ultrasharp")));
        assert!(!sr.owns_download(&upscale("usdu")));
        assert!(!sr.owns_download(&tools("qwenvl")));

        let pt = Target::PromptTools(PromptToolsModelId::Qwen4B);
        let nine = Target::PromptTools(PromptToolsModelId::Qwen9B);
        assert!(pt.owns(&PackRef::PromptTools(PromptToolsModelId::Qwen4B)));
        assert!(!pt.owns(&PackRef::PromptTools(PromptToolsModelId::Qwen9B)));
        assert!(!pt.owns(&PackRef::LegacyPromptTools));
        assert!(!pt.owns(&PackRef::Upscale("4x-ultrasharp")));
        // Each model owns its own download; the old provider ids name the 4B.
        assert!(pt.owns_download(&tools("qwen3.5-4b")));
        assert!(!pt.owns_download(&tools("qwen3.5-9b")));
        assert!(nine.owns_download(&tools("qwen3.5-9b")));
        assert!(pt.owns_download(&tools("qwenvl")));
        assert!(pt.owns_download(&tools("enhancer")));
        assert!(!nine.owns_download(&tools("qwenvl")));
        assert!(!pt.owns_download(&tools(prompt_tools::LEGACY_PROVIDER_ID)));
        assert!(!pt.owns_download(&upscale("4x-ultrasharp")));
        let old = Target::LegacyPromptTools;
        assert!(old.owns(&PackRef::LegacyPromptTools));
        assert!(!old.owns(&PackRef::PromptTools(PromptToolsModelId::Qwen4B)));
        assert!(!old.owns_download(&tools("qwenvl")));

        let job = |kind, params: &str| Job {
            id: "j".into(),
            status: crate::db::JobStatus::Queued,
            kind,
            params_json: params.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        };
        // Refine on a generate, and an Upscale job of a gallery image.
        let refine = job(
            Generate,
            r#"{"blueprintId":"flux-dev","values":{"upscale":{"modelId":"4x-ultrasharp"}}}"#,
        );
        let upscale_job = job(
            Upscale,
            r#"{"sourceId":"g1","sourcePath":"a.png","upscale":{"modelId":"4x-ultrasharp"}}"#,
        );
        assert!(sr.used_by(&refine));
        assert!(sr.used_by(&upscale_job));
        assert!(!Target::Upscale("supir-v0q").used_by(&upscale_job));
        assert!(!sr.used_by(&job(Generate, r#"{"blueprintId":"flux-dev","values":{}}"#)));
        // No model named is the default one.
        let default = job(Upscale, r#"{"upscale":{"modelId":""}}"#);
        assert_eq!(
            job_upscale_model(&default).as_deref(),
            Some(upscale::DEFAULT_UPSCALE_ID)
        );
        assert!(Target::Upscale(upscale::DEFAULT_UPSCALE_ID).used_by(&default));
        assert!(!Target::Blueprint("flux-dev").used_by(&upscale_job));

        // A job that names its model uses only that one; one queued before runs named
        // their model could run either.
        let runs_9b = job(PromptTools, r#"{"prompt":"a","model":"qwen3.5-9b"}"#);
        assert!(nine.used_by(&runs_9b));
        assert!(!pt.used_by(&runs_9b));
        assert_eq!(
            job_prompt_tools_model(&runs_9b),
            Some(PromptToolsModelId::Qwen9B)
        );
        assert!(pt.used_by(&job(PromptTools, "{}")));
        assert!(nine.used_by(&job(PromptTools, "{}")));
        assert!(!Target::LegacyPromptTools.used_by(&job(PromptTools, "{}")));
        assert!(!pt.used_by(&refine));
        assert!(!sr.used_by(&job(
            PromptTools,
            r#"{"upscale":{"modelId":"4x-ultrasharp"}}"#
        )));
    }

    #[test]
    fn the_chat_model_stays_while_a_chat_job_waits_runs_or_is_paused() {
        use crate::db::{JobKind, JobStatus};
        let t = crate::db::job_tests::temp_db();
        let chat = |model: &str| {
            serde_json::json!({
                "chat": { "threadId": "t1", "messageId": "m1" },
                "model": model,
                "thinking": true,
                "maxLength": 4096,
                "imagePaths": [],
                "conversation": { "system": "", "tools": [], "turns": [] },
            })
            .to_string()
        };
        let nine = Target::PromptTools(PromptToolsModelId::Qwen9B);
        let four = Target::PromptTools(PromptToolsModelId::Qwen4B);
        let uses = |target: Target<'_>| {
            t.db.list_active_jobs()
                .unwrap()
                .iter()
                .filter(|job| target.used_by(job))
                .count()
        };

        let first = t.db.create_job(JobKind::Chat, &chat("qwen3.5-9b")).unwrap();
        assert_eq!(uses(nine), 1, "a waiting chat job holds its model");
        assert_eq!(uses(four), 0, "but not the other one");

        // Running, then paused: still in the queue, still holding it.
        assert_eq!(t.db.start_next_job().unwrap().unwrap().id, first.id);
        assert_eq!(uses(nine), 1);
        t.db.transition_job(&first.id, JobStatus::Paused, None)
            .unwrap();
        assert_eq!(uses(nine), 1);

        // Finished, it lets go.
        t.db.transition_job(&first.id, JobStatus::Cancelled, None)
            .unwrap();
        assert_eq!(uses(nine), 0);

        // A chat job whose params can't be read could run either model.
        t.db.create_job(JobKind::Chat, "{}").unwrap();
        assert_eq!((uses(nine), uses(four)), (1, 1));
    }

    #[test]
    fn the_select_by_name_model_stays_while_a_queued_job_runs_it() {
        use crate::control_models::SEGMENTATION_ENTRY_ID;
        use gpu_jobs::JobKind::{Generate, RemoveBackground, SelectMask, Upscale};
        let job = |kind, params: &str| Job {
            id: "j".into(),
            status: crate::db::JobStatus::Queued,
            kind,
            params_json: params.into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        };
        let model = Target::ControlModel(SEGMENTATION_ENTRY_ID);
        let select = job(SelectMask, r#"{"imagePath":"a.png","query":"the dog"}"#);
        let cutout = job(
            RemoveBackground,
            r#"{"sourceId":"g1","sourcePath":"a.png"}"#,
        );
        assert!(model.used_by(&select));
        assert!(model.used_by(&cutout));
        assert_eq!(job_control_models(&select), [SEGMENTATION_ENTRY_ID]);
        // Not a ControlNet: neither job loads another catalog row, an upscaler or a node.
        assert!(!Target::ControlModel("sdxl-union-promax").used_by(&select));
        assert_eq!(job_upscale_model(&cutout), None);
        assert!(job_custom_nodes(&select).is_empty());
        assert!(job_custom_nodes(&cutout).is_empty());
        // A generate or an upscale never runs it.
        assert!(!model.used_by(&job(Generate, r#"{"blueprintId":"b","values":{}}"#)));
        assert!(!model.used_by(&job(Upscale, r#"{"upscale":{"modelId":""}}"#)));
        assert!(model.owns_download(&DownloadSpec::ControlModel {
            id: SEGMENTATION_ENTRY_ID.into()
        }));
    }

    #[test]
    fn uninstalling_an_upscaler_keeps_files_other_installed_packs_need() {
        // SUPIR v0Q and v0F share the SDXL checkpoint: removing one keeps it for the other.
        let root = temp_root("uninstall-upscale");
        let sdxl = "checkpoints/RealVisXL_V5.0_fp16.safetensors";
        let v0q = "model_patches/SUPIR-v0Q_fp16.safetensors";
        let v0f = "model_patches/SUPIR-v0F_fp16.safetensors";
        for f in [sdxl, v0q, v0f] {
            put(&root, f, b"weights");
        }
        let installed = ledger(&root, &[sdxl, v0q, v0f]);
        let supir = |id: &'static str, weights: &str| PackFiles {
            pack: PackRef::Upscale(id),
            files: vec![file(weights), file(sdxl)],
        };
        let packs = vec![supir("supir-v0q", v0q), supir("supir-v0f", v0f)];
        let target = Target::Upscale("supir-v0q");
        let protected = protected_files(&packs, target, &installed, &[]);
        let plan = plan_removal(&root, &[rel(v0q), rel(sdxl)], &protected, &installed);
        let (summary, forget) = remove_planned(plan, |p| fs::remove_file(p));
        assert_eq!((summary.removed, summary.kept), (1, 1));
        assert_eq!(forget, vec![v0q]);
        assert!(!root.join(rel(v0q)).exists());
        assert!(root.join(rel(sdxl)).is_file());
        let _ = fs::remove_dir_all(&root);
    }
}
