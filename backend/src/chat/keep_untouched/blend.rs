//! Steps 6, 14 and 15: the colour match, the soft blend by size, and the full-size
//! composite.

use super::align::Transform;
use super::lab::Planes;
use super::median;
use image::{GrayImage, Luma, Rgb, RgbImage};

/// Limits on the colour match's contrast change, so a nearly flat picture can't blow up.
const GAIN_RANGE: (f32, f32) = (0.5, 2.0);

/// Step 6: a per-channel brightness and contrast change that makes the edit's unchanged
/// pixels look like the original's (`value × gain + offset`, on 0–255 RGB).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ColourMatch {
    /// Contrast change per channel.
    pub gain: [f32; 3],
    /// Brightness change per channel, after the gain.
    pub offset: [f32; 3],
}

impl ColourMatch {
    /// Fits the match on the pixels that look unchanged on a first rough pass: those whose
    /// rough difference score is at most the median score. Each channel's average and spread
    /// in the edit are mapped onto the original's.
    pub(super) fn fit(o: &Planes, e: &Planes, rough: &[f32]) -> Self {
        let mut sorted = rough.to_vec();
        let cut = median(&mut sorted);
        let mut sums = [[0.0f64; 4]; 3];
        let mut n = 0.0f64;
        for (i, r) in rough.iter().enumerate() {
            if *r > cut {
                continue;
            }
            n += 1.0;
            for (c, s) in sums.iter_mut().enumerate() {
                let (a, b) = (f64::from(o.c[c][i]), f64::from(e.c[c][i]));
                s[0] += a;
                s[1] += a * a;
                s[2] += b;
                s[3] += b * b;
            }
        }
        let mut out = Self {
            gain: [1.0; 3],
            offset: [0.0; 3],
        };
        if n < 1.0 {
            return out;
        }
        for (c, s) in sums.iter().enumerate() {
            let (mean_o, mean_e) = (s[0] / n, s[2] / n);
            let sd_o = (s[1] / n - mean_o * mean_o).max(0.0).sqrt();
            let sd_e = (s[3] / n - mean_e * mean_e).max(0.0).sqrt();
            let gain = if sd_e > 1e-3 {
                ((sd_o / sd_e) as f32).clamp(GAIN_RANGE.0, GAIN_RANGE.1)
            } else {
                1.0
            };
            out.gain[c] = gain;
            out.offset[c] = mean_o as f32 - gain * mean_e as f32;
        }
        out
    }

    /// One channel value after the match, kept within 0–255.
    pub(super) fn apply(&self, channel: usize, v: f32) -> f32 {
        (v * self.gain[channel] + self.offset[channel]).clamp(0.0, 255.0)
    }

    /// The planes after the match.
    pub(super) fn apply_planes(&self, p: &Planes) -> Planes {
        let mut out = p.clone();
        for (c, plane) in out.c.iter_mut().enumerate() {
            for v in plane.iter_mut() {
                *v = self.apply(c, *v);
            }
        }
        out
    }
}

/// Step 14: the blend strength `s` for a changed share. It is 1 up to `soft_from`, 0 from
/// `skip_above`, and falls along a smooth step in between, so the blend fades into "keep the
/// whole edit" (what a skip keeps) with no jump at the skip line.
pub(super) fn soft_strength(changed: f32, soft_from: f32, skip_above: f32) -> f32 {
    if changed <= soft_from {
        1.0
    } else if changed >= skip_above {
        0.0
    } else {
        let t = (changed - soft_from) / (skip_above - soft_from);
        1.0 - t * t * (3.0 - 2.0 * t)
    }
}

/// The final blend mask from the change mask and the strength: `m' = m + (1 − m)(1 − s)`.
/// Where `m` is 0 and `s` is 1, `m'` stays exactly 0.
pub(super) fn soften(mask: &GrayImage, strength: f32) -> GrayImage {
    let keep_edit = 1.0 - strength.clamp(0.0, 1.0);
    let mut out = mask.clone();
    for px in out.pixels_mut() {
        let m = f32::from(px.0[0]) / 255.0;
        px.0[0] = ((m + (1.0 - m) * keep_edit) * 255.0).round() as u8;
    }
    out
}

/// The analysis-size blend mask (0–1) scaled up to `w` × `h` (bilinear) as a grey picture.
/// A full-size pixel is non-zero only if a nearby analysis pixel is.
pub(super) fn upsample_mask(m: &[f32], aw: usize, ah: usize, w: u32, h: u32) -> GrayImage {
    let fx = aw as f32 / w as f32;
    let fy = ah as f32 / h as f32;
    let max_x = (aw - 1) as f32;
    let max_y = (ah - 1) as f32;
    GrayImage::from_fn(w, h, |x, y| {
        let sx = ((x as f32 + 0.5) * fx - 0.5).clamp(0.0, max_x);
        let sy = ((y as f32 + 0.5) * fy - 0.5).clamp(0.0, max_y);
        let (x0, y0) = (sx.floor() as usize, sy.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(aw - 1), (y0 + 1).min(ah - 1));
        let (tx, ty) = (sx - x0 as f32, sy - y0 as f32);
        let top = m[y0 * aw + x0] * (1.0 - tx) + m[y0 * aw + x1] * tx;
        let bottom = m[y1 * aw + x0] * (1.0 - tx) + m[y1 * aw + x1] * tx;
        let v = top * (1.0 - ty) + bottom * ty;
        Luma([(v * 255.0).round().clamp(0.0, 255.0) as u8])
    })
}

/// The edit moved by `t` (bilinear, edges repeat), at its own size.
pub(super) fn warp_rgb(img: &RgbImage, t: &Transform) -> RgbImage {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let max_x = (w - 1) as f32;
    let max_y = (h - 1) as f32;
    RgbImage::from_fn(img.width(), img.height(), |x, y| {
        let (sx, sy) = t.source(x as f32, y as f32, w, h);
        let (sx, sy) = (sx.clamp(0.0, max_x), sy.clamp(0.0, max_y));
        let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
        let (x1, y1) = (
            (x0 + 1).min(img.width() - 1),
            (y0 + 1).min(img.height() - 1),
        );
        let (tx, ty) = (sx - x0 as f32, sy - y0 as f32);
        let (p00, p10) = (img.get_pixel(x0, y0).0, img.get_pixel(x1, y0).0);
        let (p01, p11) = (img.get_pixel(x0, y1).0, img.get_pixel(x1, y1).0);
        let mut out = [0u8; 3];
        for c in 0..3 {
            let top = f32::from(p00[c]) * (1.0 - tx) + f32::from(p10[c]) * tx;
            let bottom = f32::from(p01[c]) * (1.0 - tx) + f32::from(p11[c]) * tx;
            out[c] = (top * (1.0 - ty) + bottom * ty).round().clamp(0.0, 255.0) as u8;
        }
        Rgb(out)
    })
}

/// Step 15: `out = E·m' + O·(1 − m')` at the original's size, in whole 0–255 steps so a pixel
/// with `m'` = 0 is exactly the original's and one with `m'` = 255 is exactly the edit's.
/// `matcher`, when given, recolours the edit's pixels first (`match_output`).
pub(super) fn composite(
    o: &RgbImage,
    e: &RgbImage,
    mask: &GrayImage,
    matcher: Option<&ColourMatch>,
) -> RgbImage {
    let mut out = o.clone();
    for ((dst, ep), mp) in out.pixels_mut().zip(e.pixels()).zip(mask.pixels()) {
        let m = u32::from(mp.0[0]);
        if m == 0 {
            continue;
        }
        for c in 0..3 {
            let ev = match matcher {
                Some(cm) => cm.apply(c, f32::from(ep.0[c])).round() as u32,
                None => u32::from(ep.0[c]),
            };
            let ov = u32::from(dst.0[c]);
            dst.0[c] = ((ev * m + ov * (255 - m) + 127) / 255) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_strength_has_no_jump() {
        let (from, above) = (0.35, 0.60);
        assert_eq!(soft_strength(0.10, from, above), 1.0);
        assert_eq!(soft_strength(from, from, above), 1.0);
        assert_eq!(soft_strength(above, from, above), 0.0);
        assert_eq!(soft_strength(0.9, from, above), 0.0);
        // Falls steadily, with no step bigger than a smooth curve allows.
        let steps = 10_000;
        let mut last = 1.0;
        for i in 0..=steps {
            let changed = i as f32 / steps as f32;
            let s = soft_strength(changed, from, above);
            assert!(s <= last + 1e-6, "rises at {changed}");
            assert!((last - s) < 1.6 / (above - from) / steps as f32 + 1e-5);
            last = s;
        }
        // Right at either line, a hair inside matches the outside.
        assert!((soft_strength(from + 1e-4, from, above) - 1.0).abs() < 1e-3);
        assert!(soft_strength(above - 1e-4, from, above) < 1e-3);
    }

    #[test]
    fn soften_follows_the_formula() {
        let mut mask = GrayImage::new(3, 1);
        mask.put_pixel(1, 0, Luma([128]));
        mask.put_pixel(2, 0, Luma([255]));
        let full = soften(&mask, 1.0);
        assert_eq!(full.as_raw(), mask.as_raw());
        let none = soften(&mask, 0.0);
        assert!(none.pixels().all(|p| p.0[0] == 255));
        let half = soften(&mask, 0.5);
        assert_eq!(half.get_pixel(0, 0).0[0], 128);
        // m = 128/255, m' = m + (1 − m) × 0.5.
        let m = 128.0 / 255.0;
        let want = ((m + (1.0 - m) * 0.5) * 255.0_f32).round() as u8;
        assert_eq!(half.get_pixel(1, 0).0[0], want);
        assert_eq!(half.get_pixel(2, 0).0[0], 255);
    }

    #[test]
    fn composite_is_exact_at_both_ends() {
        let o = RgbImage::from_pixel(3, 1, Rgb([10, 20, 30]));
        let e = RgbImage::from_pixel(3, 1, Rgb([200, 100, 0]));
        let mut mask = GrayImage::new(3, 1);
        mask.put_pixel(1, 0, Luma([255]));
        mask.put_pixel(2, 0, Luma([128]));
        let out = composite(&o, &e, &mask, None);
        assert_eq!(out.get_pixel(0, 0), &Rgb([10, 20, 30]));
        assert_eq!(out.get_pixel(1, 0), &Rgb([200, 100, 0]));
        let mid = out.get_pixel(2, 0).0;
        assert!(mid[0] > 100 && mid[0] < 110);
    }

    #[test]
    fn colour_match_undoes_a_brightness_and_contrast_change() {
        let o = Planes {
            w: 4,
            h: 1,
            c: [
                vec![50.0, 100.0, 150.0, 200.0],
                vec![60.0, 70.0, 80.0, 90.0],
                vec![10.0, 20.0, 30.0, 40.0],
            ],
        };
        let mut e = o.clone();
        for v in &mut e.c[0] {
            *v = *v * 0.8 + 30.0;
        }
        let cm = ColourMatch::fit(&o, &e, &[0.0; 4]);
        let back = cm.apply_planes(&e);
        for (a, b) in back.c[0].iter().zip(&o.c[0]) {
            assert!((a - b).abs() < 1e-3);
        }
        assert!((cm.gain[1] - 1.0).abs() < 1e-5 && cm.offset[1].abs() < 1e-3);
    }

    #[test]
    fn upsample_keeps_zero_areas_zero() {
        let mut m = vec![0.0; 16];
        m[0] = 1.0;
        let up = upsample_mask(&m, 4, 4, 16, 16);
        assert_eq!(up.get_pixel(0, 0).0[0], 255);
        assert_eq!(up.get_pixel(15, 15).0[0], 0);
        assert_eq!(up.get_pixel(8, 8).0[0], 0);
    }
}
