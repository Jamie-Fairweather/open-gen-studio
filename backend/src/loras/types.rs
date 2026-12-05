//! LoRA pack types (Official helpers + user).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::blueprints::ModelLicense;
use crate::ipc::CatalogOrigin;

/// One architecture's file of a LoRA pack, as stored in its `manifest.json`.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoraVariant {
    pub arch: String,
    pub filename: String,
    #[serde(default = "default_loras_path")]
    pub path: String,
    #[serde(default)]
    pub url: String,
    /// SHA-256 the download must match; a file that doesn't is deleted. Official packs pin
    /// one for every URL (`bun scripts/pin-hashes.mjs`).
    #[serde(default)]
    pub sha256: Option<String>,
    /// Trigger words for this variant's file only. When set they replace the pack's
    /// `triggerWords` for this arch (each arch's LoRA is often trained on its own word).
    #[serde(default)]
    pub trigger_words: Vec<String>,
    /// Official only: this file's license (each variant is its own file, often built on a
    /// base model with its own license). Not part of the LoRA Creator (left out of its IPC
    /// type), never saved into a Mine pack, and ignored when a Mine pack has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(skip)]
    pub license: Option<ModelLicense>,
}

pub(crate) fn default_loras_path() -> String {
    "loras".into()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct LoraManifestFile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub trigger_words: Vec<String>,
    #[serde(default = "default_strength")]
    pub default_strength: f64,
    #[serde(default = "default_strength_min")]
    pub strength_min: f64,
    #[serde(default = "default_strength_max")]
    pub strength_max: f64,
    #[serde(default)]
    pub variants: Vec<LoraVariant>,
    /// Official only: the Official Blueprint ids this helper LoRA powers. Official LoRA
    /// packs are helpers a Blueprint offers in its own LoRA panel (Qwen Image Edit's
    /// Lightning 4-step LoRA), never packs picked from the LoRA list, and they only run on
    /// the Blueprints named here. Ignored when a Mine pack has one.
    #[serde(default)]
    pub helper_for: Vec<String>,
}

impl LoraManifestFile {
    /// Errors when the strength range is empty (`strengthMin` above `strengthMax`), which
    /// would leave no strength the pack accepts.
    pub(crate) fn check_strengths(&self) -> Result<(), String> {
        check_strength_range(self.strength_min, self.strength_max)
    }

    /// `strength` kept inside the pack's `strengthMin..=strengthMax`. Call only after
    /// [`Self::check_strengths`] passed.
    pub(crate) fn clamp_strength(&self, strength: f64) -> f64 {
        strength.clamp(self.strength_min, self.strength_max)
    }
}

/// Errors unless `min..=max` is a usable strength range.
pub(crate) fn check_strength_range(min: f64, max: f64) -> Result<(), String> {
    // Also false for NaN, which `f64::clamp` would panic on.
    if min <= max {
        Ok(())
    } else {
        Err(format!(
            "strengthMin ({min}) must not be above strengthMax ({max})"
        ))
    }
}

pub(crate) fn default_strength() -> f64 {
    1.0
}
pub(crate) fn default_strength_min() -> f64 {
    0.0
}
pub(crate) fn default_strength_max() -> f64 {
    2.0
}

/// A LoRA pack variant as listed for the UI, with whether its file is installed.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoraVariantInfo {
    pub arch: String,
    pub filename: String,
    pub path: String,
    pub url: String,
    pub ready: bool,
    /// This variant's own trigger words, exactly as stored (so an edit saves them back
    /// unchanged). Empty means the pack's `triggerWords` apply to this arch.
    pub trigger_words: Vec<String>,
    /// This file's license, shown on a helper LoRA's row in its Blueprint's LoRA panel.
    /// Official packs only: always null for a Mine pack, even one whose manifest has a
    /// `license`.
    pub license: Option<ModelLicense>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LoraPack {
    /// Id the app uses for this pack: the folder id, or `official@<id>` for an Official
    /// pack whose id a Mine pack also uses (the Mine pack keeps the plain id).
    pub id: String,
    pub name: String,
    pub description: String,
    /// Official or Mine.
    pub source: CatalogOrigin,
    pub trigger_words: Vec<String>,
    pub default_strength: f64,
    pub strength_min: f64,
    pub strength_max: f64,
    pub arches: Vec<String>,
    pub variants: Vec<LoraVariantInfo>,
    /// Count of variants whose file is on disk.
    pub variants_ready: u32,
    pub variant_count: u32,
    /// Absolute path to pack `thumbnail.*` when present.
    #[serde(default)]
    pub thumbnail_path: Option<String>,
    /// Official Blueprint ids this helper LoRA is offered on (its manifest's `helperFor`).
    /// Official packs only: always empty for a Mine pack. The LoRA picker lists Mine packs
    /// only; a helper shows in the LoRA panel of the Blueprints named here.
    pub helper_for: Vec<String>,
}

/// A LoRA pack folder the library leaves out because its manifest can't be used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BrokenLoraPack {
    /// The pack's folder name (the id it would have).
    pub folder: String,
    /// Official or Mine.
    pub source: CatalogOrigin,
    /// What is wrong with it, e.g. invalid JSON or an id that doesn't match the folder.
    pub reason: String,
}

#[derive(Debug, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SaveUserLoraArgs {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub trigger_words: Vec<String>,
    #[serde(default = "default_strength")]
    pub default_strength: f64,
    #[serde(default = "default_strength_min")]
    pub strength_min: f64,
    #[serde(default = "default_strength_max")]
    pub strength_max: f64,
    pub variants: Vec<LoraVariant>,
    /// True when saving a new pack: the save is refused if the id is already used
    /// (ignoring case) instead of overwriting that pack. False when editing.
    pub create_new: bool,
}
