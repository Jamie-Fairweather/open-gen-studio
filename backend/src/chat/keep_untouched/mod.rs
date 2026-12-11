//! "Keep untouched areas" (spec section 7): compares an Edit's picture with the thread's
//! original, finds what really changed, and puts the original's pixels back everywhere else.
//!
//! Edit models redraw the whole picture, so faces, text and background drift a little on
//! every round. Blending each edit against the original keeps that drift out of the areas
//! the edit didn't mean to touch.
//!
//! This module is pure: pictures in, a picture and a change mask (or a skip reason) out. It
//! reads no files, touches no database and knows nothing of Tauri. The host loads the
//! pictures, skips with [`SkipReason::OriginalMissing`] when the original can't be loaded,
//! and saves the results: `generate::keep_untouched`, called as a chat Edit's pictures are
//! saved (`generate::run::save_run_images`).
//!
//! - [`settings`]: the tuning values ([`KeepUntouchedParams`]).
//! - [`align`]: the alignment check (step 5).
//! - [`lab`]: CIELAB colour, the blur and the difference score (steps 7 and 8).
//! - [`mask`]: the threshold, cleaning, growing and feathering (steps 9, 10 and 13).
//! - [`blend`]: the colour match, the soft blend by size and the composite (steps 6, 14
//!   and 15).
//!
//! `fixtures/` holds real edit pairs per Blueprint; the tests check each one against its
//! `NN_expect.json`.
//!
//! # Tuning (#406)
//!
//! The defaults in [`KeepUntouchedParams`] started as the spec's and were tuned on the real
//! pairs. Two changed:
//!
//! - `nothing_below`: 0.2% → 0.1%, the same as `min_blob`. A small boat added on the horizon
//!   (FLUX 3 Klein pair 09) is one clean blob of 0.16% and was skipped as "couldn't find
//!   what changed". Noise blobs never got near `min_blob`: the largest was 0.06% (pair 09)
//!   and 0.04% on the edit the model ignored (pair 08), so `min_blob` alone tells a real
//!   change from noise, and anything that survives cleaning counts.
//! - `soft_from`: 35% → 45%. Recolouring a jacket in a half-body portrait (pair 01) is a
//!   local edit that covers 41% of the picture. At 35% its background took 13% of the edit's
//!   drift; now it keeps the original exactly. The restyle (pair 05) measures 64%, above
//!   `skip_above` (60%). If a restyle ever lands just under the line, the soft blend
//!   already keeps almost all of the edit there, so it looks the same as a skip.
//!
//! The rest held:
//!
//! - **Alignment.** Every FLUX 3 Klein pair lines up with no move, so `align_px` (8) has
//!   plenty of room. The search now only moves the edit when its best shift or zoom scores
//!   at least 0.1 ΔE better than no move (`align::MIN_GAIN`). Without that, the robot pair
//!   (10, put on white) "found" a 6 px shift and a 2% zoom on its flat background, and
//!   pair 01 took a 1 px shift that scored only 0.06 ΔE better. The margin is small on
//!   purpose: these pairs shifted by hand by 3 to 5 px score only 0.13 ΔE or more better
//!   at their true shift, and are still lined up (`a_shifted_real_edit_is_lined_up`).
//! - **CIE76 is good enough.** The unchanged areas score a median ΔE of 0.9 to 2.3, and 90%
//!   of all pixels score under 4.7 on the local edits. Real changes score 50 to 110. The
//!   threshold sat at `min_delta` (6) on every opaque pair but the sign (6.2) and the
//!   restyle (11.3). The gap is wide enough that CIEDE2000, which is much slower per
//!   pixel, would only move the edges of the mask.
//! - **Transparent originals are still skipped.** ComfyUI's image loader drops the alpha,
//!   so the Edit never sees which pixels were see-through and gives back an opaque
//!   picture (pair 10: the robot on white, with the floor shadow back). Blending its RGB
//!   and keeping the original's alpha would cut new content off wherever it reaches into
//!   the see-through area, such as a hat above the head. The user can run remove
//!   background again on the edit.
//!
//! Per Blueprint:
//!
//! - **`flux3-image-klein`** (10 pairs): no shift or zoom; the edit comes back at the
//!   original's size for a 1024 × 1024 original. VAE noise is low (median ΔE 0.9 to 2.3).
//!   It sometimes ignores an instruction (pair 08); that is found as "couldn't find what
//!   changed". It also redraws thin outlines near an edit (the robot's head under its
//!   new hat), which counts as part of the change.
//! - **`ideogram4-6`**: never runs. Its graph ends with `Ideogram46Snapback`, which already
//!   puts back what the edit didn't change against the picture it edited
//!   (`generate::keep_untouched::plan`).
//! - No other Edit Blueprint has pairs yet.

mod align;
mod blend;
mod lab;
mod mask;
pub(crate) mod settings;

pub(crate) use settings::KeepUntouchedParams;

use image::imageops::{self, FilterType};
use image::{DynamicImage, GenericImageView, GrayImage, RgbImage};
use lab::Planes;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Why the pass kept the raw edit instead of blending. Each has the line the user sees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub(crate) enum SkipReason {
    /// The original couldn't be loaded. The host decides this; the pass never returns it.
    OriginalMissing,
    /// The original has see-through pixels (as after remove background).
    Transparent,
    /// The edit's aspect ratio differs from the original's by more than `aspect_tol`.
    ShapeChanged,
    /// The edit only lines up with the original after a shift or zoom bigger than the
    /// alignment check tries.
    Moved,
    /// More than `skip_above` of the picture changed.
    MostChanged,
    /// Less than `nothing_below` of the picture changed.
    NothingFound,
}

impl SkipReason {
    /// The plain line shown in the chip in place of the blend.
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::OriginalMissing => "the original was deleted",
            Self::Transparent => "the picture has a transparent background",
            Self::ShapeChanged => "the shape changed",
            Self::Moved => "the picture moved",
            Self::MostChanged => "most of the picture changed",
            Self::NothingFound => "couldn't find what changed",
        }
    }
}

/// What the pass did with one edit.
#[derive(Debug, Clone)]
pub(crate) enum Outcome {
    /// The edit was blended into the original.
    Applied {
        /// The blended picture, at the original's size.
        image: RgbImage,
        /// The grown, feathered change mask at the original's size (0 keeps the original,
        /// 255 keeps the edit), before the soft blend by size. Where it is 0 and `changed`
        /// is at most `soft_from`, `image` has exactly the original's pixels.
        change_mask: GrayImage,
        /// Share of the picture marked changed (0–1), before growing.
        changed: f32,
        /// Difference score above which a pixel counted as changed.
        threshold: f32,
    },
    /// The pass kept the raw edit.
    Skipped {
        /// Why.
        reason: SkipReason,
    },
}

/// Runs "keep untouched areas" on one edit against the thread's original (spec section 7,
/// steps 2 to 15; step 1, loading, and step 16, recording, are the host's).
///
/// The edit may come back at a different size; it is scaled to the original's. It doesn't
/// look at [`KeepUntouchedParams::on`]: the host only calls it when the pass is on.
pub(crate) fn keep_untouched(
    original: &DynamicImage,
    edit: &DynamicImage,
    p: &KeepUntouchedParams,
) -> Outcome {
    let p = p.sanitized();
    let skip = |reason| Outcome::Skipped { reason };

    // 2. Transparency check.
    if has_transparency(original) {
        return skip(SkipReason::Transparent);
    }

    // 3. Shape check, then the edit at the original's size.
    let (ow, oh) = original.dimensions();
    let (ew, eh) = edit.dimensions();
    if ow == 0 || oh == 0 || ew == 0 || eh == 0 {
        return skip(SkipReason::ShapeChanged);
    }
    let ratio = (ew as f32 / eh as f32) / (ow as f32 / oh as f32);
    if (ratio - 1.0).abs() > p.aspect_tol {
        return skip(SkipReason::ShapeChanged);
    }
    let o_full = original.to_rgb8();
    let e_full = {
        let e = edit.to_rgb8();
        if (ew, eh) == (ow, oh) {
            e
        } else {
            imageops::resize(&e, ow, oh, FilterType::Lanczos3)
        }
    };

    // 4. Small analysis copies.
    let (aw, ah) = analysis_size(ow, oh, p.analysis_px);
    let o_rgb = Planes::from_rgb(&downscale(&o_full, aw, ah));
    let e_rgb = Planes::from_rgb(&downscale(&e_full, aw, ah));
    let mut o_lab = lab::rgb_to_lab(&o_rgb);
    lab::blur(&mut o_lab, p.blur_sigma);
    let mut e_lab = lab::rgb_to_lab(&e_rgb);
    lab::blur(&mut e_lab, p.blur_sigma);

    // 5. Alignment check.
    let found = align::align(&o_lab, &e_lab, &p);
    if found.moved {
        return skip(SkipReason::Moved);
    }
    let t = found.transform;
    // Pixels a shift pushes off the edit's edge have no edit content: they never count as
    // changed and don't feed the colour match.
    let off_edit: Vec<bool> = (0..aw * ah)
        .map(|i| !t.lands_inside((i % aw) as f32, (i / aw) as f32, aw, ah))
        .collect();

    // 6. Colour match, fitted on the pixels the aligned rough pass calls unchanged.
    let e_rgb = e_rgb.warp(&t);
    let mut rough_lab = e_lab.warp(&t);
    rough_lab.add(found.offset);
    let mut rough = lab::delta_e(&o_lab, &rough_lab);
    for (r, off) in rough.iter_mut().zip(&off_edit) {
        if *off {
            *r = f32::INFINITY;
        }
    }
    let matcher = blend::ColourMatch::fit(&o_rgb, &e_rgb, &rough);

    // 7 and 8. Perceptual colour, blur and the difference score.
    let mut e_lab = lab::rgb_to_lab(&matcher.apply_planes(&e_rgb));
    lab::blur(&mut e_lab, p.blur_sigma);
    let scores = lab::delta_e(&o_lab, &e_lab);

    // 9. Remove noise.
    let on_edit: Vec<f32> = scores
        .iter()
        .zip(&off_edit)
        .filter(|(_, off)| !**off)
        .map(|(s, _)| *s)
        .collect();
    let threshold = mask::threshold(&on_edit, &p);
    let mut changed_px: Vec<bool> = scores
        .iter()
        .zip(&off_edit)
        .map(|(s, off)| !off && *s > threshold)
        .collect();

    // 10. Clean.
    let total = aw * ah;
    let min_area = (p.min_blob * total as f32).ceil() as usize;
    mask::clean(&mut changed_px, aw, ah, min_area);

    // 11 and 12. Measure, then the skip rules.
    let changed = changed_px.iter().filter(|c| **c).count() as f32 / total as f32;
    if changed > p.skip_above {
        return skip(SkipReason::MostChanged);
    }
    if changed < p.nothing_below {
        return skip(SkipReason::NothingFound);
    }

    // 13. Grow and feather, then up to full size.
    let short = aw.min(ah) as f32;
    let m = mask::grow_and_feather(&changed_px, aw, ah, p.grow * short, p.feather * short);
    let change_mask = blend::upsample_mask(&m, aw, ah, ow, oh);

    // 14. Soft blend by size.
    let strength = blend::soft_strength(changed, p.soft_from, p.skip_above);
    let blend_mask = blend::soften(&change_mask, strength);

    // 15. Composite at full size.
    let e_full = if t.is_identity() {
        e_full
    } else {
        let full = t.scaled(ow as f32 / aw as f32, oh as f32 / ah as f32);
        blend::warp_rgb(&e_full, &full)
    };
    let matcher = p.match_output.then_some(&matcher);
    let image = blend::composite(&o_full, &e_full, &blend_mask, matcher);
    Outcome::Applied {
        image,
        change_mask,
        changed,
        threshold,
    }
}

/// Whether the picture has an alpha channel with any pixel that isn't fully solid.
fn has_transparency(img: &DynamicImage) -> bool {
    if !img.color().has_alpha() {
        return false;
    }
    match img {
        DynamicImage::ImageRgba8(buf) => buf.pixels().any(|p| p.0[3] < u8::MAX),
        DynamicImage::ImageLumaA8(buf) => buf.pixels().any(|p| p.0[1] < u8::MAX),
        DynamicImage::ImageRgba16(buf) => buf.pixels().any(|p| p.0[3] < u16::MAX),
        DynamicImage::ImageLumaA16(buf) => buf.pixels().any(|p| p.0[1] < u16::MAX),
        other => other.to_rgba8().pixels().any(|p| p.0[3] < u8::MAX),
    }
}

/// The analysis size: the original scaled so its long edge is `analysis_px`, or its own size
/// when it is already smaller.
fn analysis_size(w: u32, h: u32, analysis_px: u32) -> (usize, usize) {
    let long = w.max(h);
    if long <= analysis_px {
        return (w as usize, h as usize);
    }
    let scale = analysis_px as f32 / long as f32;
    let fit = |v: u32| ((v as f32 * scale).round() as usize).max(1);
    (fit(w), fit(h))
}

/// `img` at `w` × `h` with an averaging filter, or itself when already that size.
fn downscale(img: &RgbImage, w: usize, h: usize) -> RgbImage {
    if (img.width() as usize, img.height() as usize) == (w, h) {
        return img.clone();
    }
    imageops::resize(img, w as u32, h as u32, FilterType::Triangle)
}

/// The middle value (the upper middle for an even count), found in place; 0 when empty.
fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let mid = values.len() / 2;
    let (_, m, _) = values.select_nth_unstable_by(mid, f32::total_cmp);
    *m
}

#[cfg(test)]
mod tests;
