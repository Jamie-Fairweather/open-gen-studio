//! Steps 9 to 13: the noise threshold, cleaning the change mask, and growing and feathering
//! it into a soft blend mask.

use super::median;
use super::settings::KeepUntouchedParams;

/// Turns a median absolute deviation into the spread (standard deviation) of normal noise.
const MAD_TO_SPREAD: f32 = 1.4826;

/// The score above which a pixel counts as changed: the larger of `min_delta` and the noise
/// median + `k` × the noise spread.
///
/// The noise median and spread are measured on the scores at or below `align_max`, the
/// largest score the pass ever treats as noise. Measured over every pixel, the threshold
/// would always sit above the overall median, so no more than half the picture could ever
/// count as changed and `skip_above` could never fire. The spread is the median absolute
/// deviation scaled to a standard deviation, so a few big changes don't inflate it. With no
/// score at or below `align_max`, the threshold is `min_delta`.
pub(super) fn threshold(scores: &[f32], p: &KeepUntouchedParams) -> f32 {
    let mut noise: Vec<f32> = scores
        .iter()
        .copied()
        .filter(|s| *s <= p.align_max)
        .collect();
    if noise.is_empty() {
        return p.min_delta;
    }
    let mid = median(&mut noise);
    let mut deviations: Vec<f32> = noise.iter().map(|s| (s - mid).abs()).collect();
    let spread = median(&mut deviations) * MAD_TO_SPREAD;
    p.min_delta.max(mid + p.k * spread)
}

/// Step 10: drops changed blobs smaller than `min_area` pixels (specks), then fills unchanged
/// holes smaller than `min_area` that don't touch the picture's edge.
///
/// Changed blobs join along edges and corners; holes join along edges only, so a thin
/// diagonal line of changed pixels still closes a hole.
pub(super) fn clean(mask: &mut [bool], w: usize, h: usize, min_area: usize) {
    if min_area <= 1 {
        return;
    }
    for blob in components(mask, w, h, true) {
        if blob.pixels.len() < min_area {
            for i in blob.pixels {
                mask[i] = false;
            }
        }
    }
    for hole in components(mask, w, h, false) {
        if !hole.touches_edge && hole.pixels.len() < min_area {
            for i in hole.pixels {
                mask[i] = true;
            }
        }
    }
}

/// One connected group of pixels with the same mask value.
struct Component {
    pixels: Vec<usize>,
    touches_edge: bool,
}

/// The connected groups of pixels whose value is `value`: 8-connected for changed pixels,
/// 4-connected for unchanged ones.
fn components(mask: &[bool], w: usize, h: usize, value: bool) -> Vec<Component> {
    let diagonal = value;
    let mut seen = vec![false; mask.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..mask.len() {
        if seen[start] || mask[start] != value {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut comp = Component {
            pixels: Vec::new(),
            touches_edge: false,
        };
        while let Some(i) = stack.pop() {
            comp.pixels.push(i);
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            if x == 0 || y == 0 || x as usize == w - 1 || y as usize == h - 1 {
                comp.touches_edge = true;
            }
            for (ox, oy) in [
                (-1, 0),
                (1, 0),
                (0, -1),
                (0, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
                (1, 1),
            ] {
                if !diagonal && ox != 0 && oy != 0 {
                    continue;
                }
                let (nx, ny) = (x + ox, y + oy);
                if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if !seen[j] && mask[j] == value {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        out.push(comp);
    }
    out
}

/// Step 13: grows the change mask by `grow_px` and softens its edge over `feather_px`, as a
/// blend mask from 0 (keep the original) to 1 (keep the edit).
///
/// The soft edge is centred on the grown line: a pixel within `grow_px − feather_px / 2` of a
/// changed pixel is 1, one at `grow_px + feather_px / 2` or further is exactly 0, with a
/// smooth step between. Changed pixels themselves are always 1.
pub(super) fn grow_and_feather(
    mask: &[bool],
    w: usize,
    h: usize,
    grow_px: f32,
    feather_px: f32,
) -> Vec<f32> {
    let dist_sq = distance_squared(mask, w, h);
    let inner = (grow_px - feather_px / 2.0).max(0.0);
    let outer = inner + feather_px;
    dist_sq
        .iter()
        .map(|d2| {
            let d = (*d2 as f32).sqrt();
            if d <= inner {
                1.0
            } else if d >= outer {
                0.0
            } else {
                let t = (d - inner) / feather_px;
                1.0 - t * t * (3.0 - 2.0 * t)
            }
        })
        .collect()
}

/// Squared distance from every pixel to the nearest changed pixel (exact Euclidean distance,
/// Felzenszwalb and Huttenlocher's two-pass method). With no changed pixel, every distance
/// is huge.
fn distance_squared(mask: &[bool], w: usize, h: usize) -> Vec<f64> {
    const FAR: f64 = 1e20;
    let mut grid: Vec<f64> = mask.iter().map(|m| if *m { 0.0 } else { FAR }).collect();
    let n = w.max(h);
    let (mut f, mut d) = (vec![0.0; n], vec![0.0; n]);
    let (mut v, mut z) = (vec![0usize; n], vec![0.0; n + 1]);
    for x in 0..w {
        for y in 0..h {
            f[y] = grid[y * w + x];
        }
        distance_1d(&f[..h], &mut d[..h], &mut v, &mut z);
        for y in 0..h {
            grid[y * w + x] = d[y];
        }
    }
    for y in 0..h {
        f[..w].copy_from_slice(&grid[y * w..(y + 1) * w]);
        distance_1d(&f[..w], &mut d[..w], &mut v, &mut z);
        grid[y * w..(y + 1) * w].copy_from_slice(&d[..w]);
    }
    grid
}

/// One-dimensional squared distance transform of `f` into `d` (the lower envelope of the
/// parabolas rooted at each sample). `v` and `z` are scratch space.
fn distance_1d(f: &[f64], d: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let qf = q as f64;
        loop {
            let p = v[k] as f64;
            let s = ((f[q] + qf * qf) - (f[v[k]] + p * p)) / (2.0 * qf - 2.0 * p);
            if s <= z[k] && k > 0 {
                k -= 1;
            } else {
                k += 1;
                v[k] = q;
                z[k] = s;
                z[k + 1] = f64::INFINITY;
                break;
            }
        }
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate() {
        let qf = q as f64;
        while z[k + 1] < qf {
            k += 1;
        }
        let p = v[k] as f64;
        *out = (qf - p) * (qf - p) + f[v[k]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threshold_follows_the_noise_not_the_change() {
        let p = KeepUntouchedParams::default();
        // Quiet noise: min_delta wins.
        let quiet: Vec<f32> = (0..1000).map(|i| 1.0 + (i % 10) as f32 * 0.1).collect();
        assert_eq!(threshold(&quiet, &p), p.min_delta);
        // Loud noise around 5 with a spread: median + k × spread wins.
        let loud: Vec<f32> = (0..1000).map(|i| 3.0 + (i % 5) as f32).collect();
        let t = threshold(&loud, &p);
        assert!(t > 6.0 && t < 15.0, "{t}");
        // A big change over 70% of the picture doesn't drag the threshold up with it.
        let mut most: Vec<f32> = vec![40.0; 700];
        most.extend(quiet.iter().take(300));
        assert_eq!(threshold(&most, &p), p.min_delta);
        // Nothing that could be noise: min_delta.
        assert_eq!(threshold(&[50.0; 10], &p), p.min_delta);
    }

    #[test]
    fn clean_drops_specks_and_fills_holes() {
        let (w, h) = (20, 20);
        let mut mask = vec![false; w * h];
        // A 10×10 blob with a 2×2 hole, and a lone speck.
        for y in 5..15 {
            for x in 5..15 {
                mask[y * w + x] = true;
            }
        }
        for y in 9..11 {
            for x in 9..11 {
                mask[y * w + x] = false;
            }
        }
        mask[w + 1] = true;
        clean(&mut mask, w, h, 5);
        assert!(!mask[w + 1], "speck dropped");
        assert!(mask[9 * w + 9], "hole filled");
        assert_eq!(mask.iter().filter(|m| **m).count(), 100);
    }

    #[test]
    fn clean_keeps_holes_that_reach_the_edge() {
        let (w, h) = (10, 10);
        let mut mask = vec![true; w * h];
        mask[0] = false;
        clean(&mut mask, w, h, 5);
        assert!(!mask[0]);
    }

    #[test]
    fn distance_transform_is_euclidean() {
        let (w, h) = (9, 7);
        let mut mask = vec![false; w * h];
        mask[3 * w + 4] = true;
        let d = distance_squared(&mask, w, h);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f64 - 4.0, y as f64 - 3.0);
                assert_eq!(d[y * w + x], dx * dx + dy * dy);
            }
        }
    }

    #[test]
    fn grown_mask_is_soft_and_ends_exactly() {
        let (w, h) = (41, 1);
        let mut mask = vec![false; w * h];
        mask[20] = true;
        let m = grow_and_feather(&mask, w, h, 6.0, 4.0);
        // Full inside grow − feather/2, zero from grow + feather/2, falling in between.
        assert_eq!(m[20], 1.0);
        assert_eq!(m[24], 1.0);
        assert!(m[25] < 1.0 && m[25] > 0.5);
        assert!(m[27] > 0.0 && m[27] < 0.5);
        assert_eq!(m[28], 0.0);
        assert_eq!(m[40], 0.0);
        assert!(m[20..].windows(2).all(|p| p[0] >= p[1]));
    }

    #[test]
    fn grown_mask_without_changes_is_empty() {
        let m = grow_and_feather(&[false; 16], 4, 4, 2.0, 1.0);
        assert!(m.iter().all(|v| *v == 0.0));
    }
}
