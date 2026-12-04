//! Shared types for Prompt Tools: formats, targets, the run requests and the model list.

use super::models::PromptToolsModelId;
use crate::recipe::RecipeArch;
use serde::{Deserialize, Serialize};
use specta::Type;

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

/// One Prompt Tools model as the screens show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptToolsModelInfo {
    /// Which model.
    pub id: PromptToolsModelId,
    /// What it is called (`Qwen3.5 9B`).
    pub name: String,
    /// Size of its download in bytes.
    pub download_bytes: u64,
    /// Roughly how much GPU memory it needs to run well, in GB.
    pub vram_gb: u32,
    /// Its file is installed.
    pub ready: bool,
    /// It is the model that suits this PC's GPU.
    pub recommended: bool,
}

/// The Prompt Tools models, which one suits this PC, and which one runs use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PromptToolsModels {
    /// Every model, largest first.
    pub models: Vec<PromptToolsModelInfo>,
    /// The model for this PC's GPU: the 9B from 12 GB of VRAM, else the 4B (also when the
    /// GPU's memory couldn't be read).
    pub recommended: PromptToolsModelId,
    /// The installed model a run uses when it names none (the saved choice, else the
    /// recommended one, else whichever is installed); null when none is installed.
    pub active: Option<PromptToolsModelId>,
    /// The GPU memory the recommendation went by, in bytes; null when it couldn't be read.
    pub vram_bytes: Option<u64>,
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

/// What one Prompt Tools run gives back. The `result` is saved with the job for History;
/// the `reasoning` goes to the tools screen once, on the job's "done" event, and is never
/// saved.
#[derive(Debug, Clone)]
pub struct PromptToolsOutput {
    /// The prompt and what it was written for.
    pub result: PromptToolsResult,
    /// The model's reasoning when Think first was on and it wrote some; `None` otherwise.
    pub reasoning: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunImageToPromptArgs {
    pub image_path: String,
    pub format: String,
    pub target: String,
    pub arch: Option<String>,
    /// The model to run; null for the active one ([`PromptToolsModels::active`]). The
    /// queued job always names the model it runs.
    #[serde(default)]
    pub model: Option<PromptToolsModelId>,
    /// Let the model reason before it answers (slower). Off by default.
    #[serde(default)]
    pub thinking: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunPromptEnhanceArgs {
    pub prompt: String,
    pub target: String,
    pub arch: Option<String>,
    pub mode: Option<String>,
    /// The model to run; null for the active one ([`PromptToolsModels::active`]). The
    /// queued job always names the model it runs.
    #[serde(default)]
    pub model: Option<PromptToolsModelId>,
    /// Let the model reason before it answers (slower). Off by default.
    #[serde(default)]
    pub thinking: bool,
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
            model: None,
            thinking: false,
        })
        .unwrap();
        let enhance = serde_json::to_string(&RunPromptEnhanceArgs {
            prompt: "a fox".into(),
            target: "auto".into(),
            arch: Some("flux".into()),
            mode: None,
            model: Some(PromptToolsModelId::Qwen9B),
            thinking: true,
        })
        .unwrap();
        assert!(serde_json::from_str::<RunImageToPromptArgs>(&image).is_ok());
        assert!(serde_json::from_str::<RunPromptEnhanceArgs>(&image).is_err());
        assert!(serde_json::from_str::<RunPromptEnhanceArgs>(&enhance).is_ok());
        assert!(serde_json::from_str::<RunImageToPromptArgs>(&enhance).is_err());
    }

    #[test]
    fn a_job_queued_before_models_and_thinking_reads_back_with_neither() {
        // Jobs older builds queued have no `model` or `thinking`.
        let args: RunPromptEnhanceArgs =
            serde_json::from_str(r#"{"prompt":"a fox","target":"auto","arch":null,"mode":null}"#)
                .unwrap();
        assert_eq!(args.model, None);
        assert!(!args.thinking);
        let args: RunImageToPromptArgs = serde_json::from_str(
            r#"{"imagePath":"a.png","format":"json","target":"auto","arch":null,"model":"qwen3.5-9b","thinking":true}"#,
        )
        .unwrap();
        assert_eq!(args.model, Some(PromptToolsModelId::Qwen9B));
        assert!(args.thinking);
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
