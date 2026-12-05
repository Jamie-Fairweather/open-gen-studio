//! The Catalog's shape in code. Every installable thing (a Blueprint, one arch variant of a
//! LoRA, an upscale model, Ultimate SD Upscale, SUPIR, a ControlNet or style reference model,
//! the custom nodes those install on first use, each Prompt Tools model, the ComfyUI runtime) is
//! one [`CatalogRow`]: the key of its download job, its title, how to tell it is installed,
//! the steps that install it, how it is uninstalled, and what the screens hear when its job
//! ends.
//!
//! [`row`] is the only place a [`DownloadSpec`] is matched on. Special cases (the two upscale
//! custom nodes, the Prompt Tools provider ids) are rows of their own, so nothing else in
//! the download manager asks which kind a job is.
//!
//! Every row's job end goes out the same way, through [`report_end`]: one
//! [`CatalogProgress`] naming the row by its spec, for a finished, failed or cancelled job.

use super::plan::{action_step, git_node_step, http_step, pip_step, PlannedStep};
use super::runtime_job;
use super::types::DownloadSpec;
use super::worker::JobEnd;
use crate::blueprints::{self, ManifestFile, UninstallSummary};
use crate::comfy;
use crate::commands::AppState;
use crate::control_models;
use crate::db::RuntimeInstallState;
use crate::ipc::{
    BlueprintsUpdated, CatalogOrigin, CatalogProgress, CustomNodesUpdated, InstallStage,
    LorasUpdated, UpscaleUpdated,
};
use crate::loras;
use crate::model_assets::InstalledModels;
use crate::prompt_tools::{self, PromptToolsModelId};
use crate::recipe::RecipeArch;
use crate::safety::image_check;
use crate::upscale;
use serde_json::json;
use std::path::PathBuf;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

/// Upscale id (and custom-node pin id) of Ultimate SD Upscale.
const USDU: &str = upscale::USDU_NODE_ID;
/// Upscale id (and custom-node pin id) of the SUPIR custom node on its own.
const SUPIR: &str = upscale::SUPIR_NODE_ID;

/// A file an http step downloads: `(label, url, dest, sha256)`.
type HttpFile = (String, String, PathBuf, &'static str);

/// One installable thing in the Catalog. See the module docs.
pub(crate) trait CatalogRow {
    /// The spec a job for this row records and reports, in its one canonical form (an alias
    /// the row was asked for by is not kept).
    fn spec(&self) -> DownloadSpec;

    /// Key of the row's download job: there is at most one unfinished job per key, and
    /// asking for a row whose job is under way joins that job.
    fn key(&self) -> String;

    /// What Downloads calls the job, read when it is queued.
    fn title(&self, app: &AppHandle) -> String;

    /// True when the row is installed and asking for it queues nothing.
    ///
    /// # Errors
    /// When what the row installs can't be read (an unknown Blueprint or pack).
    fn is_ready(&self, app: &AppHandle) -> Result<bool, String>;

    /// The steps that install the row, in order. `force` re-runs work that is already
    /// done (a Reinstall).
    ///
    /// # Errors
    /// Why the row can't be installed, in plain words; nothing is queued.
    fn plan(&self, app: &AppHandle, force: bool) -> Result<Vec<PlannedStep>, String>;

    /// Remove what the row installed that nothing else needs.
    ///
    /// # Errors
    /// When the row can't be uninstalled from the Catalog, or removal is refused.
    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        Err(format!("{} can't be uninstalled here", self.title(app)))
    }

    /// The worker took the row's job (first run, or a resume).
    fn on_start(&self, _app: &AppHandle) {}

    /// The job ended for good (`end` is never [`JobEnd::Paused`]), before the queue is sent
    /// to the screens. Also called when a queued or paused job is cancelled.
    fn on_end(&self, _app: &AppHandle, _end: &JobEnd) {}

    /// The status line a finished job's [`CatalogProgress`] carries.
    fn ready_message(&self, _app: &AppHandle) -> String {
        "Ready".into()
    }

    /// What else the screens hear when the job ends, after its [`CatalogProgress`]: the list
    /// the row is shown in reloads. Called by [`report_end`] for every end but a pause.
    fn on_done(&self, _app: &AppHandle, _end: &JobEnd) {}
}

/// Tell the screens how `row`'s job ended: one [`CatalogProgress`], then the row's own
/// [`CatalogRow::on_done`]. Called for every end but a pause (which sends nothing),
/// including a queued or paused job cancelled outside the worker.
pub(crate) fn report_end(app: &AppHandle, row: &dyn CatalogRow, end: &JobEnd) {
    let Some(progress) = end_progress(row.spec(), end, || row.ready_message(app)) else {
        return;
    };
    let _ = progress.emit(app);
    row.on_done(app, end);
}

/// The [`CatalogProgress`] for a job of `spec` that ended with `end`, with `ready` giving
/// the status line of a finished job. `None` for a pause, which is not an end.
fn end_progress(
    spec: DownloadSpec,
    end: &JobEnd,
    ready: impl FnOnce() -> String,
) -> Option<CatalogProgress> {
    let (stage, message) = match end {
        JobEnd::Done => (InstallStage::Done, ready()),
        JobEnd::Failed(err) => (InstallStage::Error, err.clone()),
        JobEnd::Cancelled => (InstallStage::Cancelled, "Cancelled".into()),
        JobEnd::Paused => return None,
    };
    Some(CatalogProgress {
        spec,
        stage,
        message,
    })
}

/// The row `spec` asks for.
///
/// # Errors
/// A Prompt Tools provider or runtime engine that names nothing installable.
pub(crate) fn row(spec: &DownloadSpec) -> Result<Box<dyn CatalogRow>, String> {
    Ok(match spec {
        DownloadSpec::Blueprint { id } => Box::new(Blueprint { id: id.clone() }),
        DownloadSpec::Lora { id, arch } => Box::new(LoraVariant {
            id: id.clone(),
            arch: *arch,
        }),
        DownloadSpec::Upscale { id } if id == USDU => Box::new(Usdu),
        DownloadSpec::Upscale { id } if id == SUPIR => Box::new(SupirNode),
        DownloadSpec::Upscale { id } => Box::new(UpscaleModel { id: id.clone() }),
        DownloadSpec::ControlModel { id } => {
            control_models::catalog_entry(id)?;
            Box::new(ControlModel { id: id.clone() })
        }
        DownloadSpec::CustomNode { id } => {
            let (id, name) = control_models::custom_node(id)?;
            Box::new(CustomNode { id, name })
        }
        DownloadSpec::PromptTools { provider } if provider == prompt_tools::LEGACY_PROVIDER_ID => {
            Box::new(LegacyPromptTools)
        }
        DownloadSpec::PromptTools { provider } => {
            let model = PromptToolsModelId::from_provider(provider)
                .ok_or_else(|| format!("Unknown Prompt Tools provider: {provider}"))?;
            Box::new(PromptToolsModel { model })
        }
        DownloadSpec::Runtime { engine } => {
            if engine != comfy::ENGINE {
                return Err(format!("unknown runtime engine: {engine}"));
            }
            Box::new(ComfyRuntime)
        }
    })
}

/// An Official or user Blueprint, by its list id (plain, or `official@<id>`).
struct Blueprint {
    id: String,
}

impl CatalogRow for Blueprint {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::Blueprint {
            id: self.id.clone(),
        }
    }

    fn key(&self) -> String {
        format!("blueprint:{}", self.id)
    }

    fn title(&self, app: &AppHandle) -> String {
        blueprints::get_detail(app, &self.id)
            .map(|b| b.name)
            .unwrap_or_else(|_| format!("Blueprint {}", self.id))
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        let detail = blueprints::get_detail(app, &self.id)?;
        Ok(detail.models_ready >= detail.model_count)
    }

    fn plan(&self, app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        let found = blueprints::locate(app, &self.id)?;
        blueprint_steps(
            &self.id,
            &found.manifest,
            found.source,
            &InstalledModels::load(app)?,
        )
    }

    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        blueprints::uninstall_models(app, &self.id)
    }

    // The toast names the Blueprint.
    fn ready_message(&self, app: &AppHandle) -> String {
        self.title(app)
    }

    fn on_done(&self, app: &AppHandle, _end: &JobEnd) {
        // Models a failed or cancelled job finished stay installed: the lists reload anyway.
        let _ = BlueprintsUpdated(self.id.clone()).emit(app);
    }
}

/// One arch variant of a LoRA pack.
struct LoraVariant {
    id: String,
    arch: RecipeArch,
}

impl CatalogRow for LoraVariant {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::Lora {
            id: self.id.clone(),
            arch: self.arch,
        }
    }

    fn key(&self) -> String {
        format!("lora:{}:{}", self.id, self.arch)
    }

    fn title(&self, app: &AppHandle) -> String {
        let name =
            loras::get_lora(app, &self.id).map_or_else(|_| format!("LoRA {}", self.id), |p| p.name);
        format!("{name} ({})", self.arch)
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        let pack = loras::get_lora(app, &self.id)?;
        let arch = self.arch.as_str();
        Ok(pack.variants.iter().any(|v| v.arch == arch && v.ready))
    }

    fn plan(&self, app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        let plan = loras::variant_download(app, &self.id, self.arch.as_str())?;
        Ok(vec![http_step(
            plan.filename.clone(),
            &plan.url,
            &plan.dest,
            plan.sha256.as_deref(),
        )])
    }

    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        loras::uninstall_variant(app, &self.id, self.arch.as_str())
    }

    fn on_done(&self, app: &AppHandle, _end: &JobEnd) {
        let _ = LorasUpdated(self.id.clone()).emit(app);
    }
}

/// What else an upscale row tells the screens when its job ends, under its upscale `id`.
/// Its [`CatalogProgress`] is the only end event an install sends: the custom-node steps
/// inside it (SUPIR's node in a weights job) report nothing of their own.
fn upscale_on_done(app: &AppHandle, id: &str) {
    // A weights job cancelled after its SUPIR node step leaves SUPIR installed: reload.
    let _ = UpscaleUpdated(id.into()).emit(app);
}

/// An upscale model from the upscale catalog (its weights, and for SUPIR weights the SUPIR
/// node and the companion SDXL checkpoint).
struct UpscaleModel {
    id: String,
}

impl CatalogRow for UpscaleModel {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::Upscale {
            id: self.id.clone(),
        }
    }

    fn key(&self) -> String {
        format!("upscale:{}", self.id)
    }

    fn title(&self, app: &AppHandle) -> String {
        upscale::list_upscalers(app)
            .ok()
            .and_then(|list| list.into_iter().find(|m| m.id == self.id))
            .map_or_else(|| format!("Upscale {}", self.id), |m| m.name)
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        Ok(upscale::list_upscalers(app)?
            .into_iter()
            .any(|m| m.id == self.id && m.ready))
    }

    fn plan(&self, app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        Ok(upscale_model_steps(
            upscale::model_needs_supir(&self.id),
            upscale::http_files(app, &self.id)?,
        ))
    }

    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        upscale::uninstall_model(app, &self.id)
    }

    fn on_done(&self, app: &AppHandle, _end: &JobEnd) {
        upscale_on_done(app, &self.id);
    }
}

/// A ControlNet model, or the models a style reference loads, from the ControlNet catalog.
struct ControlModel {
    id: String,
}

impl CatalogRow for ControlModel {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::ControlModel {
            id: self.id.clone(),
        }
    }

    fn key(&self) -> String {
        format!("control-model:{}", self.id)
    }

    fn title(&self, _app: &AppHandle) -> String {
        control_models::catalog_entry(&self.id)
            .map_or_else(|_| format!("ControlNet {}", self.id), |e| e.name.into())
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        let entry = control_models::catalog_entry(&self.id)?;
        Ok(control_models::entry_ready(
            &InstalledModels::load(app)?,
            entry,
        ))
    }

    fn plan(&self, app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        Ok(control_models::http_files(app, &self.id)?
            .into_iter()
            .map(|(label, url, dest, sha256)| http_step(label, &url, &dest, Some(sha256)))
            .collect())
    }

    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        control_models::uninstall_model(app, &self.id)
    }

    // The toast names the model; the Studio reloads its lists on this event.
    fn ready_message(&self, app: &AppHandle) -> String {
        self.title(app)
    }
}

/// A custom node ControlNet or style reference installs on first use (the preprocessors,
/// with their Python packages and weights, or IP-Adapter), at its pin. A generate that needs
/// it installs it itself; this row is how it is uninstalled (and installed again from
/// Downloads).
struct CustomNode {
    /// Pin id.
    id: &'static str,
    /// What the screens call it.
    name: &'static str,
}

impl CatalogRow for CustomNode {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::CustomNode { id: self.id.into() }
    }

    fn key(&self) -> String {
        format!("custom-node:{}", self.id)
    }

    fn title(&self, _app: &AppHandle) -> String {
        self.name.into()
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        Ok(control_models::node_ready(app, self.id))
    }

    fn plan(&self, _app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        Ok(custom_node_steps(self.id, self.name))
    }

    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        control_models::uninstall_node(app, self.id)
    }

    fn ready_message(&self, app: &AppHandle) -> String {
        self.title(app)
    }

    fn on_done(&self, app: &AppHandle, _end: &JobEnd) {
        let _ = CustomNodesUpdated(self.id.into()).emit(app);
    }
}

/// The Ultimate SD Upscale custom node, at its pin.
struct Usdu;

impl CatalogRow for Usdu {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::Upscale { id: USDU.into() }
    }

    fn key(&self) -> String {
        format!("upscale:{USDU}")
    }

    fn title(&self, _app: &AppHandle) -> String {
        "Ultimate SD Upscale".into()
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        Ok(upscale::usdu_at_pin(app))
    }

    fn plan(&self, _app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        Ok(usdu_steps())
    }

    // Refused while a queued job refines with it; the next one installs it again.
    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        upscale::uninstall_usdu(app)
    }

    fn on_done(&self, app: &AppHandle, _end: &JobEnd) {
        upscale_on_done(app, USDU);
    }
}

/// The SUPIR custom node with its import fix and Python dependencies (no weights).
struct SupirNode;

impl CatalogRow for SupirNode {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::Upscale { id: SUPIR.into() }
    }

    fn key(&self) -> String {
        format!("upscale:{SUPIR}")
    }

    fn title(&self, _app: &AppHandle) -> String {
        "SUPIR".into()
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        Ok(upscale::supir_ready(app))
    }

    fn plan(&self, _app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        Ok(supir_node_steps())
    }

    // Refused while a SUPIR model is installed: each SUPIR model's own Uninstall takes the
    // node along with the last of them.
    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        upscale::uninstall_supir_node(app)
    }

    fn on_done(&self, app: &AppHandle, _end: &JobEnd) {
        upscale_on_done(app, SUPIR);
    }
}

/// One Prompt Tools model: its one file. A provider id older builds used asks for the
/// model it now names ([`PromptToolsModelId::from_provider`]).
struct PromptToolsModel {
    model: PromptToolsModelId,
}

impl CatalogRow for PromptToolsModel {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::PromptTools {
            provider: self.model.as_str().into(),
        }
    }

    fn key(&self) -> String {
        format!("prompt-tools:{}", self.model.as_str())
    }

    fn title(&self, _app: &AppHandle) -> String {
        format!("{} (Prompt Tools)", self.model.name())
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        Ok(prompt_tools::model_ready(app, self.model))
    }

    fn plan(&self, app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        Ok(prompt_tools_steps(prompt_tools::http_files(
            app, self.model,
        )?))
    }

    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        prompt_tools::uninstall(app, self.model)
    }

    // The job's step downloads the file directly, so its CatalogProgress is the only end
    // the screens hear (a tool run only checks that the file is there). The tools re-check
    // readiness when the job leaves the queue.
    fn ready_message(&self, _app: &AppHandle) -> String {
        format!("{} ready", self.model.name())
    }
}

/// The Prompt Tools model older builds installed (Qwen3-VL and its custom node). Storage
/// lists it while its files are there; it can only be uninstalled.
struct LegacyPromptTools;

impl CatalogRow for LegacyPromptTools {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::PromptTools {
            provider: prompt_tools::LEGACY_PROVIDER_ID.into(),
        }
    }

    fn key(&self) -> String {
        format!("prompt-tools:{}", prompt_tools::LEGACY_PROVIDER_ID)
    }

    fn title(&self, _app: &AppHandle) -> String {
        prompt_tools::LEGACY_NAME.into()
    }

    fn is_ready(&self, _app: &AppHandle) -> Result<bool, String> {
        Ok(false)
    }

    fn plan(&self, _app: &AppHandle, _force: bool) -> Result<Vec<PlannedStep>, String> {
        Err(
            "The old Prompt Tools model can't be installed any more. Install Qwen3.5 from \
             Image to Prompt or Prompt Enhancer instead."
                .into(),
        )
    }

    fn uninstall(&self, app: &AppHandle) -> Result<UninstallSummary, String> {
        prompt_tools::uninstall_legacy(app)
    }
}

/// The ComfyUI runtime, at the pinned portable for this PC's GPU.
struct ComfyRuntime;

impl CatalogRow for ComfyRuntime {
    fn spec(&self) -> DownloadSpec {
        DownloadSpec::Runtime {
            engine: comfy::ENGINE.into(),
        }
    }

    fn key(&self) -> String {
        format!("runtime:{}", comfy::ENGINE)
    }

    fn title(&self, _app: &AppHandle) -> String {
        format!("ComfyUI {}", comfy::pinned_version())
    }

    fn is_ready(&self, app: &AppHandle) -> Result<bool, String> {
        // Must match the chosen GPU portable pin (e.g. nvidia vs amd), not just files on disk.
        let Ok(kind) = comfy::portable_kind_for_app(app) else {
            return Ok(false);
        };
        let state = app.state::<AppState>();
        let db = state.db.lock().map_err(|e| e.to_string())?;
        Ok(match db.get_runtime_by_engine(comfy::ENGINE)? {
            // A failed *start* doesn't count against the install; only its install state does.
            Some(rt) => {
                rt.install_state == RuntimeInstallState::Installed
                    && comfy::portable_install_usable(&rt.install_path, kind)
            }
            None => false,
        })
    }

    fn plan(&self, app: &AppHandle, force: bool) -> Result<Vec<PlannedStep>, String> {
        let kind = comfy::portable_kind_for_app(app)?;
        let pin = comfy::resolve_portable_download(kind)?;
        let dest = comfy::portable_archive_path(app, kind)?;
        let download = http_step(
            format!(
                "Download ComfyUI {} ({})",
                comfy::pinned_version(),
                kind.as_str()
            ),
            pin.url,
            &dest,
            Some(pin.sha256),
        );
        Ok(runtime_steps(download, comfy::ENGINE, force))
    }

    // The runtime row reads "installing", and the GPU lane is held, for the whole job.
    fn on_start(&self, app: &AppHandle) {
        if let Err(e) = runtime_job::begin(app) {
            log::warn!("runtime install state: {e}");
        }
    }

    // The row reads "installed" only now, after the last step (not at configure).
    fn on_end(&self, app: &AppHandle, end: &JobEnd) {
        let outcome = match end {
            JobEnd::Done => runtime_job::Outcome::Done,
            JobEnd::Failed(err) => runtime_job::Outcome::Failed(err),
            JobEnd::Cancelled => runtime_job::Outcome::Cancelled,
            // A paused job has not ended: the runtime keeps reading "installing".
            JobEnd::Paused => return,
        };
        runtime_job::finish(app, outcome);
    }

    // Its CatalogProgress is what ends runtimeBusy on the ComfyUI card, a cancel included
    // (closing mid-extract leaves it stuck otherwise), and what warm-starts a fresh install.
    fn ready_message(&self, _app: &AppHandle) -> String {
        format!("ComfyUI {} installed", comfy::pinned_version())
    }
}

/// Steps for a Blueprint install: check its Hugging Face license acceptances (when a file
/// still to download has one), clone its custom nodes (when it has any), then one http step
/// per model that has a download URL.
///
/// The acceptance check comes first, so no file downloads (not even one from an open
/// mirror) until the license was accepted on the maker's page.
///
/// Custom nodes must pass [`blueprints::checked_custom_nodes`]: only an Official Blueprint
/// (`source`) may list them, each pinned to a commit. Anything else is refused here, before
/// a job is queued.
///
/// A file with no URL is one the user places by hand. When any such file is missing the
/// install is refused, naming the files to put in place: otherwise the job would finish
/// and the Blueprint would still never be ready. A Blueprint with nothing else to do is
/// refused rather than queued as a job that does nothing.
///
/// An Official Blueprint also downloads the image safety check's classifier when it is
/// missing (see [`crate::safety::image_check`]), so it arrives with the first one.
fn blueprint_steps(
    id: &str,
    manifest: &ManifestFile,
    source: CatalogOrigin,
    installed: &InstalledModels,
) -> Result<Vec<PlannedStep>, String> {
    let mut steps = Vec::new();
    // Only Official manifests carry acceptance gates (`locate` drops them from Mine packs).
    if source == CatalogOrigin::Official
        && !blueprints::pending_acceptances(manifest, installed).is_empty()
    {
        steps.push(action_step(
            "Check license acceptance",
            json!({ "action": "blueprint_acceptance", "id": id }),
        ));
    }
    if !blueprints::checked_custom_nodes(id, manifest, source)?.is_empty() {
        steps.push(action_step(
            "Install custom nodes",
            json!({ "action": "blueprint_nodes", "id": id }),
        ));
    }
    let mut missing_local = Vec::new();
    for model in &manifest.models {
        if model.url.trim().is_empty() {
            if !blueprints::model_is_ready(model, installed) {
                missing_local.push(format!(
                    "models/{}/{}",
                    model.path.trim_end_matches(['/', '\\']),
                    model.filename
                ));
            }
            continue;
        }
        let dest = blueprints::model_dest(installed.root(), model)?;
        steps.push(http_step(
            model.filename.clone(),
            &model.url,
            &dest,
            model.sha256.as_deref(),
        ));
    }
    if !missing_local.is_empty() {
        let (these, files) = if missing_local.len() == 1 {
            ("this file", "it")
        } else {
            ("these files", "them")
        };
        return Err(format!(
            "{} needs {these} that it can't download: {}. Put {files} in place yourself, \
             then install again.",
            manifest.name,
            missing_local.join(", ")
        ));
    }
    if steps.is_empty() {
        return Err(format!("{} has nothing to install", manifest.name));
    }
    if source == CatalogOrigin::Official && !image_check::model_ready(installed) {
        steps.push(http_step(
            image_check::MODEL_LABEL.into(),
            image_check::MODEL_URL,
            &image_check::model_dest(installed.root()),
            Some(image_check::MODEL_SHA256),
        ));
    }
    Ok(steps)
}

/// Steps for Ultimate SD Upscale: its custom node at the pin.
fn usdu_steps() -> Vec<PlannedStep> {
    vec![git_node_step("Ultimate SD Upscale", USDU)]
}

/// Steps for custom node `id` (called `name`): the node at its pin, then for the
/// preprocessors their Python packages and weights (the same work a generate does on first
/// use).
fn custom_node_steps(id: &str, name: &str) -> Vec<PlannedStep> {
    let mut steps = vec![git_node_step(name, id)];
    if id == crate::pins::CONTROLNET_AUX_NODE_ID {
        steps.push(action_step(
            "Preprocessor packages and weights",
            json!({ "action": "controlnet_aux_prepare" }),
        ));
    }
    steps
}

/// Steps for the SUPIR node: the node at its pin (with its import fix), then its own Python
/// dependencies.
///
/// Each optional pack installs here, through its own job, so a failed pip run fails only
/// that pack and its row keeps reading not installed.
fn supir_node_steps() -> Vec<PlannedStep> {
    vec![
        git_node_step("SUPIR custom node", SUPIR),
        pip_step("SUPIR Python dependencies", "supir_deps"),
    ]
}

/// Steps for an upscale model: the SUPIR node first when the weights need it, then the
/// weight `files`.
fn upscale_model_steps(needs_supir: bool, files: Vec<HttpFile>) -> Vec<PlannedStep> {
    let mut steps = if needs_supir {
        supir_node_steps()
    } else {
        Vec::new()
    };
    for (label, url, dest, sha256) in files {
        steps.push(http_step(label, &url, &dest, Some(sha256)));
    }
    steps
}

/// Steps for a Prompt Tools model: its weight `files`. `TextGenerateV2` is built into
/// ComfyUI, so there is no custom node or Python package to install.
fn prompt_tools_steps(files: Vec<HttpFile>) -> Vec<PlannedStep> {
    files
        .into_iter()
        .map(|(label, url, dest, sha256)| http_step(label, &url, &dest, Some(sha256)))
        .collect()
}

/// Steps for the ComfyUI runtime: `download` the pinned portable, unpack it, configure it,
/// and get its Python ready for pip.
///
/// Nothing optional: SUPIR, Ultimate SD Upscale and Prompt Tools install through their own
/// rows when first needed, so a failure in one of them never fails the runtime.
fn runtime_steps(download: PlannedStep, engine: &str, force: bool) -> Vec<PlannedStep> {
    vec![
        download,
        action_step(
            "Extract",
            json!({ "action": "runtime_extract", "engine": engine, "force": force }),
        ),
        action_step(
            "Configure",
            json!({ "action": "runtime_configure", "engine": engine, "force": force }),
        ),
        action_step(
            "Prepare Python",
            json!({ "action": "runtime_python_deps", "engine": engine }),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::DownloadStepKind;
    use serde_json::Value;

    /// The kind of each step, in order.
    fn kinds(steps: &[PlannedStep]) -> Vec<DownloadStepKind> {
        steps.iter().map(|s| s.step_kind).collect()
    }

    fn manifest(custom_nodes: Value, models: Value) -> ManifestFile {
        serde_json::from_value(json!({
            "id": "pack",
            "name": "Test Pack",
            "category": "image",
            "runtime": "comfyui",
            "customNodes": custom_nodes,
            "models": models,
        }))
        .unwrap()
    }

    const OFFICIAL: CatalogOrigin = CatalogOrigin::Official;

    /// A custom node entry pinned the way an Official Blueprint must pin it.
    fn pinned_node() -> Value {
        json!({
            "name": "node",
            "repo": "https://github.com/example/node.git",
            "commit": "0123456789abcdef0123456789abcdef01234567",
        })
    }

    fn model(path: &str, filename: &str, url: &str) -> Value {
        json!({ "path": path, "filename": filename, "url": url })
    }

    /// An empty ledger for a models folder that does not exist, so nothing on disk affects
    /// the plan.
    fn empty() -> InstalledModels {
        InstalledModels::empty(&std::env::temp_dir().join("ogs-plan-missing-models-root"))
    }

    /// A models folder holding the user-placed file `loras/local.safetensors`.
    fn with_local_file(tag: &str) -> (std::path::PathBuf, InstalledModels) {
        let root = crate::user_packs::tests::temp_root(tag);
        std::fs::create_dir_all(root.join("loras")).unwrap();
        std::fs::write(root.join("loras").join("local.safetensors"), b"mine").unwrap();
        let installed = InstalledModels::empty(&root);
        (root, installed)
    }

    fn file(name: &str, sha256: &'static str) -> HttpFile {
        (
            name.to_string(),
            format!("https://example.com/{name}"),
            PathBuf::from(name),
            sha256,
        )
    }

    fn upscale(id: &str) -> DownloadSpec {
        DownloadSpec::Upscale { id: id.into() }
    }

    fn prompt_tools(provider: &str) -> DownloadSpec {
        DownloadSpec::PromptTools {
            provider: provider.into(),
        }
    }

    #[test]
    fn each_row_keeps_the_job_key_older_builds_stored() {
        // Unfinished jobs in an existing library are joined by these keys.
        let cases = [
            (
                DownloadSpec::Blueprint {
                    id: "official@krea2".into(),
                },
                "blueprint:official@krea2",
            ),
            (
                DownloadSpec::Lora {
                    id: "a:b".into(),
                    arch: RecipeArch::ZImage,
                },
                "lora:a:b:z-image",
            ),
            (upscale("4x-ultrasharp"), "upscale:4x-ultrasharp"),
            (upscale("usdu"), "upscale:usdu"),
            (upscale("supir"), "upscale:supir"),
            (
                DownloadSpec::ControlModel {
                    id: "sdxl-union-promax".into(),
                },
                "control-model:sdxl-union-promax",
            ),
            (
                DownloadSpec::CustomNode {
                    id: "controlnet_aux".into(),
                },
                "custom-node:controlnet_aux",
            ),
            (
                DownloadSpec::CustomNode {
                    id: "ipadapter".into(),
                },
                "custom-node:ipadapter",
            ),
            (prompt_tools("qwen3.5-9b"), "prompt-tools:qwen3.5-9b"),
            (prompt_tools("qwen3.5-4b"), "prompt-tools:qwen3.5-4b"),
            (
                prompt_tools("qwen3-vl-8b-old"),
                "prompt-tools:qwen3-vl-8b-old",
            ),
            (
                DownloadSpec::Runtime {
                    engine: "comfyui".into(),
                },
                "runtime:comfyui",
            ),
        ];
        for (spec, key) in cases {
            let row = row(&spec).unwrap();
            assert_eq!(row.key(), key);
            assert_eq!(row.spec(), spec, "{key} reports the spec it was asked for");
            assert_eq!(row.spec().kind(), spec.kind());
        }
    }

    #[test]
    fn old_prompt_tools_provider_ids_resolve_to_a_new_row() {
        for provider in [
            "qwenvl",
            "qwen3-vl-8b",
            "enhancer",
            "instruct-gguf",
            "joycaption",
        ] {
            let row = row(&prompt_tools(provider)).unwrap();
            assert_eq!(row.key(), "prompt-tools:qwen3.5-4b", "{provider}");
            assert_eq!(row.spec(), prompt_tools("qwen3.5-4b"), "{provider}");
        }
        let err = row(&prompt_tools("llava")).err().unwrap();
        assert!(err.contains("Unknown Prompt Tools provider"), "{err}");
    }

    #[test]
    fn each_prompt_tools_model_is_a_row_of_its_own() {
        let nine = row(&prompt_tools("qwen3.5-9b")).unwrap();
        let four = row(&prompt_tools("qwen3.5-4b")).unwrap();
        assert_ne!(nine.key(), four.key());
        assert_ne!(nine.spec(), four.spec());
    }

    #[test]
    fn an_unknown_control_model_is_refused() {
        let err = row(&DownloadSpec::ControlModel { id: "nope".into() })
            .err()
            .unwrap();
        assert!(err.contains("Unknown ControlNet or style model"), "{err}");
    }

    #[test]
    fn only_the_first_use_nodes_are_custom_node_rows() {
        // Ultimate SD Upscale and SUPIR have rows of their own; the old Prompt Tools node
        // goes with the old model's row.
        for id in ["usdu", "supir", "qwenvl", "nope"] {
            let err = row(&DownloadSpec::CustomNode { id: id.into() })
                .err()
                .unwrap();
            assert!(err.contains("Unknown custom node"), "{err}");
        }
    }

    #[test]
    fn a_custom_node_installs_what_a_generate_would_on_first_use() {
        let ipadapter = custom_node_steps("ipadapter", "IP-Adapter node");
        assert_eq!(kinds(&ipadapter), [DownloadStepKind::GitNode]);
        assert_eq!(ipadapter[0].spec["pinId"], "ipadapter");

        let aux = custom_node_steps("controlnet_aux", "ControlNet preprocessors");
        assert_eq!(
            kinds(&aux),
            [DownloadStepKind::GitNode, DownloadStepKind::Action]
        );
        assert_eq!(aux[0].spec["pinId"], "controlnet_aux");
        assert_eq!(aux[1].spec["action"], "controlnet_aux_prepare");
    }

    #[test]
    fn an_unknown_runtime_engine_is_refused() {
        let err = row(&DownloadSpec::Runtime {
            engine: "a1111".into(),
        })
        .err()
        .unwrap();
        assert!(err.contains("unknown runtime engine"), "{err}");
    }

    #[test]
    fn blueprint_plan_is_custom_nodes_then_one_http_step_per_download() {
        let m = manifest(
            json!([pinned_node()]),
            json!([
                model("vae", "a.safetensors", "https://example.com/a"),
                model("loras/", "local.safetensors", ""),
                model("unet", "b.safetensors", "https://example.com/b"),
            ]),
        );
        let (root, installed) = with_local_file("plan-steps");

        let steps = blueprint_steps("pack", &m, OFFICIAL, &installed).unwrap();

        assert_eq!(
            kinds(&steps),
            [
                DownloadStepKind::Action,
                DownloadStepKind::Http,
                DownloadStepKind::Http,
                DownloadStepKind::Http
            ]
        );
        assert_eq!(steps[0].spec["action"], "blueprint_nodes");
        assert_eq!(steps[1].spec["url"], "https://example.com/a");
        assert_eq!(steps[2].spec["url"], "https://example.com/b");
        // Then the image check, which every Official Blueprint brings when it is missing.
        assert_eq!(steps[3].spec["url"], image_check::MODEL_URL);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn official_blueprints_bring_the_image_check_and_mine_never_do() {
        let m = manifest(
            json!([]),
            json!([model("vae", "a.safetensors", "https://example.com/a")]),
        );
        let steps = blueprint_steps("pack", &m, OFFICIAL, &empty()).unwrap();
        let last = steps.last().unwrap();
        assert_eq!(last.label, image_check::MODEL_LABEL);
        assert_eq!(last.spec["url"], image_check::MODEL_URL);
        assert_eq!(last.spec["sha256"], image_check::MODEL_SHA256);
        assert_eq!(
            last.spec["dest"],
            image_check::model_dest(empty().root())
                .to_string_lossy()
                .as_ref()
        );

        let mine = blueprint_steps("pack", &m, CatalogOrigin::Mine, &empty()).unwrap();
        assert!(mine.iter().all(|s| s.spec["url"] != image_check::MODEL_URL));

        // Already installed (downloaded and still its recorded size): not downloaded again.
        let root = crate::user_packs::tests::temp_root("plan-image-check");
        let dest = image_check::model_dest(&root);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, b"weights").unwrap();
        let installed = InstalledModels::new(
            root.clone(),
            [crate::db::ModelAsset {
                rel_path: image_check::MODEL_REL_PATH.into(),
                url: image_check::MODEL_URL.into(),
                size: 7,
                sha256: Some(image_check::MODEL_SHA256.into()),
                completed_at: 1,
            }],
        );
        let steps = blueprint_steps("pack", &m, OFFICIAL, &installed).unwrap();
        assert_eq!(kinds(&steps), [DownloadStepKind::Http]);
        assert_eq!(steps[0].spec["url"], "https://example.com/a");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_official_blueprints_may_install_custom_nodes() {
        let downloads = json!([model("vae", "a.safetensors", "https://example.com/a")]);
        let m = manifest(json!([pinned_node()]), downloads.clone());

        // SEC-9: a Blueprint the user added (or was sent) would run its code on this PC.
        let err = blueprint_steps("pack", &m, CatalogOrigin::Mine, &empty()).unwrap_err();
        assert!(err.contains("third-party code"), "{err}");

        // The same pack without custom nodes still installs.
        let plain = manifest(json!([]), downloads);
        assert_eq!(
            blueprint_steps("pack", &plain, CatalogOrigin::Mine, &empty())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn official_custom_nodes_must_be_pinned_to_a_commit() {
        let downloads = json!([model("vae", "a.safetensors", "https://example.com/a")]);
        // The old shape: a URL and no commit (it cloned the branch tip).
        let mut unpinned =
            vec![json!({ "name": "node", "url": "https://github.com/example/node.git" })];
        for (key, bad) in [
            ("commit", "main"),
            ("commit", "0123456"),
            ("repo", "ssh://git@github.com/example/node.git"),
            ("repo", "--upload-pack=calc.exe"),
            ("name", "C:node"),
            ("name", "node:stream"),
            ("name", "../node"),
            ("name", "ComfyUI-SUPIR"),
        ] {
            let mut node = pinned_node();
            node[key] = json!(bad);
            unpinned.push(node);
        }
        for node in unpinned {
            let m = manifest(json!([node.clone()]), downloads.clone());
            assert!(
                blueprint_steps("pack", &m, OFFICIAL, &empty()).is_err(),
                "{node}"
            );
        }
    }

    #[test]
    fn blueprint_http_steps_carry_the_pinned_sha256() {
        let sha = "ab".repeat(32);
        let mut pinned = model("vae", "a.safetensors", "https://example.com/a");
        pinned["sha256"] = json!(sha);
        let m = manifest(
            json!([]),
            json!([
                pinned,
                model("unet", "b.safetensors", "https://example.com/b")
            ]),
        );

        let steps = blueprint_steps("pack", &m, OFFICIAL, &empty()).unwrap();

        // The worker checks the download against this before the file counts as installed.
        assert_eq!(steps[0].spec["sha256"], json!(sha));
        assert_eq!(steps[1].spec["sha256"], Value::Null);
    }

    #[test]
    fn a_mirror_download_waits_for_the_license_check_in_the_makers_repo() {
        // Krea 2's files come from an open mirror; its license is accepted on Krea's page.
        let mut unet = model(
            "diffusion_models",
            "krea.safetensors",
            "https://huggingface.co/Comfy-Org/Krea-2/resolve/abc/krea.safetensors",
        );
        unet["acceptance"] = json!({
            "hfPage": "https://huggingface.co/krea/Krea-2-Turbo",
            "checkRepo": "krea/Krea-2-Turbo",
            "checkRevision": "0123456789abcdef0123456789abcdef01234567",
            "checkFile": "model_index.json",
        });
        let models = json!([unet, model("vae", "a.safetensors", "https://example.com/a")]);
        let m = manifest(json!([pinned_node()]), models.clone());

        let steps = blueprint_steps("pack", &m, OFFICIAL, &empty()).unwrap();

        // The check runs before anything else, so no file downloads before it passes.
        assert_eq!(steps[0].spec["action"], "blueprint_acceptance");
        assert_eq!(steps[0].spec["id"], "pack");
        assert_eq!(steps[1].spec["action"], "blueprint_nodes");
        assert_eq!(
            kinds(&steps[2..]),
            [
                DownloadStepKind::Http,
                DownloadStepKind::Http,
                DownloadStepKind::Http
            ]
        );

        // A Blueprint the user added never runs it, even if its manifest copies the field.
        let plain = manifest(json!([]), models);
        let mine = blueprint_steps("pack", &plain, CatalogOrigin::Mine, &empty()).unwrap();
        assert!(mine
            .iter()
            .all(|s| s.spec["action"] != "blueprint_acceptance"));

        // Nothing left to download from the gated file: nothing to check.
        let none = manifest(
            json!([]),
            json!([model("vae", "a.safetensors", "https://example.com/a")]),
        );
        let steps = blueprint_steps("pack", &none, OFFICIAL, &empty()).unwrap();
        assert!(steps
            .iter()
            .all(|s| s.spec["action"] != "blueprint_acceptance"));
        assert_eq!(steps[0].spec["url"], "https://example.com/a");
    }

    #[test]
    fn missing_local_only_file_fails_the_install_even_with_downloads() {
        // BP-18: this used to queue the downloads, "finish", and never be ready.
        let m = manifest(
            json!([]),
            json!([
                model("vae", "a.safetensors", "https://example.com/a"),
                model("checkpoints/", "mine.safetensors", "  "),
            ]),
        );

        let err = blueprint_steps("pack", &m, OFFICIAL, &empty()).unwrap_err();

        assert_eq!(
            err,
            "Test Pack needs this file that it can't download: \
             models/checkpoints/mine.safetensors. Put it in place yourself, then install again."
        );
    }

    #[test]
    fn local_only_blueprint_is_refused_with_every_missing_file() {
        let m = manifest(
            json!([]),
            json!([
                model("checkpoints/", "mine.safetensors", ""),
                model("loras", "local.safetensors", ""),
                model("vae", "also.safetensors", ""),
            ]),
        );
        let (root, installed) = with_local_file("plan-local-only");

        let err = blueprint_steps("pack", &m, OFFICIAL, &installed).unwrap_err();

        assert!(err.contains("needs these files"), "{err}");
        assert!(err.contains("models/checkpoints/mine.safetensors"), "{err}");
        assert!(err.contains("models/vae/also.safetensors"), "{err}");
        assert!(
            !err.contains("local.safetensors"),
            "present file listed: {err}"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn blueprint_with_nothing_left_to_do_is_refused() {
        let err = blueprint_steps("pack", &manifest(json!([]), json!([])), OFFICIAL, &empty())
            .unwrap_err();
        assert_eq!(err, "Test Pack has nothing to install");

        // Every file is user-placed and already there.
        let (root, installed) = with_local_file("plan-nothing");
        let m = manifest(json!([]), json!([model("loras", "local.safetensors", "")]));
        let err = blueprint_steps("pack", &m, OFFICIAL, &installed).unwrap_err();
        assert_eq!(err, "Test Pack has nothing to install");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn runtime_plan_installs_only_comfyui() {
        let download = http_step(
            "Download ComfyUI".into(),
            "https://example.com/comfy.7z",
            std::path::Path::new("comfy.7z"),
            None,
        );

        let steps = runtime_steps(download, comfy::ENGINE, false);

        let actions: Vec<_> = steps
            .iter()
            .map(|s| s.spec["action"].as_str().unwrap_or("download"))
            .collect();
        // GAPARCH-1: the last step used to install SUPIR, USDU and QwenVL too.
        assert_eq!(
            actions,
            [
                "download",
                "runtime_extract",
                "runtime_configure",
                "runtime_python_deps"
            ]
        );
        assert!(steps.iter().all(|s| !matches!(
            s.step_kind,
            DownloadStepKind::GitNode | DownloadStepKind::Pip
        )));
    }

    #[test]
    fn supir_installs_its_own_python_deps_before_the_weights() {
        let steps = upscale_model_steps(true, vec![file("SUPIR-v0Q_fp16.safetensors", "ab")]);

        assert_eq!(
            kinds(&steps),
            [
                DownloadStepKind::GitNode,
                DownloadStepKind::Pip,
                DownloadStepKind::Http
            ]
        );
        assert_eq!(steps[0].spec["pinId"], "supir");
        assert_eq!(steps[1].spec["action"], "supir_deps");

        let node_only = supir_node_steps();
        assert_eq!(
            kinds(&node_only),
            [DownloadStepKind::GitNode, DownloadStepKind::Pip],
            "the SUPIR row installs node and deps"
        );
    }

    #[test]
    fn usdu_and_sr_models_need_no_pip_step() {
        let usdu = usdu_steps();
        assert_eq!(kinds(&usdu), [DownloadStepKind::GitNode]);
        assert_eq!(usdu[0].spec["pinId"], "usdu");

        let sr = upscale_model_steps(false, vec![file("4x.pth", "cd")]);
        assert_eq!(kinds(&sr), [DownloadStepKind::Http]);
        assert_eq!(sr[0].spec["sha256"], "cd");
    }

    #[test]
    fn a_prompt_tools_model_installs_its_file_and_nothing_else() {
        // No custom node and no pip step: TextGenerateV2 is built into ComfyUI.
        let steps = prompt_tools_steps(vec![file("qwen3.5_4b_bf16.safetensors", "ef")]);
        assert_eq!(kinds(&steps), [DownloadStepKind::Http]);
    }

    /// One spec for every kind of row.
    fn every_row() -> [DownloadSpec; 10] {
        [
            DownloadSpec::Blueprint {
                id: "official@krea2".into(),
            },
            DownloadSpec::Lora {
                id: "l1".into(),
                arch: RecipeArch::ZImage,
            },
            upscale("4x-ultrasharp"),
            upscale("usdu"),
            upscale("supir"),
            DownloadSpec::ControlModel {
                id: "sd15-canny".into(),
            },
            DownloadSpec::CustomNode {
                id: "ipadapter".into(),
            },
            prompt_tools("qwen3.5-9b"),
            prompt_tools("qwen3-vl-8b-old"),
            DownloadSpec::Runtime {
                engine: "comfyui".into(),
            },
        ]
    }

    #[test]
    fn every_row_reports_every_end_but_a_pause_under_its_spec() {
        for spec in every_row() {
            let row = row(&spec).unwrap();
            let progress = |end: &JobEnd| end_progress(row.spec(), end, || "Flux Dev".into());
            let stage_and_line = |end: &JobEnd| {
                let p = progress(end).expect("an end is reported");
                assert_eq!(p.spec, spec, "the event names the row it ended");
                (p.stage, p.message)
            };

            assert_eq!(
                stage_and_line(&JobEnd::Done),
                (InstallStage::Done, "Flux Dev".into())
            );
            assert_eq!(
                stage_and_line(&JobEnd::Failed("disk full".into())),
                (InstallStage::Error, "disk full".into())
            );
            // A cancel used to send nothing for Prompt Tools and the runtime, so their
            // cards never heard of it.
            assert_eq!(
                stage_and_line(&JobEnd::Cancelled),
                (InstallStage::Cancelled, "Cancelled".into()),
                "{spec:?}"
            );
            assert_eq!(progress(&JobEnd::Paused), None, "a pause is not an end");
        }
    }
}
