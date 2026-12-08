//! The aspect ratios `generate_image` makes (#450): the ratios and everyday words the model
//! may send, the width × height each ratio gets on a Blueprint, and the check that a
//! finished picture has the ratio it was asked for.
//!
//! # Ratios and words
//!
//! [`ASPECTS`] are the ratios people ask for: 1:1, 16:9, 9:16, 4:3, 3:4, 3:2, 2:3, 21:9 and
//! 9:21, all of them in Image mode's aspect list (`frontend/lib/image-size.ts`).
//! [`Aspect::from_text`] reads a ratio however it is written (`16:9`, `16x9`, `16 / 9`,
//! `32:18`) and the words in [`WORDS`] (landscape, widescreen, phone wallpaper, cinematic).
//!
//! # Ratio to size
//!
//! Image mode turns an aspect and a side length into a size that keeps side² pixels, with
//! each side rounded to the Blueprint's grid (its `size_caps.step`: 16 px for most, 32 for
//! Qwen Image 2.1, 64 for the SDXL family), and fits it to the Blueprint's size limits and
//! caps (`sizeFromAspectAndSide` and `nearestFittingSideLength`). [`size_for_aspect`] keeps
//! the same grid, limits and caps, takes the Blueprint's default size as the area, and makes
//! one change: it lands on the exact ratio. Rounding each side on its own makes 16:9 at
//! 1024 × 1024 into 1360 × 768, which isn't quite 16:9; Chat picks the size on the 16 px
//! grid that is exactly 16:9 and nearest the area (1280 × 720), as long as its area is
//! within [`AREA_SLACK`] of the default's. Only when none is (16:9 on a 512 px Blueprint, or
//! on SDXL's 64 px grid) does it fall back to Image mode's rounding, which keeps the width
//! within half a step of the ratio: 1344 × 768 on SDXL, its own training bucket. A default
//! that already has the ratio is kept as it is, so a square on Qwen Image 2512's
//! 1328 × 1328 stays 1328 × 1328 rather than rounding to 1344.
//!
//! On a 1024 × 1024 Blueprint with a 16 px grid: 1:1 1024 × 1024, 16:9 1280 × 720, 4:3
//! 1152 × 864, 3:2 1248 × 832, 21:9 1568 × 672, and each tall ratio the same turned on its
//! side.

use super::host::BlueprintSize;
use crate::recipe::{SizeCaps, SIZE_CAP_STEPS};
use std::fmt;

/// The coarsest grid a Blueprint may use (SDXL's 64 px buckets): a size on it is within
/// half of it of its ratio.
const COARSEST_STEP: u32 = SIZE_CAP_STEPS[SIZE_CAP_STEPS.len() - 1];

/// How far an exact-ratio size's area may be from the Blueprint's default area, either way:
/// a quarter more or a fifth less.
pub(crate) const AREA_SLACK: f64 = 1.25;

/// How far a picture's width may be from its ratio's, as a share of it, and still have the
/// ratio ([`Aspect::matches`]). Image mode's rounding is about 1% off on a 16 px grid, and
/// up to about 4% on SDXL's 64 px buckets (3:4 is its 896 × 1152 bucket). The closest two
/// ratios Chat makes, 16:9 and 3:2, are 18% apart, so none passes for another.
pub(crate) const MATCH_TOLERANCE: f64 = 0.04;

/// The longest side a size may have: ComfyUI's `MAX_RESOLUTION`, the synthetic width and
/// height controls' maximum.
const SIDE_MAX: u32 = 16_384;

/// A picture's shape, as width:height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Aspect {
    /// The width part, as listed (`16` of 16:9).
    pub(crate) w: u32,
    /// The height part, as listed (`9` of 16:9).
    pub(crate) h: u32,
}

/// 1:1.
pub(crate) const SQUARE: Aspect = Aspect::new(1, 1);
/// 16:9.
pub(crate) const WIDE: Aspect = Aspect::new(16, 9);
/// 9:16.
pub(crate) const TALL: Aspect = Aspect::new(9, 16);
/// 4:3.
pub(crate) const LANDSCAPE: Aspect = Aspect::new(4, 3);
/// 3:4.
pub(crate) const PORTRAIT: Aspect = Aspect::new(3, 4);
/// 3:2.
pub(crate) const PHOTO_WIDE: Aspect = Aspect::new(3, 2);
/// 2:3.
pub(crate) const PHOTO_TALL: Aspect = Aspect::new(2, 3);
/// 21:9.
pub(crate) const ULTRA_WIDE: Aspect = Aspect::new(21, 9);
/// 9:21.
pub(crate) const ULTRA_TALL: Aspect = Aspect::new(9, 21);

/// Every ratio `generate_image` makes, in the order the schema and the system text list
/// them.
pub(crate) const ASPECTS: [Aspect; 9] = [
    SQUARE, WIDE, TALL, LANDSCAPE, PORTRAIT, PHOTO_WIDE, PHOTO_TALL, ULTRA_WIDE, ULTRA_TALL,
];

/// The words people use for a shape, and the ratio each one means. Matched whole, in lower
/// case, with `-` and `_` read as spaces.
pub(crate) const WORDS: &[(&str, Aspect)] = &[
    ("square", SQUARE),
    ("widescreen", WIDE),
    ("wide screen", WIDE),
    ("wide", WIDE),
    ("hd", WIDE),
    ("full hd", WIDE),
    ("tv", WIDE),
    ("youtube", WIDE),
    ("youtube thumbnail", WIDE),
    ("desktop", WIDE),
    ("desktop wallpaper", WIDE),
    ("wallpaper", WIDE),
    ("tall", TALL),
    ("phone", TALL),
    ("phone wallpaper", TALL),
    ("phone screen", TALL),
    ("mobile", TALL),
    ("mobile wallpaper", TALL),
    ("story", TALL),
    ("reel", TALL),
    ("tiktok", TALL),
    ("landscape", LANDSCAPE),
    ("horizontal", LANDSCAPE),
    ("portrait", PORTRAIT),
    ("vertical", PORTRAIT),
    ("photo", PHOTO_WIDE),
    ("landscape photo", PHOTO_WIDE),
    ("35mm", PHOTO_WIDE),
    ("portrait photo", PHOTO_TALL),
    ("poster", PHOTO_TALL),
    ("cinematic", ULTRA_WIDE),
    ("cinema", ULTRA_WIDE),
    ("cinemascope", ULTRA_WIDE),
    ("ultrawide", ULTRA_WIDE),
    ("ultra wide", ULTRA_WIDE),
    ("panorama", ULTRA_WIDE),
    ("panoramic", ULTRA_WIDE),
    ("banner", ULTRA_WIDE),
    ("ultra tall", ULTRA_TALL),
];

impl Aspect {
    /// The ratio `w`:`h`.
    pub(crate) const fn new(w: u32, h: u32) -> Self {
        Self { w, h }
    }

    /// The [`ASPECTS`] entry `text` names: a ratio in any of the usual spellings (`16:9`,
    /// `16x9`, `16 / 9`, `16 by 9`, `32:18`) or a word of [`WORDS`]. Case, spaces, `-` and
    /// `_` don't matter. `None` for anything else, such as 5:4.
    pub(crate) fn from_text(text: &str) -> Option<Self> {
        let text = text
            .to_lowercase()
            .replace(['-', '_'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(ratio) = parse_ratio(&text) {
            return ASPECTS
                .into_iter()
                .find(|aspect| aspect.reduced() == ratio.reduced());
        }
        WORDS
            .iter()
            .find(|(word, _)| *word == text)
            .map(|(_, aspect)| *aspect)
    }

    /// The ratio in lowest terms (21:9 is 7:3).
    pub(crate) fn reduced(self) -> (u32, u32) {
        let g = gcd(self.w, self.h).max(1);
        (self.w / g, self.h / g)
    }

    /// True when a `width` × `height` picture has this ratio: its width is within half a
    /// step of the coarsest grid a Blueprint uses ([`COARSEST_STEP`]) of the ratio's width
    /// for its height, as every size [`size_for_aspect`] makes on a real Blueprint is, and
    /// within [`MATCH_TOLERANCE`] of it, so a tiny picture can't pass on the step alone. A
    /// picture with an unknown (zero) side never matches.
    pub(crate) fn matches(self, width: u32, height: u32) -> bool {
        if width == 0 || height == 0 {
            return false;
        }
        let (rw, rh) = self.reduced();
        // |width - height·rw/rh|, times rh.
        let off = (u64::from(width) * u64::from(rh)).abs_diff(u64::from(height) * u64::from(rw));
        let exact_width = u64::from(height) * u64::from(rw);
        off * 2 <= u64::from(COARSEST_STEP) * u64::from(rh)
            && off as f64 <= exact_width as f64 * MATCH_TOLERANCE
    }
}

impl fmt::Display for Aspect {
    /// `16:9`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.w, self.h)
    }
}

/// `text` as two whole numbers either side of `:`, `x`, `×`, `/` or ` by `; `None` when it
/// isn't one, or either number is zero.
fn parse_ratio(text: &str) -> Option<Aspect> {
    let text = text.replace(" by ", ":");
    let (w, h) = text.split_once([':', 'x', '×', '/'])?;
    let w: u32 = w.trim().parse().ok()?;
    let h: u32 = h.trim().parse().ok()?;
    (w > 0 && h > 0).then_some(Aspect::new(w, h))
}

/// The smallest and largest width and height a Blueprint's size controls take (Image mode's
/// `SizeLimits`); `None` is an open bound.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct SizeLimits {
    /// The smallest width.
    pub(crate) min_width: Option<u32>,
    /// The largest width.
    pub(crate) max_width: Option<u32>,
    /// The smallest height.
    pub(crate) min_height: Option<u32>,
    /// The largest height.
    pub(crate) max_height: Option<u32>,
}

impl SizeLimits {
    /// True when `(width, height)` is inside the limits (Image mode's `sizeFitsLimits`).
    pub(crate) fn fits(&self, (width, height): (u32, u32)) -> bool {
        self.min_width.is_none_or(|min| width >= min)
            && self.max_width.is_none_or(|max| width <= max)
            && self.min_height.is_none_or(|min| height >= min)
            && self.max_height.is_none_or(|max| height <= max)
    }

    /// These limits with the maximums lowered to `caps`' longest side.
    pub(crate) fn within(self, caps: SizeCaps) -> Self {
        let lower = |max: Option<u32>| Some(max.map_or(caps.max_side, |m| m.min(caps.max_side)));
        Self {
            max_width: lower(self.max_width),
            max_height: lower(self.max_height),
            ..self
        }
    }
}

impl BlueprintSize {
    /// True when `(width, height)` is inside the Blueprint's size controls' limits and its
    /// caps (the largest new picture it makes well).
    pub(crate) fn fits(&self, (width, height): (u32, u32)) -> bool {
        self.limits.fits((width, height)) && self.caps.fits(width, height)
    }
}

/// The width and height for `aspect` on a Blueprint whose default is `size` (see the
/// module's ratio-to-size rule): on its grid, inside its limits and its caps.
pub(crate) fn size_for_aspect(aspect: Aspect, size: BlueprintSize) -> (u32, u32) {
    let (rw, rh) = aspect.reduced();
    let step = size.caps.step.max(1);
    let side_max = SIDE_MAX.min(size.caps.max_side);
    let default = (size.width, size.height);
    if u64::from(size.width) * u64::from(rh) == u64::from(size.height) * u64::from(rw)
        && size.fits(default)
    {
        return default;
    }
    let area = f64::from(size.width.max(1)) * f64::from(size.height.max(1));
    // How far a size's area is from the default's, either way.
    let off = |(w, h): (u32, u32)| (f64::from(w) * f64::from(h) / area).ln().abs();
    let nearest = |sizes: &mut dyn Iterator<Item = (u32, u32)>| {
        sizes
            .filter(|candidate| size.fits(*candidate))
            .min_by(|a, b| off(*a).total_cmp(&off(*b)))
    };

    // The exact sizes on the grid: both sides whole steps, so w = rw·k and h = rh·k with k a
    // multiple of `unit`.
    let unit = lcm(step / gcd(step, rw), step / gcd(step, rh));
    let mut exact = (1..)
        .map(|j| (rw * unit * j, rh * unit * j))
        .take_while(|(w, h)| (*w).max(*h) <= side_max);
    if let Some(best) = nearest(&mut exact).filter(|best| off(*best) <= AREA_SLACK.ln()) {
        return best;
    }

    // Image mode's rounding, then the nearest rounded size that fits.
    let rounded = rounded_size(rw, rh, area, step);
    if size.fits(rounded) {
        return rounded;
    }
    let mut heights = (1..=side_max / step)
        .map(|n| n * step)
        .map(|h| {
            (
                round_to_step(f64::from(h) * f64::from(rw) / f64::from(rh), step),
                h,
            )
        })
        .filter(|(w, _)| *w <= side_max);
    nearest(&mut heights).unwrap_or(rounded)
}

/// Image mode's `sizeFromAspectAndSide` for an `area` of pixels at `rw`:`rh`: the height
/// that keeps the area, then the width for that height, each rounded to `step`.
fn rounded_size(rw: u32, rh: u32, area: f64, step: u32) -> (u32, u32) {
    let height = round_to_step((area * f64::from(rh) / f64::from(rw)).sqrt(), step);
    let width = round_to_step(f64::from(height) * f64::from(rw) / f64::from(rh), step);
    (width, height)
}

/// `side` rounded to the nearest multiple of `step`, at least one step (Image mode's
/// `roundTo`).
fn round_to_step(side: f64, step: u32) -> u32 {
    let step = f64::from(step);
    ((side / step).round().max(1.0) * step) as u32
}

/// The greatest common divisor of `a` and `b`.
fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// The least common multiple of `a` and `b` (both above zero).
fn lcm(a: u32, b: u32) -> u32 {
    a / gcd(a, b) * b
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recipe::{arch_defaults, RecipeArch, FALLBACK_SIZE_CAPS};

    /// A `width` × `height` default with open limits and the old 4096 caps.
    fn size(width: u32, height: u32) -> BlueprintSize {
        BlueprintSize {
            width,
            height,
            limits: SizeLimits::default(),
            caps: FALLBACK_SIZE_CAPS,
        }
    }

    /// A `side` × `side` default with open limits and `caps`.
    fn capped(side: u32, caps: SizeCaps) -> BlueprintSize {
        BlueprintSize {
            caps,
            ..size(side, side)
        }
    }

    #[test]
    fn every_ratio_string_reads_as_itself_in_any_spelling() {
        for aspect in ASPECTS {
            let (w, h) = (aspect.w, aspect.h);
            for text in [
                format!("{w}:{h}"),
                format!(" {w} : {h} "),
                format!("{w}x{h}"),
                format!("{w}X{h}"),
                format!("{w}×{h}"),
                format!("{w}/{h}"),
                format!("{w} by {h}"),
                format!("{}:{}", w * 2, h * 2),
            ] {
                assert_eq!(Aspect::from_text(&text), Some(aspect), "{text}");
            }
            assert_eq!(aspect.to_string(), format!("{w}:{h}"));
        }
        // 21:9 and 7:3 are the same shape.
        assert_eq!(Aspect::from_text("7:3"), Some(ULTRA_WIDE));
        for bad in ["5:4", "1.85:1", "0:1", "16:0", "16:", "wide-ish", "", "big"] {
            assert_eq!(Aspect::from_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_word_maps_to_its_ratio() {
        for (text, aspect) in [
            ("square", SQUARE),
            ("Landscape", LANDSCAPE),
            ("portrait", PORTRAIT),
            ("widescreen", WIDE),
            ("wide-screen", WIDE),
            ("Phone Wallpaper", TALL),
            ("phone_wallpaper", TALL),
            ("cinematic", ULTRA_WIDE),
            ("ultra-wide", ULTRA_WIDE),
            ("ultra-tall", ULTRA_TALL),
            ("photo", PHOTO_WIDE),
            ("portrait photo", PHOTO_TALL),
            ("vertical", PORTRAIT),
            ("horizontal", LANDSCAPE),
        ] {
            assert_eq!(Aspect::from_text(text), Some(aspect), "{text}");
        }
        for (word, aspect) in WORDS {
            assert_eq!(Aspect::from_text(word), Some(*aspect), "{word}");
            assert!(ASPECTS.contains(aspect), "{word}");
            assert_eq!(word.trim(), *word);
            assert_eq!(word.to_lowercase(), *word);
        }
    }

    /// The sizes every Blueprint family starts from, with its caps: each arch's stock size
    /// and caps, and Qwen Image 2512's own 1328 × 1328.
    fn family_sizes() -> Vec<(String, u32, SizeCaps)> {
        let mut sizes: Vec<(String, u32, SizeCaps)> = RecipeArch::ALL
            .iter()
            .map(|arch| {
                let d = arch_defaults(*arch);
                (arch.to_string(), d.size, d.size_caps)
            })
            .collect();
        let qwen = arch_defaults(RecipeArch::QwenImage).size_caps;
        sizes.push(("qwen-image-2512".into(), 1328, qwen));
        sizes
    }

    #[test]
    fn every_ratio_on_every_family_has_its_shape_on_its_grid_within_its_caps() {
        for (family, side, caps) in family_sizes() {
            let default = capped(side, caps);
            let area = f64::from(side) * f64::from(side);
            for aspect in ASPECTS {
                let (w, h) = size_for_aspect(aspect, default);
                let label = format!("{family} {aspect}: {w} x {h}");
                assert!(aspect.matches(w, h), "{label}");
                assert!(caps.fits(w, h), "{label}: over {caps:?}");
                if aspect != SQUARE {
                    assert_eq!((w % caps.step, h % caps.step), (0, 0), "{label}");
                }
                let (rw, rh) = aspect.reduced();
                assert_eq!(w > h, rw > rh, "{label}");
                assert_eq!(w < h, rw < rh, "{label}");
                let ratio = f64::from(w) * f64::from(h) / area;
                assert!(ratio <= AREA_SLACK, "{label}: area x{ratio:.2}");
                // Only a long side held back by the caps (Krea 2 RAW's 1024, ERNIE's 1376
                // at 21:9) loses area, and may miss the exact ratio.
                let uncapped = SizeCaps {
                    max_megapixels: 1000.0,
                    max_side: SIDE_MAX,
                    ..caps
                };
                let free = size_for_aspect(aspect, capped(side, uncapped)) == (w, h);
                if free {
                    assert!(ratio >= 1.0 / AREA_SLACK, "{label}: area x{ratio:.2}");
                }
                // A Blueprint of about a megapixel or more on the 16 px grid gets the exact
                // ratio.
                if free && side >= 1024 && caps.step == 16 {
                    assert_eq!(
                        u64::from(w) * u64::from(rh),
                        u64::from(h) * u64::from(rw),
                        "{label}"
                    );
                }
            }
        }
    }

    #[test]
    fn sizes_land_on_the_blueprints_own_grid() {
        // SDXL's 64 px buckets: 16:9 is its 1344 x 768 bucket, not 1360 x 768.
        let sdxl = capped(1024, arch_defaults(RecipeArch::Sdxl).size_caps);
        assert_eq!(size_for_aspect(WIDE, sdxl), (1344, 768));
        assert_eq!(size_for_aspect(TALL, sdxl), (768, 1344));
        for aspect in ASPECTS {
            let (w, h) = size_for_aspect(aspect, sdxl);
            assert_eq!((w % 64, h % 64), (0, 0), "{aspect}: {w} x {h}");
            assert!(sdxl.caps.fits(w, h), "{aspect}: {w} x {h}");
        }
        // Qwen Image 2.1's 32 px grid, from its native 2048 x 2048.
        let qwen21 = capped(2048, arch_defaults(RecipeArch::QwenImage21).size_caps);
        for aspect in ASPECTS {
            let (w, h) = size_for_aspect(aspect, qwen21);
            assert_eq!((w % 32, h % 32), (0, 0), "{aspect}: {w} x {h}");
            assert!(qwen21.caps.fits(w, h), "{aspect}: {w} x {h}");
            assert!(aspect.matches(w, h), "{aspect}: {w} x {h}");
        }
        // Krea 2 RAW's 1024 cap: no side past it, at any shape.
        let krea = capped(1024, arch_defaults(RecipeArch::Krea2).size_caps);
        for aspect in ASPECTS {
            let (w, h) = size_for_aspect(aspect, krea);
            assert!(w.max(h) <= 1024, "{aspect}: {w} x {h}");
            assert!(aspect.matches(w, h), "{aspect}: {w} x {h}");
        }
    }

    #[test]
    fn a_megapixel_blueprint_gets_these_sizes() {
        let square = size(1024, 1024);
        for (aspect, want) in [
            (SQUARE, (1024, 1024)),
            (WIDE, (1280, 720)),
            (TALL, (720, 1280)),
            (LANDSCAPE, (1152, 864)),
            (PORTRAIT, (864, 1152)),
            (PHOTO_WIDE, (1248, 832)),
            (PHOTO_TALL, (832, 1248)),
            (ULTRA_WIDE, (1568, 672)),
            (ULTRA_TALL, (672, 1568)),
        ] {
            assert_eq!(size_for_aspect(aspect, square), want, "{aspect}");
        }
    }

    #[test]
    fn a_default_that_already_has_the_ratio_is_kept() {
        // Qwen Image 2512 makes 1328 x 1328, which isn't on the 16 px grid's exact sizes.
        let qwen = size(1328, 1328);
        assert_eq!(size_for_aspect(SQUARE, qwen), (1328, 1328));
        assert_eq!(size_for_aspect(WIDE, qwen), (1792, 1008));
        // A portrait default asked for portrait stays; asked for square, it is squared.
        let tall = size(768, 1024);
        assert_eq!(size_for_aspect(PORTRAIT, tall), (768, 1024));
        assert_eq!(size_for_aspect(SQUARE, tall), (880, 880));
        assert_eq!(size_for_aspect(LANDSCAPE, tall), (1024, 768));
    }

    #[test]
    fn with_no_exact_size_near_the_area_it_rounds_as_image_mode_does() {
        // 16:9 on SD 1.5's 512 x 512: the exact sizes 512 x 288 and 768 x 432 are too far
        // from the area, so it rounds like Image mode's sizeFromAspectAndSide(16:9, 512).
        assert_eq!(size_for_aspect(WIDE, size(512, 512)), (688, 384));
        assert!(WIDE.matches(688, 384));
        // A tiny default never rounds to nothing.
        let (w, h) = size_for_aspect(PORTRAIT, size(40, 40));
        assert!(w >= 16 && h >= 16, "{w} x {h}");
    }

    #[test]
    fn the_blueprints_size_limits_are_kept() {
        let capped = BlueprintSize {
            limits: SizeLimits {
                max_width: Some(1024),
                max_height: Some(1024),
                ..SizeLimits::default()
            },
            ..size(1024, 1024)
        };
        for aspect in ASPECTS {
            let (w, h) = size_for_aspect(aspect, capped);
            assert!(capped.limits.fits((w, h)), "{aspect}: {w} x {h}");
            assert!(aspect.matches(w, h), "{aspect}: {w} x {h}");
        }
        assert_eq!(size_for_aspect(WIDE, capped), (1024, 576));
        assert_eq!(size_for_aspect(ULTRA_WIDE, capped), (1008, 432));
        // A minimum pushes the size up.
        let floored = BlueprintSize {
            limits: SizeLimits {
                min_height: Some(512),
                ..SizeLimits::default()
            },
            ..size(512, 512)
        };
        let (w, h) = size_for_aspect(WIDE, floored);
        assert!(h >= 512 && WIDE.matches(w, h), "{w} x {h}");
    }

    #[test]
    fn matches_allows_half_a_step_and_no_more() {
        assert!(WIDE.matches(1280, 720));
        assert!(WIDE.matches(1360, 768), "Image mode's 16:9 at 1024");
        assert!(
            WIDE.matches(1344, 768),
            "SDXL's 16:9 bucket, on its 64 px grid"
        );
        assert!(!WIDE.matches(1024, 1024));
        assert!(!WIDE.matches(1152, 864), "4:3 is no 16:9");
        assert!(!PORTRAIT.matches(1024, 768));
        assert!(!SQUARE.matches(0, 0));
        assert!(SQUARE.matches(8, 8));
        // Half a step is a lot on a tiny picture: the share keeps 8 x 6 from passing as 16:9.
        assert!(LANDSCAPE.matches(8, 6));
        assert!(!WIDE.matches(8, 6));
        // Every size it makes on a Blueprint family matches (also checked per family above).
        assert!(WIDE.matches(688, 384));
    }
}
