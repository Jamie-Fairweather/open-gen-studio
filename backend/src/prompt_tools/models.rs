//! The Prompt Tools models: Qwen3.5 9B and 4B, each one file that ComfyUI's built-in
//! `CLIPLoader` loads from `models/text_encoders` for its `TextGenerateV2` node, which model
//! suits this PC's GPU, and which installed one a run uses.

use crate::catalog_license::{CatalogLicense, APACHE_2_0};
use crate::model_assets::{InstalledModels, KnownFile};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;

/// Hugging Face repo the Qwen3.5 files come from (Apache-2.0).
const QWEN35_HF_REPO: &str = "Comfy-Org/Qwen3.5";

/// Commit of [`QWEN35_HF_REPO`] the files are read from, so an upstream re-upload can't
/// change what the links serve. Every `sha256` below is for this commit
/// (`bun scripts/pin-hashes.mjs <url>` prints the commit link and hash of a `main` link).
const QWEN35_HF_REVISION: &str = "a3f61d217d07c6936174625ce5d06e6079e9393e";

/// The folder (under the models folder) `CLIPLoader` lists its `clip_name` choices from.
const TEXT_ENCODERS_DIR: &str = "text_encoders";

/// Bytes in a GiB, the unit GPU memory is sold in ("12 GB" cards report about 12 GiB).
const GIB: u64 = 1024 * 1024 * 1024;

/// Slack when comparing reported VRAM with a GB threshold: drivers report a little under
/// the size on the box (a 12 GB card can read 11.9 GiB). Matches `MEMORY_TOLERANCE` in
/// `frontend/lib/hardware-fit.ts`.
const VRAM_TOLERANCE: f64 = 0.05;

/// A Prompt Tools model. Its id is what the Catalog row, the saved active model and each
/// run request carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub enum PromptToolsModelId {
    /// Qwen3.5-9B (int8): the better captions and rewrites, for 12 GB cards and up.
    #[serde(rename = "qwen3.5-9b")]
    Qwen9B,
    /// Qwen3.5-4B (bf16): for 8 GB cards, or when the GPU's memory is unknown.
    #[serde(rename = "qwen3.5-4b")]
    Qwen4B,
}

/// Provider ids older builds used for the Qwen3-VL install (each tool's own id, the model
/// id, and ids before that). They still name a Prompt Tools row: [`PromptToolsModelId::Qwen4B`].
const LEGACY_PROVIDER_IDS: [&str; 5] = [
    "qwenvl",
    "qwen3-vl-8b",
    "enhancer",
    "instruct-gguf",
    "joycaption",
];

impl PromptToolsModelId {
    /// Every model, largest first (the order the screens list them in).
    pub const ALL: [Self; 2] = [Self::Qwen9B, Self::Qwen4B];

    /// The id as the Catalog and the screens spell it (`qwen3.5-9b`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Qwen9B => "qwen3.5-9b",
            Self::Qwen4B => "qwen3.5-4b",
        }
    }

    /// The model a stored id names, or `None` for any other text.
    pub(crate) fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.as_str() == id)
    }

    /// The model a Prompt Tools provider id names: a model id, or an id older builds used
    /// for the Qwen3-VL install, which now asks for the 4B (it runs on every card the old
    /// model did). `None` for an id that names no model.
    pub(crate) fn from_provider(provider: &str) -> Option<Self> {
        Self::parse(provider).or_else(|| {
            LEGACY_PROVIDER_IDS
                .contains(&provider)
                .then_some(Self::Qwen4B)
        })
    }

    /// What the screens call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Qwen9B => "Qwen3.5 9B",
            Self::Qwen4B => "Qwen3.5 4B",
        }
    }

    /// The file in `Comfy-Org/Qwen3.5/text_encoders`. The 9B is the int8 file, the one 9B
    /// quantization our pinned ComfyUI loads (the w4a8 file needs a newer one). The 4B is
    /// only published in bf16; on an 8 GB card ComfyUI keeps the part that doesn't fit in
    /// system RAM.
    fn filename(self) -> &'static str {
        match self {
            Self::Qwen9B => "qwen3.5_9b_int8_convrot.safetensors",
            Self::Qwen4B => "qwen3.5_4b_bf16.safetensors",
        }
    }

    /// SHA-256 the download must match, for [`QWEN35_HF_REVISION`].
    pub(crate) fn sha256(self) -> &'static str {
        match self {
            Self::Qwen9B => "32e3787472f708fa5f83624acbf5ef23f7fc89c439e05065ea57cfe5a97f025a",
            Self::Qwen4B => "9fb3ae42003750fe2d16350259a3ec07761d6d13a8e2b244a6e22fa9d8050841",
        }
    }

    /// Size of the download in bytes.
    pub fn download_bytes(self) -> u64 {
        match self {
            Self::Qwen9B => 9_748_121_532,
            Self::Qwen4B => 9_319_828_320,
        }
    }

    /// Roughly how much GPU memory it needs to run well, in GB. Also the smallest card
    /// [`recommended_model`] picks it for.
    pub fn vram_gb(self) -> u32 {
        match self {
            Self::Qwen9B => 12,
            Self::Qwen4B => 8,
        }
    }

    /// Where its file goes under the models folder; also `CLIPLoader`'s `clip_name` is the
    /// file name alone.
    pub(crate) fn rel_path(self) -> PathBuf {
        [TEXT_ENCODERS_DIR, self.filename()].iter().collect()
    }

    /// The `clip_name` a `CLIPLoader` loads it by.
    pub(crate) fn clip_name(self) -> &'static str {
        self.filename()
    }

    /// Download link, at the pinned commit its hash was taken from.
    pub(crate) fn url(self) -> String {
        format!(
            "https://huggingface.co/{QWEN35_HF_REPO}/resolve/{QWEN35_HF_REVISION}/{TEXT_ENCODERS_DIR}/{}",
            self.filename()
        )
    }

    /// Its license: Apache-2.0 on Qwen's own card (Comfy-Org's copy keeps it), linked to the
    /// LICENSE file in Qwen's repo at the commit it was read from.
    pub(crate) fn license(self) -> CatalogLicense {
        CatalogLicense {
            url: match self {
                Self::Qwen9B => "https://huggingface.co/Qwen/Qwen3.5-9B/blob/c202236235762e1c871ad0ccb60c8ee5ba337b9a/LICENSE",
                Self::Qwen4B => "https://huggingface.co/Qwen/Qwen3.5-4B/blob/851bf6e806efd8d0a36b00ddf55e13ccb7b8cd0a/LICENSE",
            },
            ..APACHE_2_0
        }
    }

    /// Its one file, as the install ledger and uninstall know it.
    pub(crate) fn known_file(self) -> KnownFile {
        KnownFile {
            rel: self.rel_path(),
            url: self.url(),
        }
    }

    /// True when its file is installed ([`InstalledModels::file_ready`]).
    pub(crate) fn ready(self, installed: &InstalledModels) -> bool {
        installed.file_ready(&self.rel_path(), &self.url())
    }
}

/// The model that suits a GPU with `vram_bytes` of memory: the 9B from 12 GB, the 4B below
/// that or when the memory is unknown.
pub fn recommended_model(vram_bytes: Option<u64>) -> PromptToolsModelId {
    let big = PromptToolsModelId::Qwen9B;
    let needed = f64::from(big.vram_gb()) * GIB as f64 * (1.0 - VRAM_TOLERANCE);
    match vram_bytes {
        Some(bytes) if bytes as f64 >= needed => big,
        _ => PromptToolsModelId::Qwen4B,
    }
}

/// The model a run uses when it doesn't name one: the `saved` choice while it is installed,
/// else the `recommended` one when installed, else whichever is installed. `None` when no
/// model is installed.
pub(crate) fn active_model(
    saved: Option<PromptToolsModelId>,
    recommended: PromptToolsModelId,
    installed: &[PromptToolsModelId],
) -> Option<PromptToolsModelId> {
    [saved, Some(recommended)]
        .into_iter()
        .flatten()
        .find(|m| installed.contains(m))
        .or_else(|| installed.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use PromptToolsModelId::{Qwen4B, Qwen9B};

    const GB: u64 = GIB;

    #[test]
    fn the_9b_is_recommended_from_12_gb_and_the_4b_below_or_when_unknown() {
        let cases = [
            (None, Qwen4B),
            (Some(0), Qwen4B),
            (Some(6 * GB), Qwen4B),
            (Some(8 * GB), Qwen4B),
            (Some(11 * GB), Qwen4B),
            // A 12 GB card reports a little under 12 GiB.
            (Some(12_282 * 1024 * 1024), Qwen9B),
            (Some(12 * GB), Qwen9B),
            (Some(16 * GB), Qwen9B),
            (Some(24 * GB), Qwen9B),
        ];
        for (vram, want) in cases {
            assert_eq!(recommended_model(vram), want, "{vram:?}");
        }
    }

    #[test]
    fn the_active_model_is_the_saved_then_the_recommended_then_any_installed_one() {
        // The saved choice wins while it is installed.
        assert_eq!(
            active_model(Some(Qwen4B), Qwen9B, &[Qwen9B, Qwen4B]),
            Some(Qwen4B)
        );
        // Saved but uninstalled since: the recommended one.
        assert_eq!(active_model(Some(Qwen4B), Qwen9B, &[Qwen9B]), Some(Qwen9B));
        // Nothing saved: the recommended one when installed, else what is installed.
        assert_eq!(active_model(None, Qwen9B, &[Qwen9B, Qwen4B]), Some(Qwen9B));
        assert_eq!(active_model(None, Qwen9B, &[Qwen4B]), Some(Qwen4B));
        assert_eq!(active_model(Some(Qwen9B), Qwen9B, &[]), None);
    }

    #[test]
    fn ids_round_trip_and_old_provider_ids_ask_for_the_4b() {
        for model in PromptToolsModelId::ALL {
            assert_eq!(PromptToolsModelId::parse(model.as_str()), Some(model));
            assert_eq!(
                PromptToolsModelId::from_provider(model.as_str()),
                Some(model)
            );
            assert_eq!(
                serde_json::to_value(model).unwrap(),
                serde_json::json!(model.as_str())
            );
        }
        for old in LEGACY_PROVIDER_IDS {
            assert_eq!(
                PromptToolsModelId::from_provider(old),
                Some(Qwen4B),
                "{old}"
            );
            assert_eq!(PromptToolsModelId::parse(old), None, "{old}");
        }
        assert_eq!(PromptToolsModelId::from_provider("llava"), None);
    }

    #[test]
    fn each_file_is_pinned_to_a_commit_and_a_sha256_in_text_encoders() {
        for model in PromptToolsModelId::ALL {
            let url = model.url();
            assert!(crate::providers::hf_link_names_commit(&url), "{url}");
            assert!(
                url.ends_with(&format!(
                    "/resolve/{QWEN35_HF_REVISION}/text_encoders/{}",
                    model.clip_name()
                )),
                "{url}"
            );
            assert!(crate::download::is_sha256_hex(model.sha256()), "{model:?}");
            let key = crate::db::asset_key(model.rel_path().to_str().unwrap()).unwrap();
            assert_eq!(key, format!("text_encoders/{}", model.clip_name()));
            assert!(model.download_bytes() > 0);
        }
        // The two rows are two files: installed side by side, removed one at a time.
        assert_ne!(Qwen9B.rel_path(), Qwen4B.rel_path());
    }

    #[test]
    fn each_model_states_its_apache_license_on_qwens_own_card() {
        for model in PromptToolsModelId::ALL {
            let license = model.license().to_license();
            crate::catalog_license::check_license(&license).unwrap();
            assert_eq!(license.name, "Apache-2.0");
            assert_eq!(
                license.commercial_use,
                crate::blueprints::CommercialUse::Yes
            );
            let repo = match model {
                Qwen9B => "Qwen/Qwen3.5-9B",
                Qwen4B => "Qwen/Qwen3.5-4B",
            };
            assert!(
                license
                    .url
                    .starts_with(&format!("https://huggingface.co/{repo}/blob/")),
                "{}",
                license.url
            );
            assert!(license.url.ends_with("/LICENSE"), "{}", license.url);
        }
    }

    #[test]
    fn a_model_is_ready_only_once_its_download_is_recorded() {
        let root = crate::user_packs::tests::temp_root("qwen35-ledger");
        let dest = root.join(Qwen4B.rel_path());
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(&dest, b"weights").unwrap();
        assert!(!Qwen4B.ready(&InstalledModels::empty(&root)));
        let row = crate::db::ModelAsset {
            rel_path: crate::db::asset_key(Qwen4B.rel_path().to_str().unwrap()).unwrap(),
            url: Qwen4B.url(),
            size: 7,
            sha256: None,
            completed_at: 0,
        };
        let installed = InstalledModels::new(root.clone(), [row]);
        assert!(Qwen4B.ready(&installed));
        assert!(!Qwen9B.ready(&installed), "the other model is its own row");
        let _ = std::fs::remove_dir_all(&root);
    }
}
