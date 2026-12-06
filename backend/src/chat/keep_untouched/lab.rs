//! Steps 7 and 8: CIELAB colour, a light blur, and the CIE76 colour difference score (ΔE).
//!
//! CIELAB is a colour space where distances roughly match how different two colours look to
//! people, so a plain distance between two Lab colours (CIE76) is a usable difference score.

use super::align::Transform;
use image::RgbImage;

/// Three `f32` planes of one picture, row by row: RGB (0–255) or CIELAB.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Planes {
    /// Width in pixels.
    pub w: usize,
    /// Height in pixels.
    pub h: usize,
    /// The three channels, each `w * h` long.
    pub c: [Vec<f32>; 3],
}

impl Planes {
    /// The RGB channels of `img` as floats.
    pub(super) fn from_rgb(img: &RgbImage) -> Self {
        let (w, h) = (img.width() as usize, img.height() as usize);
        let mut c = [
            Vec::with_capacity(w * h),
            Vec::with_capacity(w * h),
            Vec::with_capacity(w * h),
        ];
        for px in img.pixels() {
            for (plane, v) in c.iter_mut().zip(px.0) {
                plane.push(f32::from(v));
            }
        }
        Self { w, h, c }
    }

    /// Number of pixels.
    pub(super) fn len(&self) -> usize {
        self.w * self.h
    }

    /// The colour at continuous pixel coordinates (pixel centres sit on whole numbers),
    /// blended from the four nearest pixels; `None` outside the picture.
    pub(super) fn sample(&self, x: f32, y: f32) -> Option<[f32; 3]> {
        let max_x = (self.w - 1) as f32;
        let max_y = (self.h - 1) as f32;
        if !(0.0..=max_x).contains(&x) || !(0.0..=max_y).contains(&y) {
            return None;
        }
        Some(self.sample_clamped(x, y))
    }

    /// Like [`Self::sample`], but a point outside the picture takes the nearest edge colour.
    pub(super) fn sample_clamped(&self, x: f32, y: f32) -> [f32; 3] {
        let x = x.clamp(0.0, (self.w - 1) as f32);
        let y = y.clamp(0.0, (self.h - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let (i00, i10, i01, i11) = (
            y0 * self.w + x0,
            y0 * self.w + x1,
            y1 * self.w + x0,
            y1 * self.w + x1,
        );
        let mut out = [0.0; 3];
        for (o, p) in out.iter_mut().zip(&self.c) {
            let top = p[i00] + (p[i10] - p[i00]) * fx;
            let bottom = p[i01] + (p[i11] - p[i01]) * fx;
            *o = top + (bottom - top) * fy;
        }
        out
    }

    /// The picture moved by `t` (see [`Transform`]), sampled with edge clamping so it keeps
    /// its size.
    pub(super) fn warp(&self, t: &Transform) -> Self {
        if t.is_identity() {
            return self.clone();
        }
        let mut c = [
            Vec::with_capacity(self.len()),
            Vec::with_capacity(self.len()),
            Vec::with_capacity(self.len()),
        ];
        for y in 0..self.h {
            for x in 0..self.w {
                let (sx, sy) = t.source(x as f32, y as f32, self.w, self.h);
                let v = self.sample_clamped(sx, sy);
                for (plane, v) in c.iter_mut().zip(v) {
                    plane.push(v);
                }
            }
        }
        Self {
            w: self.w,
            h: self.h,
            c,
        }
    }

    /// Adds `offset[i]` to every value of channel `i`.
    pub(super) fn add(&mut self, offset: [f32; 3]) {
        for (plane, off) in self.c.iter_mut().zip(offset) {
            for v in plane.iter_mut() {
                *v += off;
            }
        }
    }
}

/// sRGB value (0–255) to linear light, by table.
fn linear_table() -> [f32; 256] {
    let mut table = [0.0; 256];
    for (i, out) in table.iter_mut().enumerate() {
        let v = i as f32 / 255.0;
        *out = if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        };
    }
    table
}

/// RGB planes (0–255, rounded to whole values) to CIELAB, with the D65 white point.
pub(super) fn rgb_to_lab(rgb: &Planes) -> Planes {
    const WHITE: [f32; 3] = [0.950_47, 1.0, 1.088_83];
    const EPS: f32 = 216.0 / 24389.0;
    const KAPPA: f32 = 24389.0 / 27.0;
    let table = linear_table();
    let lin = |v: f32| table[v.round().clamp(0.0, 255.0) as usize];
    let f = |t: f32| {
        if t > EPS {
            t.cbrt()
        } else {
            (KAPPA * t + 16.0) / 116.0
        }
    };
    let n = rgb.len();
    let mut c = [vec![0.0; n], vec![0.0; n], vec![0.0; n]];
    for i in 0..n {
        let (r, g, b) = (lin(rgb.c[0][i]), lin(rgb.c[1][i]), lin(rgb.c[2][i]));
        let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / WHITE[0];
        let y = (0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b) / WHITE[1];
        let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / WHITE[2];
        let (fx, fy, fz) = (f(x), f(y), f(z));
        c[0][i] = 116.0 * fy - 16.0;
        c[1][i] = 500.0 * (fx - fy);
        c[2][i] = 200.0 * (fy - fz);
    }
    Planes {
        w: rgb.w,
        h: rgb.h,
        c,
    }
}

/// Gaussian blur of every plane at `sigma` pixels (edges repeat the last pixel). A `sigma`
/// near zero leaves the planes as they are.
pub(super) fn blur(planes: &mut Planes, sigma: f32) {
    if sigma < 0.1 {
        return;
    }
    let radius = (sigma * 3.0).ceil() as usize;
    let mut kernel: Vec<f32> = (0..=2 * radius)
        .map(|i| {
            let d = i as f32 - radius as f32;
            (-(d * d) / (2.0 * sigma * sigma)).exp()
        })
        .collect();
    let sum: f32 = kernel.iter().sum();
    for k in &mut kernel {
        *k /= sum;
    }
    let (w, h) = (planes.w, planes.h);
    let mut tmp = vec![0.0; w * h];
    for plane in &mut planes.c {
        // Rows into `tmp`, then columns back into the plane.
        for y in 0..h {
            let row = &plane[y * w..(y + 1) * w];
            for x in 0..w {
                let mut acc = 0.0;
                for (i, k) in kernel.iter().enumerate() {
                    let sx = (x + i).saturating_sub(radius).min(w - 1);
                    acc += row[sx] * k;
                }
                tmp[y * w + x] = acc;
            }
        }
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0.0;
                for (i, k) in kernel.iter().enumerate() {
                    let sy = (y + i).saturating_sub(radius).min(h - 1);
                    acc += tmp[sy * w + x] * k;
                }
                plane[y * w + x] = acc;
            }
        }
    }
}

/// CIE76 colour difference per pixel between two Lab pictures of the same size.
pub(super) fn delta_e(a: &Planes, b: &Planes) -> Vec<f32> {
    (0..a.len())
        .map(|i| {
            let dl = a.c[0][i] - b.c[0][i];
            let da = a.c[1][i] - b.c[1][i];
            let db = a.c[2][i] - b.c[2][i];
            (dl * dl + da * da + db * db).sqrt()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn lab_of(rgb: [u8; 3]) -> [f32; 3] {
        let img = RgbImage::from_pixel(1, 1, Rgb(rgb));
        let lab = rgb_to_lab(&Planes::from_rgb(&img));
        [lab.c[0][0], lab.c[1][0], lab.c[2][0]]
    }

    #[test]
    fn known_colours_land_on_their_lab_values() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.1);
        assert!(close(lab_of([255, 255, 255]), [100.0, 0.0, 0.0]));
        assert!(close(lab_of([0, 0, 0]), [0.0, 0.0, 0.0]));
        assert!(close(lab_of([255, 0, 0]), [53.24, 80.09, 67.20]));
        assert!(close(lab_of([0, 0, 255]), [32.30, 79.19, -107.86]));
    }

    #[test]
    fn delta_e_is_the_lab_distance() {
        let mut img = RgbImage::from_pixel(2, 1, Rgb([255, 255, 255]));
        img.put_pixel(1, 0, Rgb([0, 0, 0]));
        let a = rgb_to_lab(&Planes::from_rgb(&img));
        let b = rgb_to_lab(&Planes::from_rgb(&RgbImage::from_pixel(
            2,
            1,
            Rgb([0, 0, 0]),
        )));
        let d = delta_e(&a, &b);
        assert!((d[0] - 100.0).abs() < 0.1);
        assert!(d[1].abs() < 1e-4);
    }

    #[test]
    fn blur_keeps_flat_areas_and_softens_edges() {
        let mut p = Planes {
            w: 9,
            h: 1,
            c: [
                vec![0.0, 0.0, 0.0, 0.0, 100.0, 100.0, 100.0, 100.0, 100.0],
                vec![5.0; 9],
                vec![5.0; 9],
            ],
        };
        blur(&mut p, 1.0);
        assert!(p.c[1].iter().all(|v| (v - 5.0).abs() < 1e-4));
        assert!(p.c[0][3] > 0.0 && p.c[0][4] < 100.0);
        assert!(p.c[0].windows(2).all(|w| w[0] <= w[1] + 1e-4));
    }
}
