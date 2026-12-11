//! Shared types for Prompt Tools: formats, targets, the run requests and the model list.

use super::models::PromptToolsModelId;
use crate::blueprints::ModelLicense;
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
    /// Its license, as the install screen shows it.
    pub license: ModelLicense,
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

/// Most images one Image to Prompt run reads. `TextGenerateV2` takes up to 50, but each
/// picture adds its own tokens to the model's context (and memory), and more than a handful
/// rarely helps "the style they share" or "what's different".
pub const IMAGE_TO_PROMPT_MAX_IMAGES: usize = 6;

/// What Image to Prompt writes from several images. A run with one image ignores it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ImageSetMode {
    /// One prompt for the look the images share ("Common style").
    #[default]
    Common,
    /// One prompt per image, in order ("Describe each").
    Each,
    /// A list of what differs between them ("What's different").
    Difference,
}

/// What one Image to Prompt run reads: a single image (today's captioning), or a set of
/// `count` images and what to write from them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageInput {
    /// One image: a prompt that recreates it. The mode doesn't apply.
    One,
    /// Two or more images, read together in `mode`.
    Set {
        /// How many images, 2 or more.
        count: usize,
        /// What to write from them.
        mode: ImageSetMode,
    },
}

impl ImageInput {
    /// `count` images read in `mode` (ignored for one image).
    pub(crate) fn new(count: usize, mode: ImageSetMode) -> Self {
        if count <= 1 {
            Self::One
        } else {
            Self::Set { count, mode }
        }
    }

    /// How many images the run sends.
    pub(crate) fn count(self) -> usize {
        match self {
            Self::One => 1,
            Self::Set { count, .. } => count,
        }
    }

    /// The mode for a set; `None` for one image.
    pub(crate) fn mode(self) -> Option<ImageSetMode> {
        match self {
            Self::One => None,
            Self::Set { mode, .. } => Some(mode),
        }
    }
}

/// Refuse an image list Image to Prompt can't run on, in plain words: none, or more than
/// [`IMAGE_TO_PROMPT_MAX_IMAGES`].
///
/// # Errors
/// When `count` is 0 or over the cap.
pub(crate) fn check_image_count(count: usize) -> Result<(), String> {
    if count == 0 {
        return Err("Choose an image first.".into());
    }
    if count > IMAGE_TO_PROMPT_MAX_IMAGES {
        return Err(format!(
            "Image to Prompt takes up to {IMAGE_TO_PROMPT_MAX_IMAGES} images at once. Remove some and try again."
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RunImageToPromptArgs {
    /// The images to read, in order: one to [`IMAGE_TO_PROMPT_MAX_IMAGES`]. A job an older
    /// build queued names one `imagePath` instead ([`Self::parse`] reads it as a list of one).
    pub image_paths: Vec<String>,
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
    /// What to write when there are several images; ignored for one. Jobs older builds
    /// queued have none: [`ImageSetMode::Common`].
    #[serde(default)]
    pub mode: ImageSetMode,
}

impl RunImageToPromptArgs {
    /// Read a queued Image to Prompt job's params. A job an older build queued names one
    /// `imagePath`; it reads back as a list of one.
    ///
    /// # Errors
    /// When the params aren't an Image to Prompt job's.
    pub fn parse(params_json: &str) -> Result<Self, String> {
        let mut value: serde_json::Value =
            serde_json::from_str(params_json).map_err(|e| e.to_string())?;
        if let Some(params) = value.as_object_mut() {
            if !params.contains_key("imagePaths") {
                if let Some(one) = params.remove("imagePath") {
                    params.insert("imagePaths".into(), serde_json::Value::Array(vec![one]));
                }
            }
        }
        serde_json::from_value(value).map_err(|e| e.to_string())
    }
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
            image_paths: vec!["C:/uploads/a.png".into()],
            format: "general".into(),
            target: "auto".into(),
            arch: None,
            model: None,
            thinking: false,
            mode: ImageSetMode::Common,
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
        assert!(RunImageToPromptArgs::parse(&image).is_ok());
        assert!(serde_json::from_str::<RunPromptEnhanceArgs>(&image).is_err());
        assert!(serde_json::from_str::<RunPromptEnhanceArgs>(&enhance).is_ok());
        assert!(RunImageToPromptArgs::parse(&enhance).is_err());
        // An old single-image job is still an image job, never an enhance.
        let old = r#"{"imagePath":"a.png","format":"general","target":"auto","arch":null}"#;
        assert!(RunImageToPromptArgs::parse(old).is_ok());
        assert!(serde_json::from_str::<RunPromptEnhanceArgs>(old).is_err());
    }

    #[test]
    fn a_job_queued_before_models_and_thinking_reads_back_with_neither() {
        // Jobs older builds queued have no `model` or `thinking`.
        let args: RunPromptEnhanceArgs =
            serde_json::from_str(r#"{"prompt":"a fox","target":"auto","arch":null,"mode":null}"#)
                .unwrap();
        assert_eq!(args.model, None);
        assert!(!args.thinking);
        let args = RunImageToPromptArgs::parse(
            r#"{"imagePath":"a.png","format":"json","target":"auto","arch":null,"model":"qwen3.5-9b","thinking":true}"#,
        )
        .unwrap();
        assert_eq!(args.model, Some(PromptToolsModelId::Qwen9B));
        assert!(args.thinking);
        // One `imagePath` reads back as a list of one, run as "Common style".
        assert_eq!(args.image_paths, vec!["a.png".to_string()]);
        assert_eq!(args.mode, ImageSetMode::Common);
    }

    #[test]
    fn an_image_to_prompt_job_carries_its_image_list_and_mode() {
        let args = RunImageToPromptArgs {
            image_paths: vec!["C:/a.png".into(), "C:/b.png".into(), "C:/c.png".into()],
            format: "general".into(),
            target: "auto".into(),
            arch: None,
            model: Some(PromptToolsModelId::Qwen4B),
            thinking: false,
            mode: ImageSetMode::Difference,
        };
        let json: serde_json::Value = serde_json::to_value(&args).unwrap();
        assert_eq!(
            json["imagePaths"],
            serde_json::json!(["C:/a.png", "C:/b.png", "C:/c.png"])
        );
        assert_eq!(json["mode"], "difference");
        assert!(json.get("imagePath").is_none());
        let back = RunImageToPromptArgs::parse(&json.to_string()).unwrap();
        assert_eq!(back.image_paths, args.image_paths);
        assert_eq!(back.mode, ImageSetMode::Difference);
        // A list wins over a stray `imagePath`.
        let both = r#"{"imagePaths":["b.png"],"imagePath":"a.png","format":"general","target":"auto","arch":null}"#;
        assert_eq!(
            RunImageToPromptArgs::parse(both).unwrap().image_paths,
            vec!["b.png".to_string()]
        );
        assert!(RunImageToPromptArgs::parse("not json").is_err());
        for (mode, name) in [
            (ImageSetMode::Common, "common"),
            (ImageSetMode::Each, "each"),
            (ImageSetMode::Difference, "difference"),
        ] {
            assert_eq!(serde_json::to_value(mode).unwrap(), name);
        }
    }

    #[test]
    fn a_run_takes_one_to_the_cap_of_images() {
        assert_eq!(check_image_count(0), Err("Choose an image first.".into()));
        for count in 1..=IMAGE_TO_PROMPT_MAX_IMAGES {
            assert_eq!(check_image_count(count), Ok(()), "{count}");
        }
        let err = check_image_count(IMAGE_TO_PROMPT_MAX_IMAGES + 1).unwrap_err();
        assert!(err.contains("up to 6 images"), "{err}");
    }

    #[test]
    fn auto_picks_the_target_from_the_arch() {
        let cases = [
            ("flux", PromptTarget::Flux),
            ("flux2", PromptTarget::Flux),
            ("flux3", PromptTarget::Flux),
            ("chroma", PromptTarget::Flux),
            ("sdxl", PromptTarget::StableDiffusion),
            ("sd15", PromptTarget::StableDiffusion),
            ("pony", PromptTarget::StableDiffusion),
            ("illustrious", PromptTarget::StableDiffusion),
            ("sd3.5", PromptTarget::StableDiffusion),
            ("ideogram4", PromptTarget::Ideogram),
            ("ideogram4.6", PromptTarget::Ideogram),
            ("qwen-image", PromptTarget::QwenImage),
            ("qwen-image-2.1", PromptTarget::QwenImage),
            ("moss-image", PromptTarget::Flux),
            ("ernie-image", PromptTarget::Flux),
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
