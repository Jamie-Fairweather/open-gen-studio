use crate::media::MediaCategory;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ipc::CatalogOrigin;
use crate::recipe::SizeCaps;

/// What an Uninstall or Delete did with the pack's model files.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UninstallSummary {
    /// Weight files deleted from the shared models library, plus a custom node folder an
    /// upscaler or Prompt Tools no longer needs.
    pub removed: u32,
    /// Weight files left on disk because another pack (installed, or still downloading)
    /// needs them.
    pub kept: u32,
    /// Weight files left on disk because the app did not download them: placed by hand,
    /// changed since, or reachable only through a link that leads outside the library.
    pub skipped: u32,
    /// Files (path under the models folder, or `custom_nodes/<folder>` for a custom node)
    /// that should have been deleted but could not be, usually because another program has
    /// them open. They are still installed.
    pub failed: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Blueprint {
    /// Id the app uses for this pack: the folder id, or `official@<id>` for an Official
    /// pack whose id a Mine pack also uses (both are listed).
    pub id: String,
    pub name: String,
    /// The media it makes, so the studio tab of that kind lists it.
    pub category: MediaCategory,
    pub description: String,
    /// Recipe architecture id (e.g. `flux`, `pony`).
    pub arch: String,
    /// The manifest's `flowType` (`txt2img`, `edit`, ...; empty when it names none). On an
    /// arch that edits only with a model trained to (`ArchProfile::edit_needs_edit_flow`),
    /// it says whether this Blueprint can edit a picture, so the Studio can offer it.
    #[serde(default)]
    pub flow_type: String,
    pub runtime: String,
    /// Official or Mine.
    pub source: CatalogOrigin,
    pub minimum_vram_gb: Option<u32>,
    pub model_count: u32,
    pub models_ready: u32,
    /// Sum of remote Content-Lengths when probes succeed.
    pub total_size_bytes: Option<u64>,
    /// Bytes already on disk for this blueprint's models.
    pub local_size_bytes: u64,
    pub dir: String,
    /// Absolute path to `thumbnail.png` / `.jpg` / `.webp` when present.
    pub thumbnail_path: Option<String>,
    /// True if any model URL is a gated Hugging Face repo, or (Official only) any model's
    /// license must be accepted on Hugging Face: a token is required.
    #[serde(default)]
    pub requires_hf_token: bool,
    /// True if any model URL is from CivitAI (API key required).
    #[serde(default)]
    pub requires_civitai_token: bool,
    /// The model's license. Official Blueprints only: a Mine Blueprint never has one.
    #[serde(default)]
    pub license: Option<ModelLicense>,
}

/// Whether a license lets people use the model commercially, in one word for the badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CommercialUse {
    /// Commercial use is allowed (Apache-2.0, MIT, OpenRAIL and the like).
    Yes,
    /// Non-commercial use only.
    No,
    /// Free for commercial use only under a yearly revenue cap.
    RevenueCap,
    /// The license's wording leaves it unclear.
    Unclear,
}

/// A model's license, as an Official manifest states it (`"license"`). Not part of the
/// Blueprint Creator: a Blueprint the user adds never carries one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelLicense {
    /// License name, e.g. `Apache-2.0`.
    pub name: String,
    /// Where to read the license (https).
    pub url: String,
    /// The commercial terms in one word.
    pub commercial_use: CommercialUse,
    /// The commercial terms in one plain line, e.g. "Free commercial use under US$1M
    /// revenue a year".
    pub terms: String,
}

/// Official manifest config on a model file whose license must be accepted on Hugging
/// Face before it is downloaded (`"acceptance"`). It replaces `"gated": true` there.
///
/// The user accepts on `hf_page`; acceptance is checked with their token by asking for
/// `check_file` at `check_revision` in `check_repo` (see [`LicenseAcceptance::check_url`]).
/// When the file comes from the maker's own gated repo, `check_repo` is that repo. When it
/// comes from a mirror (Krea 2 on `Comfy-Org/Krea-2`), it is the maker's repo, so the
/// license is still accepted there before the mirror is downloaded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LicenseAcceptance {
    /// The Hugging Face page the user accepts the license on.
    pub hf_page: String,
    /// The gated repo acceptance is checked in, e.g. `krea/Krea-2-Turbo`.
    pub check_repo: String,
    /// Full commit id of `check_repo` the check asks at.
    pub check_revision: String,
    /// A small gated file in `check_repo` (e.g. `model_index.json`).
    pub check_file: String,
}

impl LicenseAcceptance {
    /// The file link the acceptance check asks for: 200 means accepted, 401/403 not.
    pub fn check_url(&self) -> String {
        format!(
            "https://huggingface.co/{}/resolve/{}/{}",
            self.check_repo.trim(),
            self.check_revision.trim(),
            self.check_file.trim()
        )
    }

    /// What the screens need to send the user to accept, and to check it.
    pub fn gate(&self) -> AcceptanceGate {
        AcceptanceGate {
            repo: self.check_repo.trim().to_string(),
            page_url: self.hf_page.trim().to_string(),
            check_url: self.check_url(),
        }
    }
}

/// A model file's Hugging Face license gate, as the install dialogs use it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AcceptanceGate {
    /// The gated repo the license is accepted for, e.g. `krea/Krea-2-Turbo`.
    pub repo: String,
    /// The page the user accepts the license on.
    pub page_url: String,
    /// The file asked for (with the user's token) to check acceptance.
    pub check_url: String,
}

/// Where the background remote size check is (`blueprints://probe`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ProbeStage {
    /// The check started.
    Start,
    /// The check finished; `blueprints://sizes` carried the new list just before.
    Done,
    /// The check failed; `message` says why.
    Error,
}

/// `blueprints://probe` payload: the background remote size check started or ended.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "blueprints://probe")]
#[serde(rename_all = "camelCase")]
pub struct BlueprintProbe {
    /// Where the check is.
    pub stage: ProbeStage,
    /// Status line.
    pub message: String,
}

/// `blueprints://sizes` payload: the Blueprint list after a remote size check.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
#[tauri_specta(event_name = "blueprints://sizes")]
pub struct BlueprintSizes(pub Vec<Blueprint>);

/// One Studio control for a Blueprint setting. Number controls carry the range the UI
/// enforces and `recipe::compile` checks, so the two never disagree.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintControl {
    pub id: String,
    /// `textarea`, `number`, or `sampler` / `scheduler`: a ComfyUI sampler or scheduler
    /// name, picked from the list the Studio keeps (`comfy-samplers.ts`).
    #[serde(rename = "type")]
    pub control_type: String,
    pub node_id: String,
    pub input: String,
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_group")]
    pub group: String,
    #[serde(default)]
    #[specta(type = specta_typescript::Any)]
    pub default: Option<serde_json::Value>,
    /// Smallest value a number control takes; `None` for text controls.
    #[serde(default)]
    pub min: Option<f64>,
    /// Largest value a number control takes; `None` for text controls.
    #[serde(default)]
    pub max: Option<f64>,
    /// Slider and stepper increment of a number control; `None` for text controls.
    #[serde(default)]
    pub step: Option<f64>,
    /// Whether a number control takes whole numbers only (seed, steps, size).
    #[serde(default)]
    pub integer: bool,
}

fn default_group() -> String {
    "default".into()
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintModelInfo {
    pub filename: String,
    pub path: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    /// True when the file needs a Hugging Face token: it comes from a gated repo, or its
    /// license must be accepted first (`acceptance`).
    #[serde(default)]
    pub gated: bool,
    #[serde(default)]
    pub role: String,
    /// True when the file is already usable in the shared models library.
    pub ready: bool,
    /// Official only: the license to accept on Hugging Face before this file downloads.
    #[serde(default)]
    pub acceptance: Option<AcceptanceGate>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintDetail {
    /// The id this detail was asked for: the same id the list gives the pack.
    pub id: String,
    pub name: String,
    /// The media it makes.
    pub category: MediaCategory,
    pub description: String,
    pub runtime: String,
    pub minimum_vram_gb: Option<u32>,
    pub model_count: u32,
    pub models_ready: u32,
    pub controls: Vec<BlueprintControl>,
    #[serde(default)]
    pub flow_type: String,
    #[serde(default)]
    pub arch: String,
    #[serde(default)]
    pub capabilities: RecipeCapabilities,
    /// Official or Mine.
    pub source: CatalogOrigin,
    #[serde(default)]
    pub sampler: String,
    #[serde(default)]
    pub scheduler: String,
    #[serde(default)]
    pub models: Vec<BlueprintModelInfo>,
    #[serde(default)]
    #[specta(type = specta_typescript::Any)]
    pub defaults: serde_json::Map<String, serde_json::Value>,
    /// Absolute path to pack `thumbnail.*` when present.
    #[serde(default)]
    pub thumbnail_path: Option<String>,
    /// The model's license. Official Blueprints only: a Mine Blueprint never has one.
    #[serde(default)]
    pub license: Option<ModelLicense>,
    /// The largest new picture it makes well (#468): the manifest's `size`, filled from
    /// its arch. Image mode's size slider stops there.
    pub size_caps: SizeCaps,
}

/// What a recipe Blueprint can take beyond a prompt. Only flags the compilers read live here:
/// Refine (upscale) works on every arch, ControlNet works on every arch whose profile names a
/// ControlNet family (`recipe::ArchProfile::controlnet`), and older manifests' `controlnet` /
/// `upscale` flags are ignored when read and dropped when saved.
#[derive(Debug, Clone, Serialize, Deserialize, Default, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecipeCapabilities {
    /// Takes a text negative prompt (used when CFG > 1).
    #[serde(default)]
    pub negative: bool,
    /// Takes a LoRA stack.
    #[serde(default)]
    pub loras: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestFile {
    pub(crate) id: String,
    pub(crate) name: String,
    /// Free text on disk (hand edits may say `"Image"` or `"photo"`, or leave it out), read
    /// into the enum here: see [`MediaCategory::parse`].
    #[serde(default, deserialize_with = "MediaCategory::deserialize_lenient")]
    pub(crate) category: MediaCategory,
    #[serde(default)]
    pub(crate) description: String,
    pub(crate) runtime: String,
    pub(crate) minimum_vram_gb: Option<u32>,
    #[serde(default)]
    pub(crate) models: Vec<ModelEntry>,
    #[serde(default)]
    pub(crate) custom_nodes: Vec<CustomNodeDep>,
    #[serde(default)]
    pub(crate) flow_type: String,
    #[serde(default)]
    pub(crate) arch: String,
    #[serde(default)]
    pub(crate) sampler: String,
    #[serde(default)]
    pub(crate) scheduler: String,
    #[serde(default)]
    pub(crate) capabilities: RecipeCapabilities,
    #[serde(default)]
    pub(crate) defaults: serde_json::Map<String, serde_json::Value>,
    /// Official only (see [`ManifestFile::drop_official_only`]).
    #[serde(default)]
    pub(crate) license: Option<ModelLicense>,
    /// The largest new picture the Blueprint makes well (#468); read through
    /// `recipe::manifest_size_caps`, which fills what it leaves out from the arch. Any
    /// Blueprint may set it, Mine too, but the Creator has no field for it (a Creator save
    /// keeps a hand-added one). A value that isn't an object is ignored.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) size: Option<ManifestSize>,
}

/// A manifest's `size` (#468): `{ "maxMegapixels": 2.0, "maxSide": 2048, "step": 16 }`.
/// Every key is optional, and one of the wrong type reads as missing, so a bad value never
/// stops the Blueprint loading. Left out of the Creator's IPC types on purpose.
#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ManifestSize {
    /// The largest width × height, in millions of pixels.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) max_megapixels: Option<f64>,
    /// The longest width or height, at any shape.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) max_side: Option<i64>,
    /// The grid each side snaps to: 8, 16, 32 or 64.
    #[serde(default, deserialize_with = "lenient")]
    pub(crate) step: Option<i64>,
}

/// A value read as `T` when it is one, else `None`, never an error.
fn lenient<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: serde::de::DeserializeOwned,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).ok())
}

impl ManifestFile {
    /// Forget what only Official manifests may set: the license, and each model's
    /// acceptance gate and smaller alternatives. Called on every Blueprint the user adds, so one that copies these
    /// fields behaves exactly like one without them. `size` is not Official-only: a Mine
    /// Blueprint keeps its own.
    pub(crate) fn drop_official_only(&mut self) {
        self.license = None;
        for model in &mut self.models {
            model.acceptance = None;
            model.alternatives.clear();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelEntry {
    pub filename: String,
    pub path: String,
    /// Empty = local-only (no download).
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub sha256: Option<String>,
    /// Hugging Face gated repo - anonymous download returns 401. Official manifests use
    /// `acceptance` instead (see [`ModelEntry::is_gated`]).
    #[serde(default)]
    pub gated: bool,
    /// Recipe role: `unet` | `unet_uncond` | `vae` | `text_encoder` | `checkpoint` | …
    #[serde(default)]
    pub role: String,
    /// Official only: the license to accept on Hugging Face before this file downloads.
    /// Not part of the Blueprint Creator (left out of its IPC type), and dropped from every
    /// Blueprint the user adds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(skip)]
    pub acceptance: Option<LicenseAcceptance>,
    /// Official only: smaller copies of this file that some cards run well (int8, nvfp4).
    /// One file is picked per machine when the manifest is loaded (`choice::choose_files`);
    /// the others stay listed here so Uninstall still finds them. Not part of the Blueprint
    /// Creator (left out of its IPC type), and dropped from every Blueprint the user adds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[specta(skip)]
    pub alternatives: Vec<ModelAlternative>,
}

impl ModelEntry {
    /// True when downloading this file needs a Hugging Face token: the manifest marks it
    /// gated, or its license must be accepted first.
    pub fn is_gated(&self) -> bool {
        self.gated || self.acceptance.is_some()
    }

    /// True when the file's own link refuses an anonymous download: the manifest marks it
    /// gated, or its acceptance is checked in the repo it downloads from. A file from an
    /// open mirror whose license is accepted elsewhere (Krea 2) is not: its size can be
    /// read without a token.
    pub fn url_is_gated(&self) -> bool {
        self.gated
            || self.acceptance.as_ref().is_some_and(|a| {
                self.url
                    .trim()
                    .starts_with(&format!("https://huggingface.co/{}/", a.check_repo.trim()))
            })
    }

    /// This entry pointed at `alternative`'s file: same role, folder and license gate, no
    /// alternatives of its own.
    pub(crate) fn with_file(&self, alternative: &ModelAlternative) -> ModelEntry {
        ModelEntry {
            filename: alternative.filename.clone(),
            url: alternative.url.clone(),
            sha256: alternative.sha256.clone(),
            gated: self.gated,
            role: self.role.clone(),
            path: self.path.clone(),
            acceptance: self.acceptance.clone(),
            alternatives: Vec::new(),
        }
    }

    /// The entry's own file and then each alternative's, each as a plain entry: every file
    /// this model slot may have downloaded.
    pub(crate) fn every_file(&self) -> impl Iterator<Item = ModelEntry> + '_ {
        std::iter::once(ModelEntry {
            alternatives: Vec::new(),
            ..self.clone()
        })
        .chain(self.alternatives.iter().map(|alt| self.with_file(alt)))
    }
}

/// The hardware a model file needs to run well. Ordered: each tier also runs every file
/// the tiers before it run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FileNeeds {
    /// Any card ComfyUI runs on: the standard bf16 / fp8 files.
    #[default]
    Any,
    /// An NVIDIA RTX 20-series card or newer (compute capability 7.5+): int8 weights and
    /// the fp8 "mixed" text encoders. int8 doesn't run on the CPU and has open bugs on AMD.
    NvidiaRtx20,
    /// An NVIDIA RTX 50-series card (Blackwell): nvfp4 and fp4 "mixed" weights.
    NvidiaRtx50,
}

/// A smaller copy of a Blueprint model file that only some cards run well (Official
/// manifests only, `models[].alternatives`). It goes in the same folder under the same role
/// as the entry it belongs to, and must use its own filename: a file other Blueprints share
/// keeps its one source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelAlternative {
    /// File name in the entry's folder.
    pub filename: String,
    /// Download link (a Hugging Face link names a commit).
    pub url: String,
    /// SHA-256 of the file `url` serves.
    #[serde(default)]
    pub sha256: Option<String>,
    /// The cards this file is picked for.
    pub needs: FileNeeds,
}

/// A ComfyUI custom node an Official Blueprint needs: `repo` cloned into
/// `ComfyUI/custom_nodes/<name>` at exactly `commit`, never a branch tip.
///
/// A custom node is Python that ComfyUI runs at its next start, so only Official
/// Blueprints (shipped and reviewed with the app) may list them. A Blueprint the user adds
/// that lists any is refused at install (see `install::checked_custom_nodes`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomNodeDep {
    /// Folder name under `custom_nodes`: one plain name (no separators, `..` or `:`).
    pub name: String,
    /// https clone URL (`https://github.com/…/….git`). Empty only in an old-style entry
    /// (which had a `url` and no pin); such an entry is refused at install.
    #[serde(default)]
    pub repo: String,
    /// Full 40-digit commit SHA to check out.
    #[serde(default)]
    pub commit: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ModelFileEntry {
    pub relative_path: String,
    pub bytes: u64,
}
