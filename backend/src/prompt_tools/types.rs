//! Shared types and QwenVL model constants for Prompt Tools.

use crate::recipe::RecipeArch;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Shared Qwen3-VL-8B (HF transformers, 4-bit) for Image→Prompt + Prompt Enhancer.
/// GGUF/llama-cpp was tried first but hard-crashed Comfy on CUDA load (cu131 wheel vs cu130 torch).
pub const QWENVL_MODEL_ID: &str = "qwen3-vl-8b";
pub(crate) const QWENVL_MODEL_NAME: &str = "Qwen3-VL-8B-Instruct";
pub(crate) const QWENVL_HF_REPO: &str = "Qwen/Qwen3-VL-8B-Instruct";
/// Commit of [`QWENVL_HF_REPO`] the hub files are read from, so an upstream re-upload can't
/// change what the links serve. Every hash in [`QWENVL_HF_FILES`] is for this commit
/// (`bun scripts/pin-hashes.mjs <url>` prints the commit link and hash of a `main` link).
pub(crate) const QWENVL_HF_REVISION: &str = "0c351dd01ed87e9c1b53cbc748cba10e6187ff3b";
pub(crate) const QWENVL_QUANT: &str = "4-bit (VRAM-friendly)";

/// Every tool provider id that names the one QwenVL install: each tool's own id (`qwenvl`,
/// `enhancer`), the model id, and ids older builds used. All of them install and check the
/// same thing.
pub(crate) const QWENVL_PROVIDER_IDS: [&str; 5] = [
    "qwenvl",
    QWENVL_MODEL_ID,
    "enhancer",
    "instruct-gguf",
    "joycaption",
];

/// HF hub files for Qwen3-VL-8B-Instruct (skip README / .gitattributes), each with the
/// SHA-256 its download must match (`bun scripts/pin-hashes.mjs <url>`).
pub const QWENVL_HF_FILES: &[(&str, &str)] = &[
    (
        "chat_template.json",
        "5c72a170d2a4a1a3bc5adad2e689ae28138a9700e5b8c96c0266331e86c0acce",
    ),
    (
        "config.json",
        "5cd452860dc1e9c29dd71cc3cef7f39b338b7a40793f7a260655c2d3568f3661",
    ),
    (
        "generation_config.json",
        "8469742d1fce0de951c8909b26a2c0c0d8490837ce476efb114da9e0cefc4d44",
    ),
    (
        "merges.txt",
        "599bab54075088774b1733fde865d5bd747cbcc7a547c5bc12610e874e26f5e3",
    ),
    (
        "model-00001-of-00004.safetensors",
        "d5d0aef0eb170fc7453a296c43c0849a56f510555d3588e4fd662bb35490aefa",
    ),
    (
        "model-00002-of-00004.safetensors",
        "8be88fb5501e4d5719a6d4cc212e6a13480330e74f3e8c77daa1a68f199106b5",
    ),
    (
        "model-00003-of-00004.safetensors",
        "83de00eafe6e0d57ccd009dbcf71c9974d74df2f016c27afb7e95aafd16b2192",
    ),
    (
        "model-00004-of-00004.safetensors",
        "0a88b98e9f96270973f567e6a2c103ede6ccdf915ca3075e21c755604d0377a5",
    ),
    (
        "model.safetensors.index.json",
        "520b2e05079402e9468a8701d03d1154d14b2599593afb6effa7fb60c1bff070",
    ),
    (
        "preprocessor_config.json",
        "27225450ac9c6529872ee1924fcb0962ff5634834f817040f444118116f4e516",
    ),
    (
        "tokenizer.json",
        "a5d85b6dcc535e6b93115a9ef287e6132fdbf30270da6218194ba742261173c7",
    ),
    (
        "tokenizer_config.json",
        "c2da771801886ad9ae98181793ffd3dfb7f1af30f6f7c6a4e15d7dbba52e2399",
    ),
    (
        "video_preprocessor_config.json",
        "7768af27c1fafa9cc9011c1dc20067e03f8915e03b63504550e11d5066986d13",
    ),
    (
        "vocab.json",
        "ca10d7e9fb3ed18575dd1e277a2579c16d108e32f27439684afa0e10b1440910",
    ),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PromptFormat {
    General,
    Structured,
    #[serde(rename = "graphicDesign")]
    GraphicDesign,
    Json,
}

impl PromptFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            PromptFormat::General => "general",
            PromptFormat::Structured => "structured",
            PromptFormat::GraphicDesign => "graphicDesign",
            PromptFormat::Json => "json",
        }
    }

    pub(crate) fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "general" => Ok(Self::General),
            "structured" => Ok(Self::Structured),
            "graphicDesign" | "graphic_design" | "graphic-design" => Ok(Self::GraphicDesign),
            "json" => Ok(Self::Json),
            other => Err(format!("unknown prompt format: {other}")),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum PromptTarget {
    Auto,
    Flux,
    StableDiffusion,
    Ideogram,
    #[serde(rename = "zImageKrea")]
    ZImageKrea,
    #[serde(rename = "qwenImage")]
    QwenImage,
}

impl PromptTarget {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Flux => "flux",
            Self::StableDiffusion => "stableDiffusion",
            Self::Ideogram => "ideogram",
            Self::ZImageKrea => "zImageKrea",
            Self::QwenImage => "qwenImage",
        }
    }

    pub(crate) fn from_str(s: &str) -> Result<Self, String> {
        match s {
            "auto" => Ok(Self::Auto),
            "flux" => Ok(Self::Flux),
            "stableDiffusion" | "sd" | "sdxl" | "sd15" | "pony" | "illustrious" => {
                Ok(Self::StableDiffusion)
            }
            "ideogram" => Ok(Self::Ideogram),
            "zImageKrea" | "z-image" | "krea" | "krea2" => Ok(Self::ZImageKrea),
            "qwenImage" | "qwen-image" | "qwen" => Ok(Self::QwenImage),
            other => Err(format!("unknown prompt target: {other}")),
        }
    }

    pub(crate) fn resolve(self, arch: Option<&str>) -> Self {
        if self != PromptTarget::Auto {
            return self;
        }
        let s = arch.unwrap_or("").to_ascii_lowercase();
        match RecipeArch::parse(&s) {
            Some(arch) => crate::recipe::arch_profile(arch).prompt_target,
            None => match s.as_str() {
                "sd" => PromptTarget::StableDiffusion,
                "ideogram" => PromptTarget::Ideogram,
                "krea" => PromptTarget::ZImageKrea,
                "qwen" | "qwen-image" => PromptTarget::QwenImage,
                _ => PromptTarget::Flux,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Provider {
    QwenVl,
}

impl Provider {
    pub(crate) fn pin_id(self) -> &'static str {
        "qwenvl"
    }

    pub(crate) fn id(self) -> &'static str {
        "qwenvl"
    }
}

pub(crate) fn provider_for_format(_format: PromptFormat) -> Provider {
    Provider::QwenVl
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptToolsWeightInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub ready: bool,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptToolsResult {
    pub prompt: String,
    pub negative: Option<String>,
    pub provider: String,
    pub format: String,
    pub target: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunImageToPromptArgs {
    pub image_path: String,
    pub format: String,
    pub target: String,
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunPromptEnhanceArgs {
    pub prompt: String,
    pub target: String,
    pub arch: Option<String>,
    pub mode: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tool_job_reads_back_as_its_own_tool() {
        // The job runner tells the two tools apart by which args a job's params parse as.
        let image = serde_json::to_string(&RunImageToPromptArgs {
            image_path: "C:/uploads/a.png".into(),
            format: "general".into(),
            target: "auto".into(),
            arch: None,
        })
        .unwrap();
        let enhance = serde_json::to_string(&RunPromptEnhanceArgs {
            prompt: "a fox".into(),
            target: "auto".into(),
            arch: Some("flux".into()),
            mode: None,
        })
        .unwrap();
        assert!(serde_json::from_str::<RunImageToPromptArgs>(&image).is_ok());
        assert!(serde_json::from_str::<RunPromptEnhanceArgs>(&image).is_err());
        assert!(serde_json::from_str::<RunPromptEnhanceArgs>(&enhance).is_ok());
        assert!(serde_json::from_str::<RunImageToPromptArgs>(&enhance).is_err());
    }

    #[test]
    fn auto_picks_the_target_from_the_arch() {
        let cases = [
            ("flux", PromptTarget::Flux),
            ("flux2", PromptTarget::Flux),
            ("chroma", PromptTarget::Flux),
            ("sdxl", PromptTarget::StableDiffusion),
            ("sd15", PromptTarget::StableDiffusion),
            ("pony", PromptTarget::StableDiffusion),
            ("illustrious", PromptTarget::StableDiffusion),
            ("sd3.5", PromptTarget::StableDiffusion),
            ("ideogram4", PromptTarget::Ideogram),
            ("qwen-image", PromptTarget::QwenImage),
            ("z-image", PromptTarget::ZImageKrea),
            ("krea2", PromptTarget::ZImageKrea),
            // Loose aliases.
            ("sd", PromptTarget::StableDiffusion),
            ("ideogram", PromptTarget::Ideogram),
            ("krea", PromptTarget::ZImageKrea),
            ("qwen", PromptTarget::QwenImage),
            ("SDXL", PromptTarget::StableDiffusion),
        ];
        for (arch, want) in cases {
            assert_eq!(PromptTarget::Auto.resolve(Some(arch)), want, "{arch}");
        }
        // No arch, or one it doesn't know: Flux-style prose.
        assert_eq!(PromptTarget::Auto.resolve(None), PromptTarget::Flux);
        assert_eq!(
            PromptTarget::Auto.resolve(Some("mystery")),
            PromptTarget::Flux
        );
    }

    #[test]
    fn a_chosen_target_is_kept() {
        assert_eq!(
            PromptTarget::Ideogram.resolve(Some("sdxl")),
            PromptTarget::Ideogram
        );
    }
}
