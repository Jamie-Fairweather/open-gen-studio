//! Inpaint and outpaint: repaint only part of a Vary's start image.
//!
//! A Vary ([`super::Img2ImgRequest`]) may carry a painted mask (white is repainted, black is
//! kept) and an outpaint (the canvas grows on any side). Either one makes the job an inpaint
//! ([`super::RecipeFlow::Inpaint`]). The start image is padded for the outpaint
//! (`ImagePadForOutpaint`, whose own mask covers the new border, feathered into the picture),
//! the painted mask is laid over that at the same place (`MaskComposite`), and both the image
//! and the mask are scaled to the job's size with the same centre crop. Then each family takes
//! the mask its own way:
//! - A `KSampler` graph reads its conditioning on the sampler, so `InpaintModelConditioning`
//!   goes between them. It hands the sampler the encoded image with the mask as its noise
//!   mask, and gives inpaint models (SD 1.5 / SDXL inpaint checkpoints, Flux.1 Fill) the
//!   masked picture they are trained on; other models ignore that part.
//! - A `SamplerCustomAdvanced` graph (Flux.2, Ideogram 4) keeps its conditioning in a guider,
//!   so the encoded image gets the mask with `SetLatentNoiseMask`.
//!
//! Either way the sampler only redraws under the mask, and outside it the start image is
//! kept. Only archs whose profile sets [`super::ArchProfile::inpaint`] take one.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::graph::{link_from_input, next_node_id};
use super::img2img::read_img2img;
use super::upscale_tail::RecipeWiring;
use super::ArchProfile;

/// Most pixels an outpaint adds on one side of the start image.
pub const OUTPAINT_PAD_MAX: u32 = 2048;
/// Widest feathering an outpaint takes: how far into the picture its new border fades.
pub const OUTPAINT_FEATHER_MAX: u32 = 512;
/// Feathering an outpaint starts at (`ImagePadForOutpaint`'s own default).
pub const OUTPAINT_FEATHER_DEFAULT: u32 = 40;

/// Grow the start image's canvas on any side, in the start image's own pixels. The new
/// border is painted to fit the picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OutpaintRequest {
    /// Pixels added on the left, up to [`OUTPAINT_PAD_MAX`].
    #[serde(default)]
    pub left: u32,
    /// Pixels added on the top, up to [`OUTPAINT_PAD_MAX`].
    #[serde(default)]
    pub top: u32,
    /// Pixels added on the right, up to [`OUTPAINT_PAD_MAX`].
    #[serde(default)]
    pub right: u32,
    /// Pixels added on the bottom, up to [`OUTPAINT_PAD_MAX`].
    #[serde(default)]
    pub bottom: u32,
    /// How far into the picture the new border fades, up to [`OUTPAINT_FEATHER_MAX`].
    /// Missing means [`OUTPAINT_FEATHER_DEFAULT`].
    #[serde(default)]
    pub feathering: Option<u32>,
}

impl OutpaintRequest {
    /// True when it adds at least one pixel on some side. An outpaint of nothing is none.
    pub fn grows(&self) -> bool {
        self.left > 0 || self.top > 0 || self.right > 0 || self.bottom > 0
    }

    /// The feathering the job pads with: the one sent, else [`OUTPAINT_FEATHER_DEFAULT`].
    pub fn feathering_or_default(&self) -> u32 {
        self.feathering.unwrap_or(OUTPAINT_FEATHER_DEFAULT)
    }

    /// Error when a side or the feathering is out of range.
    pub(crate) fn check(&self) -> Result<(), String> {
        for (side, px) in [
            ("left", self.left),
            ("top", self.top),
            ("right", self.right),
            ("bottom", self.bottom),
        ] {
            if px > OUTPAINT_PAD_MAX {
                return Err(format!(
                    "An outpaint adds at most {OUTPAINT_PAD_MAX} pixels on a side, not {px} on the {side}"
                ));
            }
        }
        let feathering = self.feathering_or_default();
        if feathering > OUTPAINT_FEATHER_MAX {
            return Err(format!(
                "Outpaint feathering must be at most {OUTPAINT_FEATHER_MAX} pixels, not {feathering}"
            ));
        }
        Ok(())
    }
}

/// Error when `values` asks to repaint part of an image (a mask or an outpaint) and the
/// Blueprint's arch has no inpaint path.
///
/// # Errors
/// When the Vary request is not valid, or the arch can't inpaint.
pub(crate) fn check_inpaint(
    profile: &ArchProfile,
    values: &HashMap<String, Value>,
) -> Result<(), String> {
    let repaints = read_img2img(values)?.is_some_and(|r| r.repaints());
    if repaints && !profile.inpaint {
        return Err(format!(
            "Inpaint and outpaint don't work with {} models yet. Remove the mask and the outpaint, or pick another Blueprint.",
            profile.label
        ));
    }
    Ok(())
}

/// A link: `(node id, output slot)`.
pub(crate) type Link = (String, u64);

/// Insert `node` at the next free id from `first`; returns its key.
pub(crate) fn insert_node(obj: &mut Map<String, Value>, first: u64, node: Value) -> String {
    let key = next_node_id(obj, first).to_string();
    obj.insert(key.clone(), node);
    key
}

/// Grow the loaded start image at `image` for `outpaint` and lay the painted `mask` (a file
/// in ComfyUI's input folder) over the new border's mask, at the place the start image now
/// sits. Returns the image to sample from and the mask to repaint under, both at the start
/// image's size plus the outpaint; the mask is `None` (and the image `image`) when there is
/// neither a mask nor an outpaint.
pub(crate) fn repaint_inputs(
    obj: &mut Map<String, Value>,
    first: u64,
    image: Link,
    outpaint: Option<&OutpaintRequest>,
    mask: Option<&str>,
) -> (Link, Option<Link>) {
    let mut pixels = image;
    let mut repaint: Option<Link> = None;
    if let Some(o) = outpaint {
        let pad = insert_node(
            obj,
            first,
            json!({
                "class_type": "ImagePadForOutpaint",
                "inputs": {
                    "image": [pixels.0, pixels.1],
                    "left": o.left,
                    "top": o.top,
                    "right": o.right,
                    "bottom": o.bottom,
                    "feathering": o.feathering_or_default()
                }
            }),
        );
        pixels = (pad.clone(), 0);
        repaint = Some((pad, 1));
    }
    if let Some(file) = mask {
        // Red, not alpha: the Studio's mask is opaque white on black, and LoadImageMask
        // inverts an alpha channel.
        let painted = insert_node(
            obj,
            first,
            json!({ "class_type": "LoadImageMask", "inputs": { "image": file, "channel": "red" } }),
        );
        repaint = Some(match repaint {
            None => (painted, 0),
            Some(border) => {
                let (x, y) = outpaint.map_or((0, 0), |o| (o.left, o.top));
                let both = insert_node(
                    obj,
                    first,
                    json!({
                        "class_type": "MaskComposite",
                        "inputs": {
                            "destination": [border.0, border.1],
                            "source": [painted, 0],
                            "x": x,
                            "y": y,
                            "operation": "add"
                        }
                    }),
                );
                (both, 0)
            }
        });
    }
    (pixels, repaint)
}

/// Encode the scaled start image at `pixels` for the sampler with the repaint `mask`
/// (scaled the same way here: `width` x `height`, centre crop), the family's own way (see the
/// module docs). Replaces the empty latent the sampler started from.
///
/// # Errors
/// When the wiring names a missing node, or the sampler is of a kind this can't mask.
pub(crate) fn encode_with_mask(
    obj: &mut Map<String, Value>,
    first: u64,
    wiring: &RecipeWiring,
    pixels: Link,
    mask: Link,
    (width, height): (Value, Value),
) -> Result<(), String> {
    // Scale the mask exactly like the image (same size, same crop), so they line up.
    let as_image = insert_node(
        obj,
        first,
        json!({ "class_type": "MaskToImage", "inputs": { "mask": [mask.0, mask.1] } }),
    );
    let scaled = insert_node(
        obj,
        first,
        json!({
            "class_type": "ImageScale",
            "inputs": {
                "upscale_method": "bilinear",
                "width": width,
                "height": height,
                "crop": "center",
                "image": [as_image, 0]
            }
        }),
    );
    let mask = insert_node(
        obj,
        first,
        json!({
            "class_type": "ImageToMask",
            "inputs": { "image": [scaled, 0], "channel": "red" }
        }),
    );

    let sampler_class = obj
        .get(wiring.sampler_id)
        .and_then(|n| n.get("class_type"))
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing sampler node {} for inpaint", wiring.sampler_id))?
        .to_string();
    let vae = json!([wiring.vae.0, wiring.vae.1]);
    match sampler_class.as_str() {
        "KSampler" => {
            let positive = link_from_input(obj, wiring.sampler_id, "positive")?;
            let negative = link_from_input(obj, wiring.sampler_id, "negative")?;
            let conditioning = insert_node(
                obj,
                first,
                json!({
                    "class_type": "InpaintModelConditioning",
                    "inputs": {
                        "positive": [positive.0, positive.1],
                        "negative": [negative.0, negative.1],
                        "vae": vae,
                        "pixels": [pixels.0, pixels.1],
                        "mask": [mask, 0],
                        "noise_mask": true
                    }
                }),
            );
            let sampler = obj
                .get_mut(wiring.sampler_id)
                .and_then(|n| n.get_mut("inputs"))
                .and_then(Value::as_object_mut)
                .ok_or_else(|| format!("sampler {} has no inputs", wiring.sampler_id))?;
            sampler.insert("positive".into(), json!([conditioning, 0]));
            sampler.insert("negative".into(), json!([conditioning, 1]));
            sampler.insert("latent_image".into(), json!([conditioning, 2]));
            // The sampler no longer starts from the empty latent: nothing reads it.
            obj.remove(wiring.latent_id);
            Ok(())
        }
        "SamplerCustomAdvanced" => {
            let encode = insert_node(
                obj,
                first,
                json!({
                    "class_type": "VAEEncode",
                    "inputs": { "pixels": [pixels.0, pixels.1], "vae": vae }
                }),
            );
            // Same slot (LATENT at output 0), so the sampler's `latent_image` link stays.
            obj.insert(
                wiring.latent_id.to_string(),
                json!({
                    "class_type": "SetLatentNoiseMask",
                    "inputs": { "samples": [encode, 0], "mask": [mask, 0] }
                }),
            );
            Ok(())
        }
        other => Err(format!(
            "inpaint can't mask the latent of a {other} sampler (node {})",
            wiring.sampler_id
        )),
    }
}

/// The outpaint ranges as TypeScript consts, for the generated bindings.
pub fn typescript_inpaint_consts() -> String {
    format!(
        "/** Most pixels an outpaint adds on one side - generated from `recipe::OUTPAINT_PAD_MAX`. */\n\
         export const OUTPAINT_PAD_MAX = {OUTPAINT_PAD_MAX}\n\n\
         /** Widest outpaint feathering - generated from `recipe::OUTPAINT_FEATHER_MAX`. */\n\
         export const OUTPAINT_FEATHER_MAX = {OUTPAINT_FEATHER_MAX}\n\n\
         /** Feathering an outpaint starts at - generated from `recipe::OUTPAINT_FEATHER_DEFAULT`. */\n\
         export const OUTPAINT_FEATHER_DEFAULT = {OUTPAINT_FEATHER_DEFAULT}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{arch_profile, RecipeArch, IMG2IMG_KEY};

    fn with(img2img: Value) -> HashMap<String, Value> {
        HashMap::from([(IMG2IMG_KEY.to_string(), img2img)])
    }

    #[test]
    fn an_outpaint_is_checked_and_grows_only_when_a_side_does() {
        assert!(!OutpaintRequest::default().grows());
        let one = OutpaintRequest {
            bottom: 1,
            ..OutpaintRequest::default()
        };
        assert!(one.grows());
        assert_eq!(one.feathering_or_default(), OUTPAINT_FEATHER_DEFAULT);
        assert_eq!(one.check(), Ok(()));

        let edge = OutpaintRequest {
            left: OUTPAINT_PAD_MAX,
            top: OUTPAINT_PAD_MAX,
            right: OUTPAINT_PAD_MAX,
            bottom: OUTPAINT_PAD_MAX,
            feathering: Some(OUTPAINT_FEATHER_MAX),
        };
        assert_eq!(edge.check(), Ok(()));
        let err = OutpaintRequest {
            right: OUTPAINT_PAD_MAX + 1,
            ..edge
        }
        .check()
        .unwrap_err();
        assert!(err.contains("not 2049 on the right"), "{err}");
        let err = OutpaintRequest {
            feathering: Some(OUTPAINT_FEATHER_MAX + 1),
            ..edge
        }
        .check()
        .unwrap_err();
        assert!(err.contains("feathering must be at most 512"), "{err}");
    }

    #[test]
    fn only_archs_with_an_inpaint_path_take_a_mask_or_an_outpaint() {
        let masked = with(json!({ "path": "a.png", "maskPath": "m.png" }));
        let grown = with(json!({ "path": "a.png", "outpaint": { "left": 64 } }));
        let plain = with(json!({ "path": "a.png" }));
        for arch in RecipeArch::ALL {
            let mut profile = arch_profile(*arch);
            for values in [&masked, &grown, &plain] {
                assert_eq!(check_inpaint(&profile, values), Ok(()), "{arch}");
            }
            profile.inpaint = false;
            for values in [&masked, &grown] {
                let err = check_inpaint(&profile, values).unwrap_err();
                assert!(err.contains("don't work with"), "{arch}: {err}");
                assert!(err.contains(profile.label), "{arch}: {err}");
            }
            // A plain Vary, or no image at all, runs on every arch.
            assert_eq!(check_inpaint(&profile, &plain), Ok(()));
            assert_eq!(check_inpaint(&profile, &HashMap::new()), Ok(()));
        }
    }

    #[test]
    fn the_typescript_consts_match_the_ranges() {
        let ts = typescript_inpaint_consts();
        for want in [
            "export const OUTPAINT_PAD_MAX = 2048\n",
            "export const OUTPAINT_FEATHER_MAX = 512\n",
            "export const OUTPAINT_FEATHER_DEFAULT = 40\n",
        ] {
            assert!(ts.contains(want), "{ts}");
        }
    }
}
