//! The pass's tuning values (spec section 7, "Values to tune"), with their defaults. The
//! defaults started as the spec's and were tuned on the real edit pairs in `fixtures/`
//! (#406); the module doc of [`super`] says what changed and why.
//!
//! [`KeepUntouchedParams`] rides on a chat Edit job's params next to `blueprintId`
//! (`GenerateParams::keep_untouched`), never in `values`, and the agent tools fill it from
//! the thread's settings (#405).

use serde::{Deserialize, Serialize};
use specta::Type;

/// How "keep untouched areas" runs for one Edit. Every field has a default, so a stored
/// object with missing keys reads back with the defaults.
///
/// Distances and sizes are in pixels of the analysis copy (the picture scaled so its long
/// edge is [`analysis_px`](Self::analysis_px)), or a share of it where the name says so.
/// Colour difference scores are CIE76 ΔE (about 2.3 is the smallest difference people see).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", default)]
pub struct KeepUntouchedParams {
    /// Whether the pass runs at all. The host reads it; [`super::keep_untouched`] doesn't.
    pub on: bool,
    /// Long edge of the analysis copy, in pixels. Default: 1024.
    pub analysis_px: u32,
    /// Largest aspect-ratio difference (a share, 0.02 = 2%) before the pass skips as "the
    /// shape changed". Default: 2%.
    pub aspect_tol: f32,
    /// Largest shift tried by the alignment search, each way. Default: 8.
    pub align_px: u32,
    /// Largest median difference score the best alignment may have. Above it, the pass skips
    /// as "the picture moved" when a bigger shift fits, and no score above it is ever treated
    /// as noise. Default: 8.
    pub align_max: f32,
    /// Blur applied to both pictures before comparing, so fine texture and VAE noise don't
    /// count. Default: 1.5 px.
    pub blur_sigma: f32,
    /// Smallest difference score that can count as changed. Default: 6.
    pub min_delta: f32,
    /// How many spreads above the noise median a score must be to count as changed.
    /// Default: 3.
    pub k: f32,
    /// Changed specks and unchanged holes smaller than this share of the picture are dropped
    /// or filled. Default: 0.1%.
    pub min_blob: f32,
    /// How far the change mask grows to catch shadows and reflections, as a share of the
    /// short edge. Default: 1.5%.
    pub grow: f32,
    /// Width of the mask's soft edge, as a share of the short edge. Default: half of `grow`.
    pub feather: f32,
    /// Changed share up to which the blend works at full strength. Default: 45% (the spec
    /// started at 35%, but a real jacket recolour covered 41% of the picture).
    pub soft_from: f32,
    /// Changed share above which the pass skips as "most of the picture changed".
    /// Default: 60%.
    pub skip_above: f32,
    /// Changed share below which the pass skips as "couldn't find what changed". Default:
    /// 0.1%, the same as `min_blob`, so any change that survives cleaning counts (the spec
    /// started at 0.2%, which skipped a real small boat at 0.16%).
    pub nothing_below: f32,
    /// Also apply the colour match to the edit's kept pixels, so there's no visible seam.
    /// Default: on.
    pub match_output: bool,
}

impl Default for KeepUntouchedParams {
    fn default() -> Self {
        Self {
            on: true,
            analysis_px: 1024,
            aspect_tol: 0.02,
            align_px: 8,
            align_max: 8.0,
            blur_sigma: 1.5,
            min_delta: 6.0,
            k: 3.0,
            min_blob: 0.001,
            grow: 0.015,
            feather: 0.0075,
            soft_from: 0.45,
            skip_above: 0.60,
            nothing_below: 0.001,
            match_output: true,
        }
    }
}

impl KeepUntouchedParams {
    /// A copy with every value pulled into a range the pass can work with. The values come
    /// from stored thread settings, so a NaN, a negative or a huge number must not break it.
    pub(crate) fn sanitized(&self) -> Self {
        let d = Self::default();
        Self {
            on: self.on,
            analysis_px: self.analysis_px.clamp(64, 4096),
            aspect_tol: finite_in(self.aspect_tol, 0.0, 0.5, d.aspect_tol),
            align_px: self.align_px.min(64),
            align_max: finite_in(self.align_max, 0.0, 100.0, d.align_max),
            blur_sigma: finite_in(self.blur_sigma, 0.0, 10.0, d.blur_sigma),
            min_delta: finite_in(self.min_delta, 0.0, 100.0, d.min_delta),
            k: finite_in(self.k, 0.0, 100.0, d.k),
            min_blob: finite_in(self.min_blob, 0.0, 1.0, d.min_blob),
            grow: finite_in(self.grow, 0.0, 0.25, d.grow),
            feather: finite_in(self.feather, 0.0, 0.25, d.feather),
            soft_from: finite_in(self.soft_from, 0.0, 1.0, d.soft_from),
            skip_above: finite_in(self.skip_above, 0.0, 1.0, d.skip_above),
            nothing_below: finite_in(self.nothing_below, 0.0, 1.0, d.nothing_below),
            match_output: self.match_output,
        }
    }
}

/// `v` clamped to `lo..=hi`, or `default` when it isn't a number.
fn finite_in(v: f32, lo: f32, hi: f32, default: f32) -> f32 {
    if v.is_finite() {
        v.clamp(lo, hi)
    } else {
        default
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_tuned_values() {
        let p = KeepUntouchedParams::default();
        assert!(p.on);
        assert_eq!(p.analysis_px, 1024);
        assert_eq!(p.aspect_tol, 0.02);
        assert_eq!(p.align_px, 8);
        assert_eq!(p.align_max, 8.0);
        assert_eq!(p.blur_sigma, 1.5);
        assert_eq!(p.min_delta, 6.0);
        assert_eq!(p.k, 3.0);
        assert_eq!(p.min_blob, 0.001);
        assert_eq!(p.grow, 0.015);
        assert_eq!(p.feather, p.grow / 2.0);
        assert_eq!(p.soft_from, 0.45);
        assert_eq!(p.skip_above, 0.60);
        assert_eq!(p.nothing_below, 0.001);
        assert_eq!(p.nothing_below, p.min_blob);
        assert!(p.match_output);
    }

    #[test]
    fn reads_camel_case_and_fills_missing_keys() {
        let p: KeepUntouchedParams =
            serde_json::from_str(r#"{"on":false,"analysisPx":512,"skipAbove":0.5}"#).unwrap();
        assert!(!p.on);
        assert_eq!(p.analysis_px, 512);
        assert_eq!(p.skip_above, 0.5);
        assert_eq!(p.min_delta, 6.0);
        let json = serde_json::to_value(KeepUntouchedParams::default()).unwrap();
        assert_eq!(json["matchOutput"], true);
        assert_eq!(json["alignMax"], 8.0);
    }

    #[test]
    fn sanitized_pulls_bad_values_into_range() {
        let p = KeepUntouchedParams {
            analysis_px: 0,
            blur_sigma: f32::NAN,
            min_blob: -1.0,
            skip_above: 7.0,
            align_px: 10_000,
            ..KeepUntouchedParams::default()
        }
        .sanitized();
        assert_eq!(p.analysis_px, 64);
        assert_eq!(p.blur_sigma, 1.5);
        assert_eq!(p.min_blob, 0.0);
        assert_eq!(p.skip_above, 1.0);
        assert_eq!(p.align_px, 64);
    }
}
