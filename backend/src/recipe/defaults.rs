//! Stock generate settings for each recipe arch: the one table the compilers, the
//! synthetic Studio controls, the upscale tail and (through generated bindings) the
//! frontend all read. Values follow the official ComfyUI workflow templates.
//!
//! Each arch also has [`SizeCaps`]: the largest new picture its models still make well
//! (#468). A Blueprint's manifest may set its own (`size`, read by [`manifest_size_caps`]);
//! every Official one does. Image mode's size slider and Chat's `generate_image` stop there,
//! and anything bigger is Upscale's job. Where an arch has two Official Blueprints with
//! different caps, the arch's are the safer (smaller) ones: too small only costs pixels,
//! while too big gives broken pictures.

use crate::blueprints::{ManifestFile, ManifestSize};
use crate::recipe::profile::manifest_variant;
use crate::recipe::values::{value_f64, value_i64};
use crate::recipe::RecipeArch;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::HashMap;

/// Stock generate settings for one recipe arch, used whenever a Blueprint does not
/// set its own. Exported to TypeScript as `RECIPE_ARCH_DEFAULTS`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ArchDefaults {
    /// Native square edge in pixels: the default width and height, and the
    /// Ultimate SD Upscale tile size.
    pub size: u32,
    /// Sampling steps.
    pub steps: u32,
    /// KSampler CFG. Always a float (Qwen-Image 2.5, Chroma 3.5, …).
    pub cfg: f64,
    /// Distilled guidance (`FluxGuidance`) for archs that use it instead of CFG;
    /// `None` when the arch is steered by CFG.
    pub guidance: Option<f64>,
    /// ComfyUI sampler name.
    pub sampler: &'static str,
    /// ComfyUI scheduler name.
    pub scheduler: &'static str,
    /// Most Ultimate SD Upscale steps used by default (the recipe's steps, capped here).
    pub usdu_steps: u32,
    /// Ultimate SD Upscale denoise. Turbo / distilled models redraw hard above ~0.2.
    pub usdu_denoise: f64,
    /// The largest new picture the arch's models make well: the caps a Blueprint without
    /// its own `size` gets ([`manifest_size_caps`]).
    pub size_caps: SizeCaps,
}

/// The largest new picture a Blueprint makes well (#468): Image mode's size slider and
/// Chat's `generate_image` stop at it. It is about the size of a new picture only: the
/// `width` / `height` controls keep ComfyUI's whole range, so Upscale, Inpaint, Vary and
/// Edit still work on a bigger picture.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SizeCaps {
    /// The largest width × height, in millions of pixels.
    pub max_megapixels: f64,
    /// The longest width or height, at any shape.
    pub max_side: u32,
    /// The grid each side snaps to: one of [`SIZE_CAP_STEPS`].
    pub step: u32,
}

impl SizeCaps {
    /// The largest width × height, in pixels.
    pub fn max_pixels(&self) -> u64 {
        (self.max_megapixels * 1e6).round() as u64
    }

    /// True when a `width` × `height` picture is within the caps: no side over
    /// [`Self::max_side`] and no more than [`Self::max_pixels`] pixels.
    pub fn fits(&self, width: u32, height: u32) -> bool {
        width.max(height) <= self.max_side
            && u64::from(width) * u64::from(height) <= self.max_pixels()
    }
}

/// The grids a Blueprint's `size.step` may name: 8 px (the SD family's latent), 16 (2 × 2
/// patches: Flux, Qwen Image and most others), 32 (Qwen Image 2.1) or 64 (SDXL's training
/// buckets).
pub const SIZE_CAP_STEPS: [u32; 4] = [8, 16, 32, 64];

/// The caps of an arch nobody has looked up yet (SD 1.5, SD 3.5, an unknown arch): Image
/// mode's old slider range, 4096 × 4096 on a 16 px grid.
pub const FALLBACK_SIZE_CAPS: SizeCaps = caps16(16.78, 4096);

/// SDXL-based models (SDXL, Pony, Illustrious): trained at about 1024 × 1024 in 64 px
/// buckets, with 1536 the edge of their recommended sizes.
const SDXL_SIZE_CAPS: SizeCaps = SizeCaps {
    max_megapixels: 1.05,
    max_side: 1536,
    step: 64,
};

/// Caps of `max_megapixels` and `max_side`, on the 16 px grid.
const fn caps16(max_megapixels: f64, max_side: u32) -> SizeCaps {
    SizeCaps {
        max_megapixels,
        max_side,
        step: 16,
    }
}

/// Settings for an arch the table does not know (unknown or missing `arch`).
pub const FALLBACK_ARCH_DEFAULTS: ArchDefaults = ArchDefaults {
    size: 1024,
    steps: 28,
    cfg: 7.0,
    guidance: None,
    sampler: "euler",
    scheduler: "normal",
    usdu_steps: 12,
    usdu_denoise: 0.25,
    size_caps: FALLBACK_SIZE_CAPS,
};

/// Stock settings for `arch`, from its official ComfyUI workflow template
/// (`Comfy-Org/workflow_templates`: `image_chroma_text_to_image`, `sd3.5_simple_example`, …).
/// Its size caps come from the makers' own pages (#468); SD 1.5 and SD 3.5 have no Official
/// Blueprint and keep [`FALLBACK_SIZE_CAPS`] until they are looked up.
pub const fn arch_defaults(arch: RecipeArch) -> ArchDefaults {
    let base = FALLBACK_ARCH_DEFAULTS;
    match arch {
        // Turbo template; Z-Image Base overrides steps / CFG in its manifest. Caps: Turbo's
        // (the maker's API recommends up to 1536²), the safer of the two.
        RecipeArch::ZImage => ArchDefaults {
            steps: 8,
            cfg: 1.0,
            sampler: "res_multistep",
            scheduler: "simple",
            usdu_steps: 8,
            usdu_denoise: 0.15,
            size_caps: caps16(2.36, 2048),
            ..base
        },
        // Turbo template; Krea 2 RAW overrides steps / CFG in its manifest. Caps: RAW's
        // ("trained to generate upto 1k"), the safer of the two.
        RecipeArch::Krea2 => ArchDefaults {
            steps: 8,
            cfg: 1.0,
            scheduler: "simple",
            usdu_steps: 8,
            usdu_denoise: 0.15,
            size_caps: caps16(1.05, 1024),
            ..base
        },
        // Black Forest Labs: 0.1 to 2.0 megapixels, at most 1440 per side.
        RecipeArch::Flux => ArchDefaults {
            steps: 20,
            cfg: 1.0,
            guidance: Some(3.5),
            scheduler: "simple",
            usdu_denoise: 0.2,
            size_caps: caps16(2.0, 1440),
            ..base
        },
        // Black Forest Labs: "staying at or below 2MP for optimal quality".
        RecipeArch::Flux2 => ArchDefaults {
            steps: 20,
            cfg: 1.0,
            guidance: Some(4.0),
            scheduler: "simple",
            usdu_denoise: 0.2,
            size_caps: caps16(2.0, 2048),
            ..base
        },
        // image_flux3_klein_distilled_t2i: KSampler 16 steps, CFG 1, euler / simple. FLUX 3
        // Image Klein Base would override steps / CFG (50, 3.5) in its manifest. Native 4K
        // (the maker's API tops out at 16,822,272 px).
        RecipeArch::Flux3 => ArchDefaults {
            steps: 16,
            cfg: 1.0,
            scheduler: "simple",
            usdu_denoise: 0.2,
            size_caps: caps16(16.83, 4096),
            ..base
        },
        // Native 2K: "Supported range: 256-2048", multiples of 16.
        RecipeArch::Ideogram4 => ArchDefaults {
            steps: 20,
            cfg: 7.0,
            scheduler: "simple",
            usdu_denoise: 0.2,
            size_caps: caps16(4.2, 2048),
            ..base
        },
        // image_ideogram_4_6_text_to_image: Ideogram4Scheduler 12 steps, euler, BasicGuider
        // (no CFG: `cfg` is never sent). The template opens at 2 megapixels, 1440² square.
        // Caps: at most 4096 × 4096, each side 256-8192 on a 16 px grid. Its 6:1 aspect
        // limit has no cap of its own: every shape Image mode and Chat offer is 21:9 or
        // narrower.
        RecipeArch::Ideogram46 => ArchDefaults {
            size: 1440,
            steps: 12,
            cfg: 1.0,
            scheduler: "simple",
            usdu_denoise: 0.2,
            size_caps: caps16(16.78, 4096),
            ..base
        },
        RecipeArch::Sdxl => ArchDefaults {
            size_caps: SDXL_SIZE_CAPS,
            ..base
        },
        RecipeArch::Sd15 => ArchDefaults {
            size: 512,
            steps: 20,
            ..base
        },
        RecipeArch::Pony => ArchDefaults {
            steps: 25,
            sampler: "euler_ancestral",
            scheduler: "karras",
            size_caps: SDXL_SIZE_CAPS,
            ..base
        },
        // Trained up to 1328²; the largest official bucket is 1664 × 928.
        RecipeArch::QwenImage => ArchDefaults {
            steps: 30,
            cfg: 2.5,
            scheduler: "simple",
            size_caps: caps16(1.8, 1664),
            ..base
        },
        RecipeArch::Illustrious => ArchDefaults {
            cfg: 5.0,
            size_caps: SDXL_SIZE_CAPS,
            ..base
        },
        RecipeArch::Sd35 => ArchDefaults {
            steps: 20,
            cfg: 4.0,
            scheduler: "sgm_uniform",
            ..base
        },
        // A 1024 fine-tune; the maker's workflow uses 1152².
        RecipeArch::Chroma => ArchDefaults {
            steps: 26,
            cfg: 3.5,
            scheduler: "beta",
            size_caps: caps16(1.5, 1536),
            ..base
        },
        // image_moss_image_t2i: KSampler 25 steps, CFG 2.5, er_sde / simple. The maker
        // recommends 1, 1.5 or 2 megapixels.
        RecipeArch::MossImage => ArchDefaults {
            steps: 25,
            cfg: 2.5,
            sampler: "er_sde",
            scheduler: "simple",
            size_caps: caps16(2.0, 2048),
            ..base
        },
        // image_ernie_image_turbo: KSampler 8 steps, CFG 1, euler / simple. ERNIE-Image
        // overrides steps / CFG (20, 4: image_ernie_image) in its manifest. Trained up to
        // 1024²; every recommended size is about 1.05 megapixels.
        RecipeArch::ErnieImage => ArchDefaults {
            steps: 8,
            cfg: 1.0,
            scheduler: "simple",
            usdu_steps: 8,
            usdu_denoise: 0.15,
            size_caps: caps16(1.1, 1376),
            ..base
        },
        // image_qwen_image_2_1_t2i: KSampler 25 steps, CFG 1, euler / simple. Native 2K on a
        // 32 px grid; the largest bucket is 2400 × 1792.
        RecipeArch::QwenImage21 => ArchDefaults {
            steps: 25,
            cfg: 1.0,
            scheduler: "simple",
            size_caps: SizeCaps {
                max_megapixels: 4.31,
                max_side: 2752,
                step: 32,
            },
            ..base
        },
    }
}

/// The size caps of the Blueprint (#468): its manifest's `size`, each key it leaves out or
/// gets wrong (zero, negative, a step not in [`SIZE_CAP_STEPS`]) filled from its arch's
/// [`ArchDefaults::size_caps`], or [`FALLBACK_SIZE_CAPS`] for an arch this build doesn't
/// know. A bad value never stops the Blueprint loading.
pub(crate) fn manifest_size_caps(manifest: &ManifestFile) -> SizeCaps {
    let stock = manifest_arch_defaults(manifest).size_caps;
    let Some(ManifestSize {
        max_megapixels,
        max_side,
        step,
    }) = manifest.size
    else {
        return stock;
    };
    SizeCaps {
        max_megapixels: max_megapixels
            .filter(|mp| mp.is_finite() && *mp > 0.0)
            .unwrap_or(stock.max_megapixels),
        max_side: max_side
            .and_then(|side| u32::try_from(side).ok())
            .filter(|side| *side > 0)
            .unwrap_or(stock.max_side),
        step: step
            .and_then(|step| u32::try_from(step).ok())
            .filter(|step| SIZE_CAP_STEPS.contains(step))
            .unwrap_or(stock.step),
    }
}

/// Stock settings for the Blueprint's arch, with its variant's steps (Flux.1 Schnell,
/// Flux.2 [klein]).
pub(crate) fn manifest_arch_defaults(manifest: &ManifestFile) -> ArchDefaults {
    let Some(arch) = RecipeArch::parse(&manifest.arch) else {
        return FALLBACK_ARCH_DEFAULTS;
    };
    let stock = arch_defaults(arch);
    match manifest_variant(manifest, arch) {
        Some(variant) => ArchDefaults {
            steps: variant.steps,
            ..stock
        },
        None => stock,
    }
}

/// Whether the Blueprint's graph keeps its arch's distilled-guidance input: always,
/// unless its variant drops it (Flux.1 Schnell, Flux.2 [klein]).
fn has_guidance_input(manifest: &ManifestFile) -> bool {
    RecipeArch::parse(&manifest.arch)
        .and_then(|arch| manifest_variant(manifest, arch))
        .is_none_or(|variant| variant.guidance)
}

/// The distilled guidance this Blueprint samples with, or `None` when it has no
/// guidance input (CFG archs, Flux Schnell and Flux.2 [klein]). The Blueprint's own
/// default wins.
pub(crate) fn guidance_default(manifest: &ManifestFile) -> Option<f64> {
    let stock = manifest_arch_defaults(manifest).guidance?;
    if !has_guidance_input(manifest) {
        return None;
    }
    Some(
        manifest
            .defaults
            .get("guidance")
            .and_then(Value::as_f64)
            .unwrap_or(stock),
    )
}

/// A number setting: the live value, else the Blueprint's `defaults`, else `stock`.
fn number<T>(
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
    key: &str,
    parse: fn(&Value) -> Option<T>,
    stock: T,
) -> T {
    values
        .get(key)
        .and_then(parse)
        .or_else(|| manifest.defaults.get(key).and_then(parse))
        .unwrap_or(stock)
}

/// Steps: live value, else the Blueprint default, else the arch's.
pub(crate) fn steps_val(manifest: &ManifestFile, values: &HashMap<String, Value>) -> i64 {
    let stock = i64::from(manifest_arch_defaults(manifest).steps);
    number(manifest, values, "steps", value_i64, stock)
}

/// CFG: live value, else the Blueprint default, else the arch's.
pub(crate) fn cfg_val(manifest: &ManifestFile, values: &HashMap<String, Value>) -> f64 {
    let stock = manifest_arch_defaults(manifest).cfg;
    number(manifest, values, "cfg", value_f64, stock)
}

/// Distilled guidance: live value, else the Blueprint default, else the arch's.
/// Only meaningful when [`guidance_default`] is `Some`.
pub(crate) fn guidance_val(manifest: &ManifestFile, values: &HashMap<String, Value>) -> f64 {
    let stock = guidance_default(manifest).unwrap_or(1.0);
    values.get("guidance").and_then(value_f64).unwrap_or(stock)
}

/// Width and height: live values, else the Blueprint defaults, else the arch's native size.
pub(crate) fn size_val(manifest: &ManifestFile, values: &HashMap<String, Value>) -> (i64, i64) {
    let stock = i64::from(manifest_arch_defaults(manifest).size);
    (
        number(manifest, values, "width", value_i64, stock),
        number(manifest, values, "height", value_i64, stock),
    )
}

/// `RECIPE_ARCH_DEFAULTS`, `FALLBACK_ARCH_DEFAULTS` and `DEFAULT_UPSCALE_MODEL_ID` as
/// TypeScript, appended to the generated bindings so the frontend never copies them.
pub fn typescript_defaults_consts() -> String {
    let rows = RecipeArch::ALL
        .iter()
        .map(|arch| {
            let row = serde_json::to_string(&arch_defaults(*arch)).unwrap_or_default();
            format!("  {}: {row}", Value::from(arch.as_str()))
        })
        .collect::<Vec<_>>()
        .join(",\n");
    let fallback = serde_json::to_string(&FALLBACK_ARCH_DEFAULTS).unwrap_or_default();
    format!(
        "/** Stock generate settings per recipe arch - generated from `recipe::arch_defaults`. */\n\
         export const RECIPE_ARCH_DEFAULTS = {{\n{rows},\n}} as const satisfies Record<RecipeArch, ArchDefaults>\n\n\
         /** Settings for an unknown arch - generated from `FALLBACK_ARCH_DEFAULTS`. */\n\
         export const FALLBACK_ARCH_DEFAULTS = {fallback} as const satisfies ArchDefaults\n\n\
         /** Upscale model Refine picks first - generated from `upscale::DEFAULT_UPSCALE_ID`. */\n\
         export const DEFAULT_UPSCALE_MODEL_ID = {id}\n",
        id = Value::from(crate::upscale::DEFAULT_UPSCALE_ID)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guidance_archs_keep_cfg_at_one() {
        for arch in RecipeArch::ALL {
            let d = arch_defaults(*arch);
            if d.guidance.is_some() {
                assert_eq!(
                    d.cfg, 1.0,
                    "{arch}: guidance-distilled archs sample at CFG 1"
                );
            }
            assert!(d.usdu_steps >= 1 && d.usdu_denoise > 0.0, "{arch}");
        }
    }

    #[test]
    fn rows_follow_the_official_templates() {
        let chroma = arch_defaults(RecipeArch::Chroma);
        assert_eq!(
            (chroma.cfg, chroma.scheduler, chroma.steps),
            (3.5, "beta", 26)
        );
        let sd35 = arch_defaults(RecipeArch::Sd35);
        assert_eq!(
            (sd35.cfg, sd35.scheduler, sd35.steps),
            (4.0, "sgm_uniform", 20)
        );
        assert_eq!(arch_defaults(RecipeArch::Flux2).guidance, Some(4.0));
        let flux3 = arch_defaults(RecipeArch::Flux3);
        assert_eq!(
            (
                flux3.steps,
                flux3.cfg,
                flux3.sampler,
                flux3.scheduler,
                flux3.guidance
            ),
            (16, 1.0, "euler", "simple", None)
        );
        assert_eq!(arch_defaults(RecipeArch::QwenImage).cfg, 2.5);
        let stock = |arch| {
            let d = arch_defaults(arch);
            (d.steps, d.cfg, d.sampler, d.scheduler, d.guidance)
        };
        assert_eq!(
            stock(RecipeArch::MossImage),
            (25, 2.5, "er_sde", "simple", None)
        );
        assert_eq!(
            stock(RecipeArch::ErnieImage),
            (8, 1.0, "euler", "simple", None)
        );
        assert_eq!(
            stock(RecipeArch::QwenImage21),
            (25, 1.0, "euler", "simple", None)
        );
        // image_ideogram_4_6_text_to_image: 12 steps of euler, no CFG, 2 megapixels.
        assert_eq!(
            stock(RecipeArch::Ideogram46),
            (12, 1.0, "euler", "simple", None)
        );
        let ideogram46 = arch_defaults(RecipeArch::Ideogram46);
        assert_eq!(ideogram46.size, 1440);
        assert!(ideogram46.size_caps.fits(4096, 4096));
        assert!(!ideogram46.size_caps.fits(4096 + 16, 4096));
        assert_eq!(arch_defaults(RecipeArch::Sd15).size, 512);
    }

    fn manifest(arch: &str, defaults: Value) -> ManifestFile {
        serde_json::from_value(serde_json::json!({
            "id": "t",
            "name": "T",
            "category": "image",
            "runtime": "comfyui",
            "arch": arch,
            "defaults": defaults
        }))
        .expect("manifest")
    }

    #[test]
    fn settings_fall_back_from_live_value_to_blueprint_to_arch() {
        use serde_json::json;
        let bp = manifest("qwen-image", json!({ "steps": 15, "cfg": 1 }));
        let none = HashMap::new();
        assert_eq!(steps_val(&bp, &none), 15);
        assert_eq!(cfg_val(&bp, &none), 1.0);
        let live = HashMap::from([
            ("steps".to_string(), json!("22")),
            ("cfg".to_string(), json!(3.25)),
        ]);
        assert_eq!(steps_val(&bp, &live), 22);
        assert_eq!(cfg_val(&bp, &live), 3.25);

        let bare = manifest("qwen-image", json!({}));
        assert_eq!(steps_val(&bare, &none), 30);
        assert_eq!(cfg_val(&bare, &none), 2.5);
        assert_eq!(size_val(&manifest("sd15", json!({})), &none), (512, 512));
        assert_eq!(
            size_val(&manifest("unknown", json!({ "width": 640 })), &none),
            (640, 1024)
        );
    }

    #[test]
    fn only_flux_dev_style_blueprints_have_guidance() {
        use serde_json::json;
        assert_eq!(guidance_default(&manifest("flux", json!({}))), Some(3.5));
        assert_eq!(
            guidance_default(&manifest("flux", json!({ "guidance": 2.0 }))),
            Some(2.0)
        );
        let schnell = manifest("flux", json!({ "fluxVariant": "schnell", "guidance": 3.5 }));
        assert_eq!(guidance_default(&schnell), None);
        // Flux.2 [klein] has no guidance input either, and samples in 4 steps.
        assert_eq!(guidance_default(&manifest("flux2", json!({}))), Some(4.0));
        let klein = manifest("flux2", json!({ "flux2Variant": "klein", "guidance": 4.0 }));
        assert_eq!(guidance_default(&klein), None);
        assert_eq!(steps_val(&klein, &HashMap::new()), 4);
        assert_eq!(guidance_default(&manifest("chroma", json!({}))), None);
        // The variant key means nothing outside Flux.1.
        assert_eq!(
            guidance_default(&manifest("flux2", json!({ "fluxVariant": "schnell" }))),
            Some(4.0)
        );
    }

    #[test]
    fn a_variant_brings_its_own_stock_steps() {
        use serde_json::json;
        let none = HashMap::new();
        let schnell = manifest("flux", json!({ "fluxVariant": "schnell" }));
        assert_eq!(manifest_arch_defaults(&schnell).steps, 4);
        assert_eq!(steps_val(&schnell, &none), 4);
        // Everything else is still the arch's.
        assert_eq!(manifest_arch_defaults(&schnell).scheduler, "simple");
        assert_eq!(steps_val(&manifest("flux", json!({})), &none), 20);
    }

    /// A Blueprint of `arch` whose manifest's `size` is `size`.
    fn sized(arch: &str, size: Value) -> ManifestFile {
        serde_json::from_value(serde_json::json!({
            "id": "t",
            "name": "T",
            "category": "image",
            "runtime": "comfyui",
            "arch": arch,
            "size": size
        }))
        .expect("a bad size never stops the manifest loading")
    }

    #[test]
    fn size_caps_come_from_the_manifest_then_the_arch() {
        use serde_json::json;
        let sdxl = arch_defaults(RecipeArch::Sdxl).size_caps;
        assert_eq!(
            sdxl,
            SizeCaps {
                max_megapixels: 1.05,
                max_side: 1536,
                step: 64
            }
        );
        // No size: the arch's.
        assert_eq!(manifest_size_caps(&manifest("sdxl", json!({}))), sdxl);
        // Every key: the manifest's.
        let own = sized(
            "sdxl",
            json!({ "maxMegapixels": 2.0, "maxSide": 2048, "step": 16 }),
        );
        assert_eq!(
            manifest_size_caps(&own),
            SizeCaps {
                max_megapixels: 2.0,
                max_side: 2048,
                step: 16
            }
        );
        // Some keys: the rest from the arch.
        let some = sized("flux2", json!({ "maxSide": 1024 }));
        assert_eq!(
            manifest_size_caps(&some),
            SizeCaps {
                max_side: 1024,
                ..arch_defaults(RecipeArch::Flux2).size_caps
            }
        );
        // Bad values fall back key by key, and never stop the manifest loading.
        for bad in [
            json!({ "step": 10 }),
            json!({ "step": 0 }),
            json!({ "maxMegapixels": 0 }),
            json!({ "maxMegapixels": -1.5 }),
            json!({ "maxSide": -5 }),
            json!({ "maxSide": "big", "step": "16" }),
            json!("huge"),
            json!(null),
        ] {
            assert_eq!(
                manifest_size_caps(&sized("sdxl", bad.clone())),
                sdxl,
                "{bad}"
            );
        }
        // An arch nobody has looked up keeps the old 4096 slider range.
        let unknown = manifest_size_caps(&manifest("future-arch", json!({})));
        assert_eq!(unknown, FALLBACK_SIZE_CAPS);
        assert_eq!(
            (unknown.max_side, unknown.step, unknown.max_megapixels),
            (4096, 16, 16.78)
        );
        assert!(unknown.fits(4096, 4096));
        for arch in [RecipeArch::Sd15, RecipeArch::Sd35] {
            assert_eq!(arch_defaults(arch).size_caps, FALLBACK_SIZE_CAPS, "{arch}");
        }
    }

    #[test]
    fn every_archs_caps_hold_its_own_default_size() {
        for arch in RecipeArch::ALL {
            let d = arch_defaults(*arch);
            let caps = d.size_caps;
            assert!(SIZE_CAP_STEPS.contains(&caps.step), "{arch}");
            assert!(
                caps.fits(d.size, d.size),
                "{arch}: {} over {caps:?}",
                d.size
            );
            assert_eq!(
                caps.max_side % caps.step,
                0,
                "{arch}: max side off its grid"
            );
        }
        // Where two Official Blueprints share an arch, its caps are the safer one's.
        assert_eq!(arch_defaults(RecipeArch::Krea2).size_caps.max_side, 1024);
        assert_eq!(
            arch_defaults(RecipeArch::ZImage).size_caps.max_megapixels,
            2.36
        );
        assert_eq!(arch_defaults(RecipeArch::QwenImage21).size_caps.step, 32);
        assert!(SDXL_SIZE_CAPS.fits(1344, 768) && !SDXL_SIZE_CAPS.fits(1360, 800));
    }

    #[test]
    fn typescript_consts_cover_every_arch_with_float_cfg() {
        let ts = typescript_defaults_consts();
        for arch in RecipeArch::ALL {
            assert!(ts.contains(&format!("\"{}\": {{", arch.as_str())), "{arch}");
        }
        assert!(ts.contains("\"cfg\":2.5"), "{ts}");
        assert!(ts.contains("\"cfg\":1.0"), "cfg stays a float: {ts}");
        assert!(ts.contains("\"guidance\":null"), "{ts}");
        assert!(
            ts.contains("\"sizeCaps\":{\"maxMegapixels\":1.05,\"maxSide\":1536,\"step\":64}"),
            "{ts}"
        );
        assert!(ts.contains("export const DEFAULT_UPSCALE_MODEL_ID = \"4x-nomos2-hq-dat2\""));
    }
}
