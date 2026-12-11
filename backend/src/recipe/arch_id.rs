//! Closed set of recipe architecture ids (compiler + UI allowlist).
//! Exported to TypeScript via Specta / tauri-specta.

use serde::{Deserialize, Serialize};
use specta::Type;

/// Supported recipe graph families. Manifests still store `arch` as a string;
/// parse into this enum at compile / UI boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub enum RecipeArch {
    #[serde(rename = "z-image")]
    ZImage,
    #[serde(rename = "krea2")]
    Krea2,
    #[serde(rename = "flux")]
    Flux,
    #[serde(rename = "flux2")]
    Flux2,
    #[serde(rename = "flux3")]
    Flux3,
    #[serde(rename = "ideogram4")]
    Ideogram4,
    #[serde(rename = "ideogram4.6")]
    Ideogram46,
    #[serde(rename = "sdxl")]
    Sdxl,
    #[serde(rename = "sd15")]
    Sd15,
    #[serde(rename = "pony")]
    Pony,
    #[serde(rename = "qwen-image")]
    QwenImage,
    #[serde(rename = "illustrious")]
    Illustrious,
    #[serde(rename = "sd3.5")]
    Sd35,
    #[serde(rename = "chroma")]
    Chroma,
    #[serde(rename = "moss-image")]
    MossImage,
    #[serde(rename = "ernie-image")]
    ErnieImage,
    #[serde(rename = "qwen-image-2.1")]
    QwenImage21,
}

impl RecipeArch {
    pub const ALL: &[RecipeArch] = &[
        Self::ZImage,
        Self::Krea2,
        Self::Flux,
        Self::Flux2,
        Self::Flux3,
        Self::Ideogram4,
        Self::Ideogram46,
        Self::Sdxl,
        Self::Sd15,
        Self::Pony,
        Self::QwenImage,
        Self::Illustrious,
        Self::Sd35,
        Self::Chroma,
        Self::MossImage,
        Self::ErnieImage,
        Self::QwenImage21,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::ZImage => "z-image",
            Self::Krea2 => "krea2",
            Self::Flux => "flux",
            Self::Flux2 => "flux2",
            Self::Flux3 => "flux3",
            Self::Ideogram4 => "ideogram4",
            Self::Ideogram46 => "ideogram4.6",
            Self::Sdxl => "sdxl",
            Self::Sd15 => "sd15",
            Self::Pony => "pony",
            Self::QwenImage => "qwen-image",
            Self::Illustrious => "illustrious",
            Self::Sd35 => "sd3.5",
            Self::Chroma => "chroma",
            Self::MossImage => "moss-image",
            Self::ErnieImage => "ernie-image",
            Self::QwenImage21 => "qwen-image-2.1",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "z-image" => Some(Self::ZImage),
            "krea2" => Some(Self::Krea2),
            "flux" => Some(Self::Flux),
            "flux2" => Some(Self::Flux2),
            "flux3" => Some(Self::Flux3),
            "ideogram4" => Some(Self::Ideogram4),
            "ideogram4.6" => Some(Self::Ideogram46),
            "sdxl" => Some(Self::Sdxl),
            "sd15" => Some(Self::Sd15),
            "pony" => Some(Self::Pony),
            "qwen-image" => Some(Self::QwenImage),
            "illustrious" => Some(Self::Illustrious),
            "sd3.5" | "sd3" => Some(Self::Sd35),
            "chroma" => Some(Self::Chroma),
            "moss-image" => Some(Self::MossImage),
            "ernie-image" => Some(Self::ErnieImage),
            "qwen-image-2.1" => Some(Self::QwenImage21),
            _ => None,
        }
    }

    pub fn supported_list() -> String {
        Self::ALL
            .iter()
            .map(|a| a.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    }
}

impl std::fmt::Display for RecipeArch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
