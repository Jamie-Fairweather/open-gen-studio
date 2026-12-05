//! Inpaint and outpaint: repaint only part of a Vary's start image.
//!
//! A Vary ([`super::Img2ImgRequest`]) may carry a painted mask (white is repainted, black is
//! kept) and an outpaint (the canvas grows on any side). Either one makes the job an inpaint
//! ([`super::RecipeFlow::Inpaint`]). The finished image is the start image at its own size
//! (plus the outpaint's border) with only the repainted part replaced:
//! 1. The start image is padded for the outpaint, and the painted mask is laid over the
//!    pad's border mask at the same place (`MaskComposite`). `ImagePadForOutpaint` gives the
//!    border mask (the new border, feathered into the picture); the new border's pixels are
//!    the picture's edge mirrored (`PadImageNode`), so the sampler starts the border from
//!    picture content, or `ImagePadForOutpaint`'s flat grey with [`OutpaintEdgeFill::Plain`].
//!    This padded picture is the *canvas*.
//! 2. The mask is grown a little and blurred (`GrowMask`, `ImageBlur`), so the new part
//!    blends in at its edge instead of stopping at a hard line.
//! 3. Only the part of the canvas around the mask is sampled ([`InpaintPlan::region`]: the
//!    mask's bounding box with half its size of picture around it, and at least 40% of the
//!    canvas's width and height, worked out in Rust from the staged mask). It is cropped
//!    (`ImageCrop`, `CropMask`) and scaled, its shape kept, to about the job's number of
//!    pixels ([`InpaintPlan::working_size`]), so a small mask gets the model's full detail.
//!    The whole canvas is sampled instead when that region would cover most of it, for an
//!    outpaint, when the job asks for it ([`InpaintArea::Whole`]), for a job steered by
//!    a ControlNet image (which shows the whole picture), and for one with layout boxes
//!    (drawn on the whole picture).
//! 4. Each family takes the mask its own way:
//!    - A `KSampler` graph reads its conditioning on the sampler, so
//!      `InpaintModelConditioning` goes between them. It hands the sampler the encoded image
//!      with the mask as its noise mask, and gives inpaint models (SD 1.5 / SDXL inpaint
//!      checkpoints, Flux.1 Fill) the masked picture they are trained on; other models ignore
//!      that part. `DifferentialDiffusion` on its model makes the soft edge a soft change.
//!    - A `SamplerCustomAdvanced` graph (Flux.2, Ideogram 4) keeps its conditioning in a
//!      guider, so the encoded image gets the mask with `SetLatentNoiseMask`.
//! 5. The sampled part is decoded, scaled back to the region's size and pasted onto the
//!    canvas through the soft mask (`ImageCompositeMasked`), in the decode's place. Outside
//!    the mask the saved pixels are the start image's own: they never go through the VAE.
//!
//! Only archs whose profile sets [`super::ArchProfile::inpaint`] take one.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use specta::Type;
use std::collections::HashMap;

use super::graph::{link_from_input, next_node_id};
use super::img2img::{inpaint_plan, read_img2img};
use super::upscale_tail::RecipeWiring;
use super::values::value_i64;
use super::ArchProfile;

/// Most pixels an outpaint adds on one side of the start image.
pub const OUTPAINT_PAD_MAX: u32 = 2048;
/// Widest feathering an outpaint takes: how far into the picture its new border fades.
pub const OUTPAINT_FEATHER_MAX: u32 = 512;
/// Feathering an outpaint starts at (`ImagePadForOutpaint`'s own default).
pub const OUTPAINT_FEATHER_DEFAULT: u32 = 40;

/// Least picture kept around a mask's bounding box when only that part is sampled, in the
/// canvas's pixels: the model needs to see what the new part must fit into.
const CONTEXT_MIN: u32 = 64;
/// Picture kept around a mask's bounding box, as a share of the box's longer side (at least
/// [`CONTEXT_MIN`]), so it is at least half the box's size on every side.
const CONTEXT_SHARE: f64 = 0.5;
/// Least share of the canvas's width, and of its height, a cropped region covers: the model
/// still sees enough of the scene to match its light and style.
const REGION_MIN_SHARE: f64 = 0.4;
/// A region covering at least this share of the canvas's area is not worth cropping: the
/// whole canvas is sampled instead.
const WHOLE_AREA_SHARE: f64 = 0.6;
/// How far the mask grows before it is blurred, in the canvas's pixels, so the soft edge
/// starts outside the painted line rather than eating into it.
const MASK_GROW: u32 = 8;
/// Blur radius of the grown mask's edge (`ImageBlur` takes 1 to 31).
const MASK_BLUR_RADIUS: u32 = 8;
/// Sigma of the edge blur: half the radius gives a smooth fade over the whole radius.
const MASK_BLUR_SIGMA: f64 = 4.0;
/// Every family's latent works at multiples of 16 (Flux-style models patch 2 x 2 latents of
/// 8 pixels); the Studio's own sizes are rounded the same way.
const WORKING_SIZE_MULTIPLE: u32 = 16;
/// Smallest side the sampled part is scaled to.
const WORKING_SIZE_MIN: u32 = 64;
/// Largest side the sampled part is scaled to (ComfyUI's `MAX_RESOLUTION`).
const WORKING_SIZE_MAX: u32 = 16_384;

/// A rectangle of an image, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelBox {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width; at least 1.
    pub width: u32,
    /// Height; at least 1.
    pub height: u32,
}

impl PixelBox {
    /// The whole of a `width` x `height` image.
    fn whole((width, height): (u32, u32)) -> Self {
        Self {
            x: 0,
            y: 0,
            width,
            height,
        }
    }
}

/// The bounding box of the painted pixels (any above 0) of a grey `width` x `height` mask
/// whose pixels are `luma`, row by row; `None` when nothing is painted (or `luma` is not
/// `width` x `height`).
pub fn painted_box(width: u32, height: u32, luma: &[u8]) -> Option<PixelBox> {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || luma.len() != w * h {
        return None;
    }
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for (y, row) in luma.chunks_exact(w).enumerate() {
        let Some(first) = row.iter().position(|&v| v > 0) else {
            continue;
        };
        let last = row.iter().rposition(|&v| v > 0).unwrap_or(first);
        left = left.min(first);
        right = right.max(last + 1);
        top = top.min(y);
        bottom = y + 1;
    }
    (right > left).then(|| PixelBox {
        x: left as u32,
        y: top as u32,
        width: (right - left) as u32,
        height: (bottom - top) as u32,
    })
}

/// What an inpaint samples and where the result goes, worked out from the staged start
/// image's size, its painted mask's bounding box and the outpaint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InpaintPlan {
    /// The start image plus the outpaint's border: the finished image's size.
    pub(crate) canvas: (u32, u32),
    /// The part of the canvas that is sampled and pasted back: the whole canvas, or the
    /// mask's bounding box with picture around it.
    pub(crate) region: PixelBox,
}

impl InpaintPlan {
    /// The plan for a start image of `image` pixels grown by `outpaint`, painted inside
    /// `painted` (in the start image's pixels). With an outpaint, or `whole_canvas`, the
    /// whole canvas is sampled: the new border needs all of the picture around it. So it is
    /// when the region around the mask would cover [`WHOLE_AREA_SHARE`] of the canvas or more.
    ///
    /// # Errors
    /// When there is nothing to repaint: no outpaint and nothing painted.
    pub(crate) fn new(
        image: (u32, u32),
        outpaint: Option<&OutpaintRequest>,
        painted: Option<PixelBox>,
        whole_canvas: bool,
    ) -> Result<Self, String> {
        let (left, top, right, bottom) =
            outpaint.map_or((0, 0, 0, 0), |o| (o.left, o.top, o.right, o.bottom));
        let canvas = (
            image.0.saturating_add(left).saturating_add(right),
            image.1.saturating_add(top).saturating_add(bottom),
        );
        let whole = PixelBox::whole(canvas);
        let region = match painted {
            _ if outpaint.is_some() || whole_canvas => whole,
            None => {
                return Err(
                    "Nothing is painted on the inpaint mask. Paint over the part to repaint."
                        .into(),
                )
            }
            Some(b) => {
                // The staged box lies inside the picture; keep any other inside it too.
                let x0 = b.x.min(canvas.0.saturating_sub(1));
                let y0 = b.y.min(canvas.1.saturating_sub(1));
                let x1 = b.x.saturating_add(b.width).min(canvas.0).max(x0 + 1);
                let y1 = b.y.saturating_add(b.height).min(canvas.1).max(y0 + 1);
                let longer = (x1 - x0).max(y1 - y0);
                let pad = CONTEXT_MIN.max((f64::from(longer) * CONTEXT_SHARE).ceil() as u32);
                let (x, width) = Self::span(x0, x1, pad, canvas.0);
                let (y, height) = Self::span(y0, y1, pad, canvas.1);
                let region = PixelBox {
                    x,
                    y,
                    width,
                    height,
                };
                // Cropping most of the picture gains little detail and loses the rest of
                // the scene: sample all of it.
                let area = |w: u32, h: u32| f64::from(w) * f64::from(h);
                if area(width, height) >= area(canvas.0, canvas.1) * WHOLE_AREA_SHARE {
                    whole
                } else {
                    region
                }
            }
        };
        Ok(Self { canvas, region })
    }

    /// One side of a cropped region: `lo..hi` (inside `0..limit`) with `pad` pixels of
    /// picture each side, at least [`REGION_MIN_SHARE`] of `limit` long (centred on `lo..hi`),
    /// and never past `0..limit`. Returns the start and the length.
    fn span(lo: u32, hi: u32, pad: u32, limit: u32) -> (u32, u32) {
        let start = lo.saturating_sub(pad);
        let end = hi.saturating_add(pad).min(limit);
        let least = ((f64::from(limit) * REGION_MIN_SHARE).ceil() as u32).min(limit);
        // The least length, centred on the box and slid back inside the picture.
        let centred = ((lo + hi) / 2).saturating_sub(least / 2).min(limit - least);
        let start = start.min(centred);
        let end = end.max(centred + least);
        (start, (end - start).max(1))
    }

    /// True when only part of the canvas is sampled.
    pub(crate) fn crops(&self) -> bool {
        self.region != PixelBox::whole(self.canvas)
    }

    /// The size the region is sampled at: about as many pixels as the job's `width` x
    /// `height` (what the model works best at), in the region's shape, each side a multiple
    /// of [`WORKING_SIZE_MULTIPLE`].
    pub(crate) fn working_size(&self, (width, height): (u32, u32)) -> (u32, u32) {
        let area = f64::from(width.max(1)) * f64::from(height.max(1));
        let shape = f64::from(self.region.width) / f64::from(self.region.height);
        let side = |n: f64| {
            let m = f64::from(WORKING_SIZE_MULTIPLE);
            ((n / m).round() * m).clamp(f64::from(WORKING_SIZE_MIN), f64::from(WORKING_SIZE_MAX))
                as u32
        };
        (side((area * shape).sqrt()), side((area / shape).sqrt()))
    }
}

/// How much of the picture an inpaint samples. Either way only the painted part changes in
/// the finished image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum InpaintArea {
    /// Only the mask with some picture around it, scaled up for more detail (the
    /// default). A mask over most of the picture samples all of it anyway.
    #[default]
    Mask,
    /// The whole picture, so the model sees all of the scene.
    Whole,
}

/// What an outpaint's new border holds before it is painted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum OutpaintEdgeFill {
    /// The picture's edge mirrored into the border (`PadImageNode`), so the new part starts
    /// from picture content and blends in more easily (the default).
    #[default]
    Mirror,
    /// Flat grey (`ImagePadForOutpaint`'s own fill), as outpaints were before mirroring.
    Plain,
}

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
    /// What the new border holds before it is painted. Missing means
    /// [`OutpaintEdgeFill::Mirror`].
    #[serde(default)]
    pub edge_fill: Option<OutpaintEdgeFill>,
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

    /// The edge fill the job pads with: the one sent, else [`OutpaintEdgeFill::Mirror`].
    pub fn edge_fill_or_default(&self) -> OutpaintEdgeFill {
        self.edge_fill.unwrap_or_default()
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
/// sits. Returns the canvas and the mask to repaint under, both at the start image's size
/// plus the outpaint; the mask is `None` (and the canvas `image`) when there is neither a
/// mask nor an outpaint. The border's mask always comes from `ImagePadForOutpaint` (with
/// its feathering); its pixels are the picture's edge mirrored by `PadImageNode` (which
/// gives no mask) unless the outpaint asks for [`OutpaintEdgeFill::Plain`].
fn repaint_inputs(
    obj: &mut Map<String, Value>,
    first: u64,
    image: Link,
    outpaint: Option<&OutpaintRequest>,
    mask: Option<&str>,
) -> (Link, Option<Link>) {
    let mut pixels = image.clone();
    let mut repaint: Option<Link> = None;
    if let Some(o) = outpaint {
        let pad = insert_node(
            obj,
            first,
            json!({
                "class_type": "ImagePadForOutpaint",
                "inputs": {
                    "image": [image.0, image.1],
                    "left": o.left,
                    "top": o.top,
                    "right": o.right,
                    "bottom": o.bottom,
                    "feathering": o.feathering_or_default()
                }
            }),
        );
        pixels = match o.edge_fill_or_default() {
            OutpaintEdgeFill::Plain => (pad.clone(), 0),
            OutpaintEdgeFill::Mirror => (mirror_pad(obj, first, &image, o), 0),
        };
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

/// `PadImageNode` growing the image at `image` by `outpaint`'s sides with the picture's
/// edge mirrored into the new border. Its two settings are dynamic combos, so each one's
/// own inputs go in the API prompt as `<combo>.<input>`. Returns the padded image's node.
fn mirror_pad(
    obj: &mut Map<String, Value>,
    first: u64,
    image: &Link,
    outpaint: &OutpaintRequest,
) -> String {
    insert_node(
        obj,
        first,
        json!({
            "class_type": "PadImageNode",
            "inputs": {
                "image": [image.0, image.1],
                "padding_type": PAD_DIMENSIONS,
                "padding_type.left": outpaint.left,
                "padding_type.top": outpaint.top,
                "padding_type.right": outpaint.right,
                "padding_type.bottom": outpaint.bottom,
                "padding_style": PAD_MIRROR
            }
        }),
    )
}

/// `PadImageNode`'s `padding_type` that takes exact pixels per side.
const PAD_DIMENSIONS: &str = "pad dimensions";
/// `PadImageNode`'s `padding_style` that mirrors the picture's edge.
const PAD_MIRROR: &str = "mirror image";

/// Before anything reads the job's size: an inpaint samples its region at the plan's
/// working size ([`InpaintPlan::working_size`]), so the empty latent (and a custom sampler's
/// scheduler, which shifts its schedule by the size) take that size instead of the
/// Blueprint's. A ControlNet scales its control image to it too. Any other job's graph is
/// returned unchanged.
///
/// # Errors
/// When the inpaint request is not valid or not staged, or the wiring names a missing node.
pub(crate) fn fit_job_to_inpaint(
    mut graph: Value,
    values: &HashMap<String, Value>,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    let Some(plan) = inpaint_plan(values)? else {
        return Ok(graph);
    };
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    let job_side = |obj: &Map<String, Value>, side: &str| {
        obj.get(wiring.latent_id)
            .and_then(|n| n.get("inputs"))
            .and_then(|i| i.get(side))
            .and_then(value_i64)
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("latent node {} has no {side}", wiring.latent_id))
    };
    let job = (job_side(obj, "width")?, job_side(obj, "height")?);
    let (width, height) = plan.working_size(job);
    let mut sized = vec![wiring.latent_id.to_string()];
    if let Ok((scheduler, _)) = link_from_input(obj, wiring.sampler_id, "sigmas") {
        sized.push(scheduler);
    }
    for id in sized {
        let Some(inputs) = obj
            .get_mut(&id)
            .and_then(|n| n.get_mut("inputs"))
            .and_then(Value::as_object_mut)
            .filter(|i| i.contains_key("width") && i.contains_key("height"))
        else {
            continue;
        };
        inputs.insert("width".into(), json!(width));
        inputs.insert("height".into(), json!(height));
    }
    Ok(graph)
}

/// `MaskToImage` -> `ImageScale` (`width` x `height`, no crop) -> `ImageToMask`: the mask
/// at `mask` scaled like a picture. Returns the scaled mask's node.
fn scale_mask(
    obj: &mut Map<String, Value>,
    first: u64,
    mask: &Link,
    (width, height): (&Value, &Value),
) -> String {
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
                "crop": "disabled",
                "image": [as_image, 0]
            }
        }),
    );
    insert_node(
        obj,
        first,
        json!({
            "class_type": "ImageToMask",
            "inputs": { "image": [scaled, 0], "channel": "red" }
        }),
    )
}

/// The repaint `mask` with a soft edge: grown by [`MASK_GROW`] pixels, then blurred over
/// [`MASK_BLUR_RADIUS`]. Returns the soft mask's node.
fn soften_mask(obj: &mut Map<String, Value>, first: u64, mask: &Link) -> String {
    let grown = insert_node(
        obj,
        first,
        json!({
            "class_type": "GrowMask",
            "inputs": { "mask": [mask.0, mask.1], "expand": MASK_GROW, "tapered_corners": true }
        }),
    );
    let as_image = insert_node(
        obj,
        first,
        json!({ "class_type": "MaskToImage", "inputs": { "mask": [grown, 0] } }),
    );
    let blurred = insert_node(
        obj,
        first,
        json!({
            "class_type": "ImageBlur",
            "inputs": {
                "image": [as_image, 0],
                "blur_radius": MASK_BLUR_RADIUS,
                "sigma": MASK_BLUR_SIGMA
            }
        }),
    );
    insert_node(
        obj,
        first,
        json!({
            "class_type": "ImageToMask",
            "inputs": { "image": [blurred, 0], "channel": "red" }
        }),
    )
}

/// Repaint part of the loaded start image at `image` (see the module docs): pad it for
/// `outpaint`, lay the painted `mask` (a file in ComfyUI's input folder) over the pad's
/// border, soften the mask's edge, crop the plan's region and scale it to `working` (the
/// empty latent's size, set by [`fit_job_to_inpaint`]), encode it for the sampler the
/// family's own way, and paste the decoded result back onto the canvas through the soft mask
/// in the decode's place, so the save (and the upscale tail) get the whole picture.
///
/// # Errors
/// When there is neither a mask nor an outpaint, the wiring names a missing node, or the
/// sampler is of a kind this can't mask.
#[allow(clippy::too_many_arguments)]
pub(crate) fn finish_with_repaint(
    obj: &mut Map<String, Value>,
    first: u64,
    wiring: &RecipeWiring,
    image: Link,
    outpaint: Option<&OutpaintRequest>,
    mask: Option<&str>,
    plan: &InpaintPlan,
    working: (&Value, &Value),
) -> Result<(), String> {
    let (canvas, repaint) = repaint_inputs(obj, first, image, outpaint, mask);
    let repaint = repaint.ok_or_else(|| "an inpaint needs a mask or an outpaint".to_string())?;
    let soft = (soften_mask(obj, first, &repaint), 0);

    let region = plan.region;
    let (pixels, blend) = if plan.crops() {
        let pixels = insert_node(
            obj,
            first,
            json!({
                "class_type": "ImageCrop",
                "inputs": {
                    "image": [canvas.0, canvas.1],
                    "width": region.width,
                    "height": region.height,
                    "x": region.x,
                    "y": region.y
                }
            }),
        );
        let blend = insert_node(
            obj,
            first,
            json!({
                "class_type": "CropMask",
                "inputs": {
                    "mask": [soft.0, soft.1],
                    "x": region.x,
                    "y": region.y,
                    "width": region.width,
                    "height": region.height
                }
            }),
        );
        ((pixels, 0), (blend, 0))
    } else {
        (canvas.clone(), soft)
    };

    // The region at the working size, its shape kept (no crop), and the mask with it.
    let scaled = insert_node(
        obj,
        first,
        json!({
            "class_type": "ImageScale",
            "inputs": {
                "upscale_method": "lanczos",
                "width": working.0,
                "height": working.1,
                "crop": "disabled",
                "image": [pixels.0, pixels.1]
            }
        }),
    );
    let sample_mask = scale_mask(obj, first, &blend, working);
    encode_with_mask(obj, first, wiring, (scaled, 0), (sample_mask, 0))?;
    paste_back(obj, first, wiring, &canvas, &blend, region)
}

/// Encode the scaled region at `pixels` for the sampler with the repaint `mask` (at the same
/// size), the family's own way (see the module docs). Replaces the empty latent the sampler
/// started from.
fn encode_with_mask(
    obj: &mut Map<String, Value>,
    first: u64,
    wiring: &RecipeWiring,
    pixels: Link,
    mask: Link,
) -> Result<(), String> {
    let sampler_class = sampler_class(obj, wiring)?;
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
                        "mask": [mask.0, mask.1],
                        "noise_mask": true
                    }
                }),
            );
            let sampler = sampler_inputs(obj, wiring)?;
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
                    "inputs": { "samples": [encode, 0], "mask": [mask.0, mask.1] }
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

/// Scale the decoded region back to its size on the canvas and paste it onto the `canvas`
/// through the soft `blend` mask (the region's size too), in the decode's place: the decode
/// moves to a new id, and everything that read it (the save, the upscale tail) reads the
/// pasted canvas instead.
fn paste_back(
    obj: &mut Map<String, Value>,
    first: u64,
    wiring: &RecipeWiring,
    canvas: &Link,
    blend: &Link,
    region: PixelBox,
) -> Result<(), String> {
    let decode = obj
        .remove(wiring.decode_id)
        .ok_or_else(|| format!("missing decode node {} for inpaint", wiring.decode_id))?;
    let decoded = insert_node(obj, first, decode);
    let back = insert_node(
        obj,
        first,
        json!({
            "class_type": "ImageScale",
            "inputs": {
                "upscale_method": "lanczos",
                "width": region.width,
                "height": region.height,
                "crop": "disabled",
                "image": [decoded, 0]
            }
        }),
    );
    // Same slot (IMAGE at output 0) as the decode it stands in for.
    obj.insert(
        wiring.decode_id.to_string(),
        json!({
            "class_type": "ImageCompositeMasked",
            "inputs": {
                "destination": [canvas.0, canvas.1],
                "source": [back, 0],
                "x": region.x,
                "y": region.y,
                "resize_source": false,
                "mask": [blend.0, blend.1]
            }
        }),
    );
    Ok(())
}

/// After the LoRAs and the upscale tail: a `KSampler` inpaint samples with
/// `DifferentialDiffusion` on its model, which turns the soft mask's edge into a soft change
/// (each pixel redrawn as much as the mask says) instead of a seam. Ultimate SD Upscale has
/// already read the plain model. A `SamplerCustomAdvanced` graph keeps its plain
/// `SetLatentNoiseMask`, and any other job's graph is returned unchanged.
///
/// # Errors
/// When the Vary request is not valid, or the sampler has no model input.
pub(crate) fn finish_with_differential_diffusion(
    mut graph: Value,
    values: &HashMap<String, Value>,
    wiring: &RecipeWiring,
) -> Result<Value, String> {
    if !read_img2img(values)?.is_some_and(|r| r.repaints()) {
        return Ok(graph);
    }
    let obj = graph
        .as_object_mut()
        .ok_or_else(|| "compile graph is not an object".to_string())?;
    if sampler_class(obj, wiring)? != "KSampler" {
        return Ok(graph);
    }
    let model = link_from_input(obj, wiring.sampler_id, "model")?;
    let patched = insert_node(
        obj,
        INPAINT_MODEL_FIRST_NODE,
        json!({
            "class_type": "DifferentialDiffusion",
            "inputs": { "model": [model.0, model.1] }
        }),
    );
    sampler_inputs(obj, wiring)?.insert("model".into(), json!([patched, 0]));
    Ok(graph)
}

/// First node id [`finish_with_differential_diffusion`] tries (img2img starts at 300).
const INPAINT_MODEL_FIRST_NODE: u64 = 400;

/// The class of the wiring's sampler node.
fn sampler_class(obj: &Map<String, Value>, wiring: &RecipeWiring) -> Result<String, String> {
    obj.get(wiring.sampler_id)
        .and_then(|n| n.get("class_type"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("missing sampler node {} for inpaint", wiring.sampler_id))
}

/// The `inputs` of the wiring's sampler node.
fn sampler_inputs<'a>(
    obj: &'a mut Map<String, Value>,
    wiring: &RecipeWiring,
) -> Result<&'a mut Map<String, Value>, String> {
    obj.get_mut(wiring.sampler_id)
        .and_then(|n| n.get_mut("inputs"))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| format!("sampler {} has no inputs", wiring.sampler_id))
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
        assert_eq!(one.edge_fill_or_default(), OutpaintEdgeFill::Mirror);
        assert_eq!(one.check(), Ok(()));

        let edge = OutpaintRequest {
            left: OUTPAINT_PAD_MAX,
            top: OUTPAINT_PAD_MAX,
            right: OUTPAINT_PAD_MAX,
            bottom: OUTPAINT_PAD_MAX,
            feathering: Some(OUTPAINT_FEATHER_MAX),
            edge_fill: Some(OutpaintEdgeFill::Plain),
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

    fn bx(x: u32, y: u32, width: u32, height: u32) -> PixelBox {
        PixelBox {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn the_painted_box_bounds_every_painted_pixel() {
        // 6 x 4, painted at (1, 1), (4, 1) faintly, and (2, 2).
        #[rustfmt::skip]
        let luma = [
            0, 0,   0, 0, 0, 0,
            0, 255, 0, 0, 3, 0,
            0, 0, 128, 0, 0, 0,
            0, 0,   0, 0, 0, 0,
        ];
        assert_eq!(painted_box(6, 4, &luma), Some(bx(1, 1, 4, 2)));
        // One pixel in a corner.
        let mut corner = [0u8; 24];
        corner[23] = 1;
        assert_eq!(painted_box(6, 4, &corner), Some(bx(5, 3, 1, 1)));
        // All of it.
        assert_eq!(painted_box(6, 4, &[255; 24]), Some(bx(0, 0, 6, 4)));
        // Nothing painted, or not the size it says.
        assert_eq!(painted_box(6, 4, &[0; 24]), None);
        assert_eq!(painted_box(6, 4, &[255; 23]), None);
        assert_eq!(painted_box(0, 4, &[]), None);
    }

    #[test]
    fn a_mask_is_sampled_with_picture_around_it_and_never_past_the_edge() {
        let plan = |painted| InpaintPlan::new((800, 600), None, Some(painted), false).unwrap();

        // The box plus half its longer side (130 px) all round.
        let mid = plan(bx(250, 150, 260, 200));
        assert_eq!(mid.canvas, (800, 600));
        assert_eq!(mid.region, bx(120, 20, 520, 460));
        assert!(mid.crops());

        // A small mask gets at least CONTEXT_MIN around it, and the region is at least 40%
        // of the picture's width and height (320 x 240), centred on the mask.
        assert_eq!(plan(bx(300, 300, 20, 10)).region, bx(150, 185, 320, 240));

        // At an edge or a corner the region slides back inside the picture.
        assert_eq!(plan(bx(0, 0, 50, 50)).region, bx(0, 0, 320, 240));
        assert_eq!(plan(bx(750, 550, 50, 50)).region, bx(480, 360, 320, 240));
        assert_eq!(plan(bx(0, 280, 30, 40)).region, bx(0, 180, 320, 240));
        assert_eq!(plan(bx(390, 0, 20, 300)).region, bx(240, 0, 320, 450));

        // A region over 60% of the picture or more samples all of it: Jamie's kitten (its
        // padded box is 530 x 570), a box just bigger than `mid`, a tall strip.
        for painted in [
            bx(420, 180, 260, 300),
            bx(200, 150, 300, 200),
            bx(390, 0, 20, 600),
        ] {
            let whole = plan(painted);
            assert_eq!(whole.region, bx(0, 0, 800, 600), "{painted:?}");
            assert!(!whole.crops());
        }

        // A mask over (nearly) everything samples the whole picture.
        let full = plan(bx(0, 0, 800, 600));
        assert_eq!(full.region, bx(0, 0, 800, 600));
        assert!(!full.crops());
        assert!(!plan(bx(10, 10, 780, 580)).crops());

        // A box past the picture (never staged, but never a crop outside it either).
        assert_eq!(plan(bx(900, 700, 50, 50)).region, bx(480, 360, 320, 240));

        // Any box: a cropped region holds the box and stays inside the picture, at least
        // 40% of each side, under 60% of the area.
        for (x, y, w, h) in [
            (0, 0, 1, 1),
            (799, 599, 1, 1),
            (100, 400, 300, 10),
            (600, 20, 15, 500),
            (333, 222, 111, 77),
        ] {
            let r = plan(bx(x, y, w, h)).region;
            assert!(r.x <= x && r.y <= y, "{r:?}");
            assert!(r.x + r.width >= x + w && r.y + r.height >= y + h, "{r:?}");
            assert!(r.x + r.width <= 800 && r.y + r.height <= 600, "{r:?}");
            assert!(r.width >= 320 && r.height >= 240, "{r:?}");
            if r != bx(0, 0, 800, 600) {
                assert!(r.width * r.height < 800 * 600 * 6 / 10, "{r:?}");
            }
        }
    }

    #[test]
    fn an_outpaint_or_a_control_image_samples_the_whole_canvas() {
        let grown = OutpaintRequest {
            left: 128,
            bottom: 64,
            ..OutpaintRequest::default()
        };
        // Outpaint only.
        let plan = InpaintPlan::new((800, 600), Some(&grown), None, false).unwrap();
        assert_eq!(plan.canvas, (928, 664));
        assert_eq!(plan.region, bx(0, 0, 928, 664));
        assert!(!plan.crops());
        // A mask and an outpaint: the border needs the whole picture around it.
        let both = InpaintPlan::new((800, 600), Some(&grown), Some(bx(10, 10, 5, 5)), false);
        assert_eq!(both, Ok(plan));
        // A ControlNet's control image shows the whole picture.
        let steered = InpaintPlan::new((800, 600), None, Some(bx(10, 10, 5, 5)), true).unwrap();
        assert_eq!(steered.region, bx(0, 0, 800, 600));
        // Nothing to repaint at all.
        let err = InpaintPlan::new((800, 600), None, None, false).unwrap_err();
        assert!(err.contains("Nothing is painted"), "{err}");
    }

    #[test]
    fn the_region_is_sampled_at_about_the_jobs_pixels_in_its_own_shape() {
        let plan = |region| InpaintPlan {
            canvas: (4000, 3000),
            region,
        };
        // Same shape as the job: the job's size.
        assert_eq!(
            plan(bx(0, 0, 800, 600)).working_size((1168, 880)),
            (1168, 880)
        );
        // A square crop of a 4:3 job: square, about as many pixels, multiples of 16.
        let (w, h) = plan(bx(10, 10, 300, 300)).working_size((1168, 880));
        assert_eq!((w, h), (1008, 1008));
        // A tall crop stays tall.
        let (w, h) = plan(bx(0, 0, 500, 1000)).working_size((1024, 1024));
        assert_eq!((w, h), (720, 1456));
        for (region, job) in [
            (bx(0, 0, 1, 4000), (1024, 1024)),
            (bx(0, 0, 4000, 1), (512, 512)),
            (bx(0, 0, 37, 91), (832, 1216)),
        ] {
            let (w, h) = plan(region).working_size(job);
            assert_eq!((w % 16, h % 16), (0, 0), "{region:?}");
            assert!((64..=16_384).contains(&w) && (64..=16_384).contains(&h));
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
