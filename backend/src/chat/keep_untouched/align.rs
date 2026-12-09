//! Step 5: the alignment check. Some edit models shift or zoom the picture slightly, which
//! would mark every edge as changed. This finds the small shift and zoom that line the edit
//! up with the original best, and tells a real move apart from a picture that just changed
//! a lot.

use super::lab::Planes;
use super::median;
use super::settings::KeepUntouchedParams;

/// About how many pixels each alignment score looks at. A sparse grid is plenty for a median.
const LOCAL_SAMPLES: usize = 20_000;
/// Zoom steps tried by the local search, no zoom first so it wins ties.
const LOCAL_SCALES: [f32; 5] = [1.0, 0.99, 1.01, 0.98, 1.02];
/// Zoom step of the refining pass around the best local candidate.
const REFINE_SCALE: f32 = 0.005;
/// Furthest zoom the local search reaches, either way.
const LOCAL_ZOOM: f32 = 0.025;
/// Long edge of the coarse copy used to look for a move bigger than `align_px`.
const COARSE_PX: usize = 128;
/// How far the move search reaches, as a share of each side.
const WIDE_SHARE: f32 = 0.2;
/// Zoom steps tried by the move search, no zoom first.
const WIDE_SCALES: [f32; 5] = [1.0, 0.95, 1.05, 0.9, 1.1];
/// About how many pixels each move-search score looks at.
const WIDE_SAMPLES: usize = 4_000;
/// How much lower the best shift or zoom must score than no move before the local search
/// moves the edit, in ΔE.
///
/// On a picture that is mostly flat, such as a mascot on plain white, the median score is
/// mostly the flat area's noise whatever the shift, so without a margin a shift or zoom
/// that wins by a sliver is kept. The real robot pair (`fixtures/flux3-image-klein/10`, put
/// on white) picked a 6 px shift and a 2% zoom over no move, scoring 0.23 against 0.29,
/// and the moved edit then marked the whole robot's outline as changed.
///
/// It has to stay small. The median moves little even for a real shift, because blurred
/// smooth areas barely change when shifted, while every edge does. The real FLUX 3 Klein
/// edits shifted by hand score only 0.13 to 2.7 better at their true 3 to 5 px shift than
/// at no move (0.13 is the calm sea of pair 09), and 0.04 to 0.3 at a 1 px shift. So a
/// 1 px shift on a smooth picture is still missed, but a few pixels are found.
///
/// The margin is only against no move, never between two moves: a margin between moves
/// stops the search short of the true shift, and a pixel short marks every edge as changed.
const MIN_GAIN: f32 = 0.1;

/// A small shift and zoom that maps a pixel of the original to where the same content sits in
/// the edit. Shifts are in pixels of the picture it was found on; the zoom is around the
/// centre (above 1 means the edit's content is bigger).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Transform {
    /// Shift to the right.
    pub dx: f32,
    /// Shift down.
    pub dy: f32,
    /// Zoom around the centre.
    pub scale: f32,
}

impl Transform {
    /// No shift and no zoom.
    pub(super) const IDENTITY: Self = Self {
        dx: 0.0,
        dy: 0.0,
        scale: 1.0,
    };

    /// Whether this moves nothing.
    pub(super) fn is_identity(&self) -> bool {
        *self == Self::IDENTITY
    }

    /// Where the original's pixel `(x, y)` sits in a `w` × `h` edit (pixel centres on whole
    /// numbers).
    pub(super) fn source(&self, x: f32, y: f32, w: usize, h: usize) -> (f32, f32) {
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        (
            (x + 0.5 - cx) * self.scale + cx + self.dx - 0.5,
            (y + 0.5 - cy) * self.scale + cy + self.dy - 0.5,
        )
    }

    /// Whether the original's pixel `(x, y)` lands inside a `w` × `h` edit. After a shift,
    /// pixels along one side land outside: the edit has nothing to say about them.
    pub(super) fn lands_inside(&self, x: f32, y: f32, w: usize, h: usize) -> bool {
        let (sx, sy) = self.source(x, y, w, h);
        (0.0..=(w - 1) as f32).contains(&sx) && (0.0..=(h - 1) as f32).contains(&sy)
    }

    /// The same move on a picture `fx` times wider and `fy` times taller.
    pub(super) fn scaled(&self, fx: f32, fy: f32) -> Self {
        Self {
            dx: self.dx * fx,
            dy: self.dy * fy,
            scale: self.scale,
        }
    }
}

/// What the alignment check found.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Alignment {
    /// The best shift and zoom within `align_px`.
    pub transform: Transform,
    /// What to add to the edit's Lab channels so its typical colour matches the original's
    /// (per channel, the median difference at the best candidate), so an overall brightness
    /// shift doesn't hide the alignment.
    pub offset: [f32; 3],
    /// Median difference score of the best candidate.
    pub score: f32,
    /// The picture moved: even the best candidate is above `align_max`, and a bigger shift or
    /// zoom brings the edit within `align_max`.
    pub moved: bool,
}

/// Runs the alignment check on the blurred Lab analysis copies of the original and the edit.
///
/// It tries every shift up to ±`align_px` (in steps of 2, then ±1 around the best) and zooms
/// of up to ±2.5%, and keeps the one with the lowest median difference score. When even that
/// one is above `align_max`, the edit either moved further or changed over most of the
/// picture; a coarse search over shifts up to a fifth of each side and zooms up to ±10% tells
/// the two apart. Only a candidate outside the local window that brings the score under
/// `align_max` counts as a move, so a restyle is left to the "most of the picture changed"
/// rule instead.
pub(super) fn align(o: &Planes, e: &Planes, p: &KeepUntouchedParams) -> Alignment {
    let a = p.align_px as i32;
    let reach = (a as f32, a as f32, LOCAL_ZOOM);
    let mut search = Search::new(o, e, [0.0; 3], LOCAL_SAMPLES, reach);
    search.refit_offset();
    for scale in LOCAL_SCALES {
        for dy in (-a..=a).step_by(2) {
            for dx in (-a..=a).step_by(2) {
                search.consider(Transform {
                    dx: dx as f32,
                    dy: dy as f32,
                    scale,
                });
            }
        }
    }
    search.refine(1.0, REFINE_SCALE);
    search.refit_offset();
    search.refine(1.0, REFINE_SCALE);
    search.prefer_no_move();
    let (transform, score) = search.best;
    let offset = search.offset;
    let moved = score > p.align_max && moved_further(o, e, offset, p);
    Alignment {
        transform,
        offset,
        score,
        moved,
    }
}

/// The coarse move search: whether a shift or zoom outside the local window brings the
/// median difference score under `align_max`.
fn moved_further(o: &Planes, e: &Planes, offset: [f32; 3], p: &KeepUntouchedParams) -> bool {
    let q = o.w.max(o.h).div_ceil(COARSE_PX).max(1);
    let (oc, ec) = (box_down(o, q), box_down(e, q));
    let rx = (oc.w as f32 * WIDE_SHARE).ceil() as i32;
    let ry = (oc.h as f32 * WIDE_SHARE).ceil() as i32;
    let zoom = WIDE_SCALES[4] - 1.0;
    let mut search = Search::new(&oc, &ec, offset, WIDE_SAMPLES, (rx as f32, ry as f32, zoom));
    for scale in WIDE_SCALES {
        for dy in (-ry..=ry).step_by(2) {
            for dx in (-rx..=rx).step_by(2) {
                search.consider(Transform {
                    dx: dx as f32,
                    dy: dy as f32,
                    scale,
                });
            }
        }
    }
    search.refit_offset();
    search.refine(1.0, 0.0);
    let (t, score) = search.best;
    let shift = t.dx.abs().max(t.dy.abs()) * q as f32;
    let outside = shift > p.align_px as f32 + 0.5 || (t.scale - 1.0).abs() > LOCAL_ZOOM + 1e-4;
    outside && score <= p.align_max
}

/// A running search for the candidate with the lowest median difference score.
struct Search<'a> {
    o: &'a Planes,
    e: &'a Planes,
    offset: [f32; 3],
    step: usize,
    /// Largest shift right or left, largest shift up or down, and largest zoom either way.
    reach: (f32, f32, f32),
    buf: Vec<f32>,
    best: (Transform, f32),
}

impl<'a> Search<'a> {
    /// A search that starts from no move, scoring about `samples` pixels per candidate and
    /// never looking past `reach` (see [`Search::reach`]).
    fn new(
        o: &'a Planes,
        e: &'a Planes,
        offset: [f32; 3],
        samples: usize,
        reach: (f32, f32, f32),
    ) -> Self {
        let step = ((o.len() as f32 / samples as f32).sqrt().ceil() as usize).max(1);
        let mut search = Self {
            o,
            e,
            offset,
            step,
            reach,
            buf: Vec::new(),
            best: (Transform::IDENTITY, f32::INFINITY),
        };
        search.best.1 = search.score(&Transform::IDENTITY);
        search
    }

    /// Re-measures the colour offset at the best candidate (per channel, the median of the
    /// original minus the edit over the grid) and rescores that candidate with it.
    fn refit_offset(&mut self) {
        let (o, e, t) = (self.o, self.e, self.best.0);
        let mut diffs = [Vec::new(), Vec::new(), Vec::new()];
        for y in (self.step / 2..o.h).step_by(self.step) {
            for x in (self.step / 2..o.w).step_by(self.step) {
                let (sx, sy) = t.source(x as f32, y as f32, e.w, e.h);
                if let Some(v) = e.sample(sx, sy) {
                    for (c, d) in diffs.iter_mut().enumerate() {
                        d.push(o.c[c][y * o.w + x] - v[c]);
                    }
                }
            }
        }
        for (off, d) in self.offset.iter_mut().zip(&mut diffs) {
            *off = median(d);
        }
        self.best.1 = self.score(&t);
    }

    /// Keeps `t` when it is within reach and scores clearly better than the best so far.
    fn consider(&mut self, t: Transform) {
        let (rx, ry, zoom) = self.reach;
        if t.dx.abs() > rx + 1e-4 || t.dy.abs() > ry + 1e-4 || (t.scale - 1.0).abs() > zoom + 1e-4 {
            return;
        }
        let s = self.score(&t);
        if s < self.best.1 - 1e-4 {
            self.best = (t, s);
        }
    }

    /// Goes back to no move unless the best candidate scores at least [`MIN_GAIN`] lower,
    /// so noise on a mostly flat picture can't move the edit.
    fn prefer_no_move(&mut self) {
        if self.best.0.is_identity() {
            return;
        }
        let still = self.score(&Transform::IDENTITY);
        if still < self.best.1 + MIN_GAIN {
            self.best = (Transform::IDENTITY, still);
            self.refit_offset();
        }
    }

    /// Tries the neighbours of the best candidate: `shift` each way and `scale` each way.
    fn refine(&mut self, shift: f32, scale: f32) {
        let centre = self.best.0;
        for ds in [0.0, -scale, scale] {
            for dy in [0.0, -shift, shift] {
                for dx in [0.0, -shift, shift] {
                    self.consider(Transform {
                        dx: centre.dx + dx,
                        dy: centre.dy + dy,
                        scale: centre.scale + ds,
                    });
                }
            }
        }
    }

    /// Median difference score of `t` over a grid of pixels. Pixels that `t` maps outside the
    /// edit don't count; a candidate that loses more than half the grid scores infinity.
    fn score(&mut self, t: &Transform) -> f32 {
        let (o, e) = (self.o, self.e);
        self.buf.clear();
        let mut total = 0usize;
        for y in (self.step / 2..o.h).step_by(self.step) {
            for x in (self.step / 2..o.w).step_by(self.step) {
                total += 1;
                let (sx, sy) = t.source(x as f32, y as f32, e.w, e.h);
                let Some(v) = e.sample(sx, sy) else {
                    continue;
                };
                let i = y * o.w + x;
                let dl = o.c[0][i] - v[0] - self.offset[0];
                let da = o.c[1][i] - v[1] - self.offset[1];
                let db = o.c[2][i] - v[2] - self.offset[2];
                self.buf.push((dl * dl + da * da + db * db).sqrt());
            }
        }
        if self.buf.is_empty() || self.buf.len() * 2 < total {
            return f32::INFINITY;
        }
        median(&mut self.buf)
    }
}

/// The picture shrunk by a whole factor `q`, each new pixel the average of a `q` × `q` block.
fn box_down(p: &Planes, q: usize) -> Planes {
    if q <= 1 {
        return p.clone();
    }
    let (w, h) = ((p.w / q).max(1), (p.h / q).max(1));
    let mut c = [vec![0.0; w * h], vec![0.0; w * h], vec![0.0; w * h]];
    for (out, src) in c.iter_mut().zip(&p.c) {
        for y in 0..h {
            for x in 0..w {
                let mut acc = 0.0;
                let mut n = 0.0;
                for sy in y * q..((y + 1) * q).min(p.h) {
                    for sx in x * q..((x + 1) * q).min(p.w) {
                        acc += src[sy * p.w + sx];
                        n += 1.0;
                    }
                }
                out[y * w + x] = acc / n;
            }
        }
    }
    Planes { w, h, c }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A textured Lab-like picture, with its content moved by `(sx, sy)`.
    fn pattern(w: usize, h: usize, sx: f32, sy: f32) -> Planes {
        let mut c = [Vec::new(), Vec::new(), Vec::new()];
        for y in 0..h {
            for x in 0..w {
                let (x, y) = (x as f32 - sx, y as f32 - sy);
                c[0].push(50.0 + 30.0 * (x * 0.13 + y * 0.04).sin());
                c[1].push(30.0 * (y * 0.11 - x * 0.06).sin());
                c[2].push(30.0 * ((x + y) * 0.08).sin());
            }
        }
        Planes { w, h, c }
    }

    #[test]
    fn identical_pictures_stay_put() {
        let o = pattern(160, 120, 0.0, 0.0);
        let found = align(&o, &o, &KeepUntouchedParams::default());
        assert_eq!(found.transform, Transform::IDENTITY);
        assert!(found.score < 1e-3);
        assert!(!found.moved);
    }

    #[test]
    fn a_small_shift_is_found() {
        let o = pattern(160, 120, 0.0, 0.0);
        let e = pattern(160, 120, 5.0, -3.0);
        let found = align(&o, &e, &KeepUntouchedParams::default());
        assert_eq!(found.transform.dx, 5.0);
        assert_eq!(found.transform.dy, -3.0);
        assert!(found.score < 0.5);
        assert!(!found.moved);
    }

    #[test]
    fn a_big_shift_counts_as_moved() {
        let o = pattern(160, 120, 0.0, 0.0);
        let e = pattern(160, 120, 25.0, 0.0);
        let found = align(&o, &e, &KeepUntouchedParams::default());
        assert!(found.score > 8.0);
        assert!(found.moved);
    }

    #[test]
    fn the_local_search_stays_within_align_px() {
        let o = pattern(160, 120, 0.0, 0.0);
        let mut e = pattern(160, 120, 0.0, 0.0);
        e.c.rotate_left(1);
        let p = KeepUntouchedParams::default();
        let t = align(&o, &e, &p).transform;
        assert!(t.dx.abs() <= p.align_px as f32 && t.dy.abs() <= p.align_px as f32);
        assert!((t.scale - 1.0).abs() <= LOCAL_ZOOM + 1e-4);
    }

    #[test]
    fn a_mostly_flat_picture_isnt_moved_by_its_noise() {
        // A small textured patch on flat white, with different faint noise in each copy:
        // every shift scores about the same, and none should win on noise alone.
        let flat = |seed: u64| {
            let (w, h) = (160, 120);
            let detail = pattern(w, h, 0.0, 0.0);
            let mut state = seed;
            let mut noise = move || {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                (state % 1001) as f32 / 1000.0 - 0.5
            };
            let mut c = [Vec::new(), Vec::new(), Vec::new()];
            for y in 0..h {
                for x in 0..w {
                    let i = y * w + x;
                    let patch = (60..100).contains(&x) && (40..80).contains(&y);
                    for (ch, plane) in c.iter_mut().enumerate() {
                        let base = if patch {
                            detail.c[ch][i]
                        } else if ch == 0 {
                            98.0
                        } else {
                            0.0
                        };
                        plane.push(base + 0.6 * noise());
                    }
                }
            }
            Planes { w, h, c }
        };
        let found = align(&flat(1), &flat(2), &KeepUntouchedParams::default());
        assert_eq!(found.transform, Transform::IDENTITY);
        assert!(!found.moved);
    }

    #[test]
    fn an_overall_colour_shift_doesnt_hide_the_alignment() {
        let o = pattern(160, 120, 0.0, 0.0);
        let mut e = pattern(160, 120, 0.0, 0.0);
        e.add([12.0, -5.0, 4.0]);
        let found = align(&o, &e, &KeepUntouchedParams::default());
        assert_eq!(found.transform, Transform::IDENTITY);
        assert!(found.score < 0.5);
    }

    #[test]
    fn transform_scales_with_the_picture() {
        let t = Transform {
            dx: 2.0,
            dy: -1.0,
            scale: 1.01,
        };
        let big = t.scaled(4.0, 4.0);
        let (x, y) = t.source(10.0, 20.0, 100, 80);
        let (bx, by) = big.source(10.0 * 4.0 + 1.5, 20.0 * 4.0 + 1.5, 400, 320);
        assert!((bx - (x * 4.0 + 1.5)).abs() < 1e-3);
        assert!((by - (y * 4.0 + 1.5)).abs() < 1e-3);
    }
}
