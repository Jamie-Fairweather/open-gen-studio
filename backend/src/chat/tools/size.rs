//! The picture sizes `generate_image` takes (#463): what people say for a resolution, and
//! the width × height it becomes on a Blueprint.
//!
//! # What people say
//!
//! [`SizeRequest::from_text`] reads:
//! - an exact size: `1920x1080`, `2048×1152`, `1920 by 1080`, `1920x1080px`;
//! - a named size: `720p` (and `HD`), `1080p` (`Full HD`), `1440p` (`2K`, `QHD`), `4K`
//!   (`2160p`, `UHD`) and `8K`, each the short side of a 16:9 picture;
//! - a long side: `2048`, `2048 px`, `2048 px wide`;
//! - a word for "as big as it goes" ([`LARGEST_WORDS`]: higher resolution, larger, max, …).
//!
//! # Size to width × height
//!
//! [`choose_size`] works out the shape first:
//! - an exact size is its own shape. Given with an `aspect` it doesn't have, the size wins
//!   and the tool result says so ([`SizeChoice::overrode`]);
//! - a named size has the call's `aspect`, else its own 16:9, and keeps its short side;
//! - a long side, or the largest size, has the call's `aspect`, else the shape of the
//!   Blueprint's default size.
//!
//! Then it keeps the limits Image mode's size controls keep for the Blueprint: at least
//! [`SIDE_LENGTH_MIN`]² pixels, its caps (#468: the largest new picture it makes well, no
//! more than `max_megapixels` and no side over `max_side`; see [`SizeCaps`]), and the width
//! and height controls' own minimum and maximum ([`SizeLimits`]). A size above them shrinks,
//! keeping its shape, to the largest that fits ([`SizeChoice::capped`]); one below them
//! grows to the smallest. Then it goes on the Blueprint's grid (`caps.step`: 16 px for
//! most, 32 for Qwen Image 2.1, 64 for the SDXL family), rounding down when the size was
//! shrunk to the maximum, so rounding never takes it past the limits. An exact or a named
//! size rounds each side as near its pixels as the grid allows; a long side or the largest
//! size rounds the height and takes the width for it, as Image mode does, so it keeps its
//! ratio.
//!
//! On a 1024 × 1024 Blueprint with the old 4096 caps: `1920x1080` is 1920 × 1088 (1080 is
//! not on the grid), `4K` 3840 × 2160, `720p` at 1:1 is 720 × 720, `2048` 2048 × 2048, and
//! the largest 16:9 size 4096 × 2304 (no side past 4096). On RealVisXL (SDXL caps, 1.05 megapixels on a 64 px
//! grid) the largest is 1024 × 1024, and at 16:9 1344 × 768; on Krea 2 RAW `4K` is
//! 1024 × 576.
//!
//! # Very large sizes
//!
//! A size over [`ASK_PIXELS`] (about 4.2 megapixels: FLUX 3 Image Klein's 4K, Qwen Image
//! 2.1 at its top end) is slow to make natively, so it is a choice, not a silent pick
//! ([`SizeChoice::needs_a_choice`]): `generate_image` asks the user first, unless the call
//! says `native` (made at full size) or `upscale` (made smaller, then upscaled).
//!
//! # Made smaller, then upscaled (#472)
//!
//! With `upscale`, the size is the finished picture's ([`choose_upscaled_size`]): "2K then
//! upscaled to 4K" passes 4K and ends at exactly 4K, whichever upscaler is installed.
//!
//! - The finished size is picked as above, but the Blueprint's caps reach as far as the
//!   upscaler takes them (its largest side and its largest area times the upscaler's
//!   scale, no side over [`UPSCALED_SIDE_MAX`]): 4K on Krea 2 RAW (longest side 1024) with
//!   a 4× upscaler is 3840 × 2160. "Largest" stays the largest the Blueprint makes.
//! - The picture is made at half the finished size on each side ([`upscale_base`]), as
//!   the question offers (2K for 4K), but no bigger than [`ASK_PIXELS`] when the upscaler
//!   reaches the finished size from less, and never smaller than the upscaler needs.
//! - The upscaler then enlarges it (2× or 4×), and the job scales the result to exactly the
//!   finished size (the upscale's `target`): 4K made at 1920 × 1088 with a 4× upscaler is
//!   7680 × 4352, brought down to 3840 × 2160.

use super::aspect::{Aspect, SizeLimits, WIDE};
use super::host::BlueprintSize;
use crate::recipe::SizeCaps;
use std::fmt;

/// The smallest side Image mode's size slider takes (`SIDE_LENGTH_MIN`): a size keeps at
/// least this side² pixels.
pub(crate) const SIDE_LENGTH_MIN: u32 = 256;

/// The most pixels Chat makes natively without asking (#468): above it a new picture is
/// slow to make, so the user picks native or a smaller one upscaled. Just above 2048 ×
/// 2048, so a Blueprint's native 2K never asks.
pub(crate) const ASK_PIXELS: u64 = 4_200_000;

/// The longest side a picture made smaller, then upscaled, may finish at: 8K's long side
/// and a bit, so an upscale past a Blueprint's own caps stays a size a screen can show.
pub(crate) const UPSCALED_SIDE_MAX: u32 = 8192;

/// The smallest number an exact size's sides may have: two smaller numbers are a ratio
/// (16x9), which belongs in `aspect`.
const PIXELS_MIN: u32 = 64;

/// The words for "as big as the Blueprint makes it", matched whole after the trailing
/// `resolution`, `res` or `size` is dropped.
pub(crate) const LARGEST_WORDS: &[&str] = &[
    "largest",
    "larger",
    "large",
    "biggest",
    "bigger",
    "big",
    "max",
    "maximum",
    "highest",
    "higher",
    "high",
    "hi",
    "full",
    "native max",
    "as large as possible",
    "as big as possible",
    "as high as possible",
];

/// The named sizes: the words for each, its short side (the height of a 16:9 picture), and
/// the name the tool result uses.
const NAMED: &[(&[&str], u32, &str)] = &[
    (&["720p", "hd"], 720, "720p"),
    (&["1080p", "full hd", "fhd"], 1080, "1080p"),
    (&["1440p", "2k", "qhd"], 1440, "1440p"),
    (&["2160p", "4k", "uhd", "4k uhd"], 2160, "4K"),
    (&["4320p", "8k"], 4320, "8K"),
];

/// The words a long side may end with (`2048 px wide`).
const LONG_SIDE_WORDS: &[&str] = &[
    "",
    "wide",
    "tall",
    "high",
    "long",
    "across",
    "on the long side",
    "long side",
    "max",
];

/// A size `generate_image` was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SizeRequest {
    /// Exactly `width` × `height` pixels.
    Exact {
        /// The width.
        width: u32,
        /// The height.
        height: u32,
    },
    /// A named size such as 1080p: its short side, and its name ([`NAMED`]).
    Named {
        /// The short side, in pixels.
        short_side: u32,
        /// The name, such as `1080p` or `4K`.
        name: &'static str,
    },
    /// The longest side, in pixels.
    LongSide(u32),
    /// The largest size the Blueprint makes.
    Largest,
}

impl SizeRequest {
    /// The size `text` asks for (see the module docs). Case, spaces, `-` and `_` don't
    /// matter, and a trailing `px` or `pixels` is dropped.
    ///
    /// # Errors
    /// A message for the model when it is none of them, or when it is a ratio such as 16x9.
    pub(crate) fn from_text(text: &str) -> Result<Self, String> {
        let words = normalize(text);
        let bad = || {
            format!(
                "size must be pixels such as 1920x1080, a named size such as 1080p or 4K, a \
                 long side such as 2048, or largest, not \"{}\".",
                text.trim()
            )
        };
        if words.is_empty() {
            return Err(bad());
        }
        let plain = strip_suffix_words(&words, &["px", "pixels", "pixel"]);
        if let Some((width, height)) = parse_pair(&plain) {
            if width < PIXELS_MIN && height < PIXELS_MIN {
                return Err(format!(
                    "size takes pixels, such as 1920x1080. {} looks like a ratio: pass it as \
                     aspect instead.",
                    text.trim()
                ));
            }
            if width == 0 || height == 0 {
                return Err(bad());
            }
            return Ok(Self::Exact { width, height });
        }
        let named = strip_suffix_words(&plain, &["resolution", "res"]);
        if let Some((_, short_side, name)) = NAMED
            .iter()
            .find(|(words, ..)| words.contains(&named.as_str()))
        {
            return Ok(Self::Named {
                short_side: *short_side,
                name,
            });
        }
        let relative = strip_suffix_words(&words, &["resolution", "res", "size", "quality"]);
        if LARGEST_WORDS.contains(&relative.as_str()) {
            return Ok(Self::Largest);
        }
        if let Some(side) = long_side(&words) {
            if side < PIXELS_MIN {
                return Err(bad());
            }
            return Ok(Self::LongSide(side));
        }
        Err(bad())
    }
}

impl fmt::Display for SizeRequest {
    /// As the tool result names it: `1920x1080`, `1080p`, `2048 px on the long side`, `the
    /// largest size`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exact { width, height } => write!(f, "{width}x{height}"),
            Self::Named { name, .. } => write!(f, "{name}"),
            Self::LongSide(side) => write!(f, "{side} px on the long side"),
            Self::Largest => write!(f, "the largest size"),
        }
    }
}

/// `text` in lower case, with `-`, `_` and runs of spaces read as one space, and `×` as `x`.
fn normalize(text: &str) -> String {
    text.to_lowercase()
        .replace(['-', '_'], " ")
        .replace('×', "x")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// `words` without any of `suffixes` at its end (glued on, as in `1080px`, or as a word).
fn strip_suffix_words(words: &str, suffixes: &[&str]) -> String {
    let mut out = words.trim().to_string();
    loop {
        let before = out.clone();
        for suffix in suffixes {
            if let Some(rest) = out.strip_suffix(suffix) {
                // Only a whole word, or one glued to a number (`1080px`).
                if rest.is_empty()
                    || rest.ends_with(' ')
                    || rest.ends_with(|c: char| c.is_ascii_digit())
                {
                    out = rest.trim_end().to_string();
                }
            }
        }
        if out == before {
            return out;
        }
    }
}

/// `text` as two whole numbers either side of `x`, `*`, `,` or ` by ` (`px` and `pixels`
/// are ignored).
fn parse_pair(text: &str) -> Option<(u32, u32)> {
    let text = text
        .replace(" by ", "x")
        .replace("pixels", "")
        .replace("pixel", "")
        .replace("px", "");
    let (w, h) = text.split_once(['x', '*', ','])?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// `words` as a long side: a whole number, maybe with `px`, then nothing or one of
/// [`LONG_SIDE_WORDS`].
fn long_side(words: &str) -> Option<u32> {
    let digits: String = words.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let rest = words[digits.len()..].trim();
    let rest = rest
        .strip_prefix("pixels")
        .or_else(|| rest.strip_prefix("pixel"))
        .or_else(|| rest.strip_prefix("px"))
        .unwrap_or(rest)
        .trim();
    LONG_SIDE_WORDS
        .contains(&rest)
        .then(|| digits.parse().ok())
        .flatten()
}

/// The size [`choose_size`] picked, and what the tool result says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SizeChoice {
    /// What the call asked for.
    pub(crate) asked: SizeRequest,
    /// The width the job gets.
    pub(crate) width: u32,
    /// The height the job gets.
    pub(crate) height: u32,
    /// The aspect ratio the finished picture is checked against: the call's, when the size
    /// has it and didn't win over it ([`Self::overrode`]).
    pub(crate) aspect: Option<Aspect>,
    /// The size was more than the Blueprint makes, so it is the largest that fits.
    pub(crate) capped: bool,
    /// The call's aspect ratio, when an exact size of another shape won over it.
    pub(crate) overrode: Option<Aspect>,
    /// The finished size when the picture is made at [`Self::width`] × [`Self::height`],
    /// then upscaled and scaled to exactly this (`generate_image`'s `upscale`; see
    /// [`choose_upscaled_size`]). `None` when it is made at its finished size.
    pub(crate) upscaled_to: Option<(u32, u32)>,
}

impl SizeChoice {
    /// True when the size is over [`ASK_PIXELS`]: slow to make natively, so the user picks
    /// native or upscaled first.
    pub(crate) fn needs_a_choice(&self) -> bool {
        u64::from(self.width) * u64::from(self.height) > ASK_PIXELS
    }

    /// The size the finished picture is planned to have: the upscale's when it is made
    /// smaller, then upscaled, else the size it is made at.
    pub(crate) fn finished(&self) -> (u32, u32) {
        self.upscaled_to.unwrap_or((self.width, self.height))
    }

    /// What the tool result tells the model about the size, given the finished picture's
    /// real `size` (`None` when it is unknown: the planned finished size stands in). `None`
    /// when there is nothing to say: the picture has the size asked for.
    pub(crate) fn note(&self, size: Option<(u32, u32)>) -> Option<String> {
        let (width, height) = size.unwrap_or(self.finished());
        let made = format!("{width}x{height}");
        let asked = self.asked;
        let mut notes = Vec::new();
        if let Some(aspect) = self.overrode {
            notes.push(format!(
                "The size {asked} is not {aspect}, so the size won over the aspect. Tell the \
                 user the picture is {made}, not {aspect}."
            ));
        }
        if self.capped && self.upscaled_to.is_some() {
            notes.push(format!(
                "It was asked for {asked}, which is more than this Blueprint makes even with \
                 an upscale, so it is {made}, the largest it makes that way at that shape. \
                 Tell the user in one sentence that it is {made}."
            ));
        } else if self.capped {
            notes.push(format!(
                "It was asked for {asked}, which is more than this Blueprint makes, so it is \
                 {made}, the largest it makes at that shape. Tell the user in one sentence \
                 that it is {made}, and that an upscale can make it bigger."
            ));
        } else if asked == SizeRequest::Largest {
            notes.push(format!(
                "{made} is the largest size this Blueprint makes. An upscale can make it \
                 bigger."
            ));
        } else {
            // A named size keeps its short side (1080p is 1080 high at 16:9); an exact size
            // keeps both. The 16 px grid can move them (1080 is 1088).
            let off = match asked {
                SizeRequest::Exact {
                    width: w,
                    height: h,
                } => (w, h) != (width, height),
                SizeRequest::Named { short_side, .. } => width.min(height) != short_side,
                SizeRequest::LongSide(_) | SizeRequest::Largest => false,
            };
            if off {
                notes.push(format!(
                    "It was asked for {asked}; the nearest size this Blueprint makes is \
                     {made}. Tell the user its real size plainly."
                ));
            }
        }
        if self.upscaled_to.is_some() {
            // The job scales the upscaled picture to the finished size, so the planned size
            // is the real one even before the picture is read.
            let (base_w, base_h) = (self.width, self.height);
            notes.push(format!(
                "It was made at {base_w}x{base_h}, then upscaled to {made}. Tell the user it \
                 is {made}."
            ));
        }
        (!notes.is_empty()).then(|| notes.join(" "))
    }
}

/// The plan for `asked`, with the call's `aspect`, made smaller on a Blueprint whose default
/// is `size`, then upscaled by a `scale`× upscaler and scaled to exactly the finished size
/// (#472; see the module docs). The choice's width and height are the size it is made at;
/// [`SizeChoice::upscaled_to`] is the finished size, which the notes are about.
pub(crate) fn choose_upscaled_size(
    asked: SizeRequest,
    aspect: Option<Aspect>,
    size: BlueprintSize,
    scale: u32,
) -> SizeChoice {
    // "Largest" is the largest the Blueprint makes, only made quicker.
    let reach = if asked == SizeRequest::Largest {
        size
    } else {
        upscaled_reach(size, scale)
    };
    let finished = choose_size(asked, aspect, reach);
    let target = (finished.width, finished.height);
    let (width, height) = upscale_base(target, scale, size);
    SizeChoice {
        width,
        height,
        upscaled_to: Some(target),
        ..finished
    }
}

/// The Blueprint `size` with its largest sides and area as far as a `scale`× upscaler takes
/// them, no side over [`UPSCALED_SIDE_MAX`], on a 1 px grid: the job scales the upscaled
/// picture to any size, so 1080p finishes at 1920 × 1080, not the grid's 1920 × 1088. Its
/// smallest sizes stay.
fn upscaled_reach(size: BlueprintSize, scale: u32) -> BlueprintSize {
    let scale = scale.max(1);
    let side = |max: u32| max.saturating_mul(scale).min(UPSCALED_SIDE_MAX);
    let side_max = side(size.caps.max_side);
    BlueprintSize {
        limits: SizeLimits {
            max_width: size.limits.max_width.map(side),
            max_height: size.limits.max_height.map(side),
            ..size.limits
        },
        caps: SizeCaps {
            max_megapixels: size.caps.max_megapixels * f64::from(scale * scale),
            max_side: side_max,
            step: 1,
        },
        ..size
    }
}

/// The size a picture finishing at `target` after a `scale`× upscaler is made at, on the
/// Blueprint `size`: half of `target` on each side (2K for 4K), the quality the question
/// offers. A 4× upscaler starts smaller only when half would be over [`ASK_PIXELS`] (slow
/// to make), and never smaller than it needs to reach `target`. Each side rounds up to the
/// Blueprint's grid, so the upscale never falls short of `target`, then the Blueprint's
/// limits and caps apply ([`choose_size`]).
pub(crate) fn upscale_base(target: (u32, u32), scale: u32, size: BlueprintSize) -> (u32, u32) {
    let (tw, th) = (f64::from(target.0), f64::from(target.1));
    let scale = f64::from(scale.max(1));
    let quick = (tw * th / ASK_PIXELS as f64).sqrt();
    // How many times smaller than the target: 2, or up to the upscaler's scale.
    let by = quick.max(2.0).min(scale);
    let step = f64::from(size.caps.step.max(1));
    let up = |side: f64| ((side / by / step - 1e-9).ceil().max(1.0) * step) as u32;
    let base = choose_size(
        SizeRequest::Exact {
            width: up(tw),
            height: up(th),
        },
        None,
        size,
    );
    (base.width, base.height)
}

/// The width and height for `asked`, with the call's `aspect`, on a Blueprint whose default
/// is `size` (see the module docs).
pub(crate) fn choose_size(
    asked: SizeRequest,
    aspect: Option<Aspect>,
    size: BlueprintSize,
) -> SizeChoice {
    let default_shape = (f64::from(size.width.max(1)), f64::from(size.height.max(1)));
    let shape_of =
        |aspect: Option<Aspect>| aspect.map_or(default_shape, |a| (f64::from(a.w), f64::from(a.h)));
    let mut overrode = None;
    // The size wanted, before the limits.
    let target = match asked {
        SizeRequest::Exact { width, height } => {
            overrode = aspect.filter(|a| !a.matches(width, height));
            Some((f64::from(width), f64::from(height)))
        }
        SizeRequest::Named { short_side, .. } => {
            let (rw, rh) = shape_of(Some(aspect.unwrap_or(WIDE)));
            let s = f64::from(short_side);
            Some(if rw >= rh {
                (s * rw / rh, s)
            } else {
                (s, s * rh / rw)
            })
        }
        SizeRequest::LongSide(side) => {
            let (rw, rh) = shape_of(aspect);
            let l = f64::from(side);
            Some(if rw >= rh {
                (l, l * rh / rw)
            } else {
                (l * rw / rh, l)
            })
        }
        SizeRequest::Largest => None,
    };
    let caps = size.caps;
    let limits = size.limits.within(caps);
    let (tw, th) = target.unwrap_or_else(|| shape_of(aspect));
    let most = largest_scale(tw, th, limits, caps);
    let least = smallest_scale(tw, th, limits);
    let (scale, capped) = match target {
        None => (most, false),
        Some(_) if most < 1.0 => (most, true),
        Some(_) if least > 1.0 => (least, false),
        Some(_) => (1.0, false),
    };
    let down = capped || target.is_none();
    // An exact or a named size names its pixels; a long side or the largest size names a
    // shape.
    let keep_shape = matches!(asked, SizeRequest::LongSide(_) | SizeRequest::Largest);
    let (width, height) = fit(tw * scale, th * scale, down, keep_shape, limits, caps);
    SizeChoice {
        asked,
        width,
        height,
        // Rounding to the grid can leave a size such as 1920 x 1088 a little off its ratio:
        // then the size itself is what the result reports.
        aspect: aspect.filter(|a| overrode.is_none() && a.matches(width, height)),
        capped,
        overrode,
        upscaled_to: None,
    }
}

/// The most a `w` × `h` size may be scaled by and stay within the Blueprint's largest area
/// (`caps`) and `limits`' maximum width and height.
fn largest_scale(w: f64, h: f64, limits: SizeLimits, caps: SizeCaps) -> f64 {
    let area_max = caps.max_pixels() as f64;
    let mut most = (area_max / (w * h)).sqrt();
    if let Some(max) = limits.max_width {
        most = most.min(f64::from(max) / w);
    }
    if let Some(max) = limits.max_height {
        most = most.min(f64::from(max) / h);
    }
    most
}

/// The least a `w` × `h` size must be scaled by to reach Image mode's smallest area and
/// `limits`' minimum width and height.
fn smallest_scale(w: f64, h: f64, limits: SizeLimits) -> f64 {
    let area_min = f64::from(SIDE_LENGTH_MIN) * f64::from(SIDE_LENGTH_MIN);
    let mut least = (area_min / (w * h)).sqrt();
    if let Some(min) = limits.min_width {
        least = least.max(f64::from(min) / w);
    }
    if let Some(min) = limits.min_height {
        least = least.max(f64::from(min) / h);
    }
    least
}

/// `w` × `h` on the Blueprint's grid (`caps.step`), inside `limits` and its largest area.
///
/// The height is rounded to the nearest step, or down when `down` (a size at its maximum).
/// With `keep_shape` the width is then the one for that height at `w`:`h`, rounded as Image
/// mode's `sizeFromAspectAndSide` does, so it stays within half a step of the ratio;
/// without, it is rounded the same way as the height, as near the pixels asked for as the
/// grid allows. A size that still doesn't fit moves inside a step at a time.
fn fit(
    w: f64,
    h: f64,
    down: bool,
    keep_shape: bool,
    limits: SizeLimits,
    caps: SizeCaps,
) -> (u32, u32) {
    let grid = caps.step.max(1);
    let step = f64::from(grid);
    let snap = |side: f64, down: bool| {
        let steps = if down {
            // A hair over, so a side that is a whole number of steps stays one.
            (side / step + 1e-9).floor()
        } else {
            (side / step).round()
        };
        (steps.max(1.0) * step) as u32
    };
    let inside = |side: u32, min: Option<u32>, max: Option<u32>| {
        let mut side = side;
        while max.is_some_and(|max| side > max) && side > grid {
            side -= grid;
        }
        while min.is_some_and(|min| side < min) && max.is_none_or(|max| side + grid <= max) {
            side += grid;
        }
        side
    };
    let area_max = caps.max_pixels();
    let too_big = |(width, height): (u32, u32)| {
        u64::from(width) * u64::from(height) > area_max
            || limits.max_width.is_some_and(|max| width > max)
            || limits.max_height.is_some_and(|max| height > max)
    };
    let mut height = snap(h, down);
    let mut width = snap(w, down);
    loop {
        if keep_shape {
            width = snap(f64::from(height) * w / h, false);
        }
        let size = (
            inside(width, limits.min_width, limits.max_width),
            inside(height, limits.min_height, limits.max_height),
        );
        if !too_big(size) || size.0.max(size.1) <= grid {
            return size;
        }
        // Rounding to the nearest step tipped it just past a limit: a step smaller.
        if keep_shape || size.1 >= size.0 {
            height = size.1.saturating_sub(grid).max(grid);
            width = size.0;
        } else {
            width = size.0.saturating_sub(grid).max(grid);
            height = size.1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chat::tools::aspect::{LANDSCAPE, PORTRAIT, SQUARE, TALL, ULTRA_WIDE};
    use crate::recipe::{arch_defaults, RecipeArch, FALLBACK_SIZE_CAPS};

    /// A `width` × `height` default with open limits and the old 4096 caps (an arch nobody
    /// has looked up).
    fn open(width: u32, height: u32) -> BlueprintSize {
        BlueprintSize {
            width,
            height,
            limits: SizeLimits::default(),
            caps: FALLBACK_SIZE_CAPS,
        }
    }

    /// A 1024 × 1024 default with open limits and `arch`'s caps.
    fn on(arch: RecipeArch) -> BlueprintSize {
        BlueprintSize {
            caps: arch_defaults(arch).size_caps,
            ..open(1024, 1024)
        }
    }

    fn exact(width: u32, height: u32) -> SizeRequest {
        SizeRequest::Exact { width, height }
    }

    fn named(short_side: u32, name: &'static str) -> SizeRequest {
        SizeRequest::Named { short_side, name }
    }

    #[test]
    fn exact_sizes_read_in_every_spelling() {
        for text in [
            "1920x1080",
            "1920X1080",
            "1920×1080",
            "1920 x 1080",
            " 1920 × 1080 ",
            "1920 by 1080",
            "1920*1080",
            "1920x1080px",
            "1920px x 1080px",
            "1920 x 1080 pixels",
            "1920,1080",
        ] {
            assert_eq!(
                SizeRequest::from_text(text),
                Ok(exact(1920, 1080)),
                "{text}"
            );
        }
        assert_eq!(SizeRequest::from_text("2048×1152"), Ok(exact(2048, 1152)));
        assert_eq!(SizeRequest::from_text("512x768"), Ok(exact(512, 768)));
    }

    #[test]
    fn named_sizes_read_with_their_short_side() {
        for (text, want) in [
            ("720p", named(720, "720p")),
            ("HD", named(720, "720p")),
            ("1080p", named(1080, "1080p")),
            ("1080P", named(1080, "1080p")),
            ("Full HD", named(1080, "1080p")),
            ("full-hd", named(1080, "1080p")),
            ("1440p", named(1440, "1440p")),
            ("2K", named(1440, "1440p")),
            ("4K", named(2160, "4K")),
            ("4k resolution", named(2160, "4K")),
            ("2160p", named(2160, "4K")),
            ("UHD", named(2160, "4K")),
            ("8K", named(4320, "8K")),
        ] {
            assert_eq!(SizeRequest::from_text(text), Ok(want), "{text}");
        }
        assert_eq!(named(2160, "4K").to_string(), "4K");
    }

    #[test]
    fn a_long_side_reads_as_a_number_with_or_without_px() {
        for text in [
            "2048",
            "2048px",
            "2048 px",
            "2048 pixels",
            "2048 px wide",
            "2048 wide",
            "2048px tall",
            "2048 on the long side",
        ] {
            assert_eq!(
                SizeRequest::from_text(text),
                Ok(SizeRequest::LongSide(2048)),
                "{text}"
            );
        }
    }

    #[test]
    fn relative_words_mean_the_largest_size() {
        for text in [
            "higher resolution",
            "Higher-Resolution",
            "high res",
            "hi-res",
            "larger",
            "bigger",
            "max",
            "maximum",
            "max resolution",
            "largest",
            "largest size",
            "highest quality",
            "full resolution",
            "as large as possible",
        ] {
            assert_eq!(
                SizeRequest::from_text(text),
                Ok(SizeRequest::Largest),
                "{text}"
            );
        }
    }

    #[test]
    fn anything_else_is_a_retry_error_and_a_ratio_goes_to_aspect() {
        for bad in [
            "", "huge-ish", "a lot", "1920x", "x1080", "0x1080", "wide", "12",
        ] {
            let err = SizeRequest::from_text(bad).unwrap_err();
            assert!(err.starts_with("size must be"), "{bad}: {err}");
        }
        let err = SizeRequest::from_text("16x9").unwrap_err();
        assert!(err.contains("pass it as aspect"), "{err}");
    }

    #[test]
    fn an_exact_size_is_kept_on_the_grid() {
        let choice = choose_size(exact(1920, 1080), None, open(1024, 1024));
        // 1080 is not a whole number of 16 px steps: the nearest is 1088.
        assert_eq!((choice.width, choice.height), (1920, 1088));
        assert!(!choice.capped);
        assert_eq!(choice.overrode, None);
        assert_eq!(
            choice.note(Some((1920, 1088))).unwrap(),
            "It was asked for 1920x1080; the nearest size this Blueprint makes is 1920x1088. \
             Tell the user its real size plainly."
        );
        // A size on the grid is made as asked, with nothing to say.
        let choice = choose_size(exact(2048, 1152), None, open(1024, 1024));
        assert_eq!((choice.width, choice.height), (2048, 1152));
        assert_eq!(choice.note(Some((2048, 1152))), None);
    }

    #[test]
    fn named_sizes_take_the_aspect_or_their_own_16_9() {
        let square = open(1024, 1024);
        for (asked, aspect, want) in [
            (named(720, "720p"), None, (1280, 720)),
            (named(1080, "1080p"), None, (1920, 1088)),
            (named(1440, "1440p"), None, (2560, 1440)),
            (named(2160, "4K"), None, (3840, 2160)),
            (named(720, "720p"), Some(SQUARE), (720, 720)),
            (named(2160, "4K"), Some(TALL), (2160, 3840)),
            (named(1080, "1080p"), Some(PORTRAIT), (1088, 1440)),
        ] {
            let choice = choose_size(asked, aspect, square);
            assert_eq!((choice.width, choice.height), want, "{asked} {aspect:?}");
            assert_eq!(choice.aspect, aspect);
            assert!(!choice.capped, "{asked}");
        }
        // 1080 is off the grid: the result says the real size, so "1080p" isn't claimed.
        let choice = choose_size(named(1080, "1080p"), None, square);
        assert_eq!(
            choice.note(Some((1920, 1088))).unwrap(),
            "It was asked for 1080p; the nearest size this Blueprint makes is 1920x1088. \
             Tell the user its real size plainly."
        );
        // A named size on the grid has nothing to say.
        let choice = choose_size(named(720, "720p"), None, square);
        assert_eq!(choice.note(Some((1280, 720))), None);
    }

    #[test]
    fn a_long_side_takes_the_aspect_or_the_blueprints_shape() {
        let choice = choose_size(SizeRequest::LongSide(2048), None, open(1024, 1024));
        assert_eq!((choice.width, choice.height), (2048, 2048));
        let choice = choose_size(SizeRequest::LongSide(2048), Some(TALL), open(1024, 1024));
        assert_eq!((choice.width, choice.height), (1152, 2048));
        // A portrait default stays portrait.
        let choice = choose_size(SizeRequest::LongSide(2048), None, open(768, 1024));
        assert_eq!((choice.width, choice.height), (1536, 2048));
    }

    #[test]
    fn the_largest_size_fills_image_modes_biggest_area() {
        let square = open(1024, 1024);
        let choice = choose_size(SizeRequest::Largest, None, square);
        assert_eq!((choice.width, choice.height), (4096, 4096));
        assert!(!choice.capped);
        assert_eq!(
            choice.note(None).unwrap(),
            "4096x4096 is the largest size this Blueprint makes. An upscale can make it bigger."
        );
        // No side past 4096, at any shape.
        let choice = choose_size(SizeRequest::Largest, Some(WIDE), square);
        assert_eq!((choice.width, choice.height), (4096, 2304));
        assert!(WIDE.matches(choice.width, choice.height));
        let choice = choose_size(SizeRequest::Largest, Some(ULTRA_WIDE), square);
        assert!(ULTRA_WIDE.matches(choice.width, choice.height));
        assert!(u64::from(choice.width) * u64::from(choice.height) <= 4096 * 4096);
    }

    #[test]
    fn a_size_above_the_maximum_is_the_maximum_and_says_an_upscale_goes_further() {
        let choice = choose_size(exact(8000, 6000), None, open(1024, 1024));
        assert!(choice.capped);
        assert_eq!((choice.width, choice.height), (4096, 3072));
        assert!(LANDSCAPE.matches(choice.width, choice.height));
        let note = choice.note(None).unwrap();
        assert_eq!(
            note,
            "It was asked for 8000x6000, which is more than this Blueprint makes, so it is \
             4096x3072, the largest it makes at that shape. Tell the user in one sentence \
             that it is 4096x3072, and that an upscale can make it bigger."
        );
        let choice = choose_size(named(4320, "8K"), None, open(1024, 1024));
        assert!(choice.capped);
        assert!(WIDE.matches(choice.width, choice.height));
        assert!(choice.note(None).unwrap().contains("It was asked for 8K"));
    }

    #[test]
    fn a_size_and_an_aspect_that_disagree_go_with_the_size_and_say_so() {
        let choice = choose_size(exact(1920, 1080), Some(SQUARE), open(1024, 1024));
        assert_eq!((choice.width, choice.height), (1920, 1088));
        assert_eq!(choice.overrode, Some(SQUARE));
        assert_eq!(choice.aspect, None);
        let note = choice.note(Some((1920, 1088))).unwrap();
        assert!(
            note.starts_with(
                "The size 1920x1080 is not 1:1, so the size won over the aspect. Tell the \
                 user the picture is 1920x1088, not 1:1."
            ),
            "{note}"
        );
        // A size that has the aspect is no conflict.
        let choice = choose_size(exact(2048, 1152), Some(WIDE), open(1024, 1024));
        assert_eq!(choice.overrode, None);
        assert_eq!(choice.aspect, Some(WIDE));
        // 1088 is a little more than 16:9 asks for, but well within the grid's half step
        // (SDXL's own 16:9 bucket, 1344 x 768, is further off), so it still counts.
        let choice = choose_size(exact(1920, 1080), Some(WIDE), open(1024, 1024));
        assert_eq!(choice.overrode, None);
        assert_eq!(choice.aspect, Some(WIDE));
        // A size further off than that is reported as it is.
        let choice = choose_size(exact(1920, 1152), Some(WIDE), open(1024, 1024));
        assert_eq!(choice.overrode, Some(WIDE));
        assert_eq!(choice.aspect, None);
    }

    #[test]
    fn a_size_below_the_minimum_grows_to_it() {
        let choice = choose_size(exact(100, 100), None, open(1024, 1024));
        assert_eq!((choice.width, choice.height), (256, 256));
        assert!(choice.note(None).unwrap().contains("nearest size"));
    }

    /// The default sizes and caps of every Blueprint family: each arch's stock size and
    /// caps, and Qwen Image 2512's own 1328 × 1328.
    fn families() -> Vec<(String, u32, SizeCaps)> {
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
    fn every_family_keeps_its_limits_and_the_grid() {
        let requests = [
            exact(1920, 1080),
            exact(8000, 8000),
            exact(100, 3000),
            named(720, "720p"),
            named(2160, "4K"),
            named(4320, "8K"),
            SizeRequest::LongSide(2048),
            SizeRequest::LongSide(9000),
            SizeRequest::Largest,
        ];
        let capped = SizeLimits {
            min_width: Some(512),
            max_width: Some(2048),
            min_height: Some(512),
            max_height: Some(2048),
        };
        for (family, side, caps) in families() {
            for limits in [SizeLimits::default(), capped] {
                let size = BlueprintSize {
                    width: side,
                    height: side,
                    limits,
                    caps,
                };
                for asked in requests {
                    for aspect in [None, Some(SQUARE), Some(WIDE), Some(TALL)] {
                        let choice = choose_size(asked, aspect, size);
                        let (w, h) = (choice.width, choice.height);
                        let label = format!("{family} {asked} {aspect:?} {limits:?}: {w}x{h}");
                        assert_eq!((w % caps.step, h % caps.step), (0, 0), "{label}");
                        assert!(limits.fits((w, h)), "{label}");
                        assert!(caps.fits(w, h), "{label}: over {caps:?}");
                        if let Some(checked) = choice.aspect {
                            assert!(checked.matches(w, h), "{label}");
                        }
                        // Only an exact size of another shape changes the shape asked for.
                        if let (Some(aspect), false) =
                            (aspect, matches!(asked, SizeRequest::Exact { .. }))
                        {
                            let want = f64::from(aspect.w) / f64::from(aspect.h);
                            let got = f64::from(w) / f64::from(h);
                            // A named size keeps its short side, so a coarse grid (SDXL's
                            // 64 px: 720p at 16:9 is 1280 x 704) can move it half a step.
                            let slack = 0.02 + f64::from(caps.step) / f64::from(2 * w.min(h));
                            assert!((got / want - 1.0).abs() < slack, "{label}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn the_blueprints_maximum_caps_the_largest_size() {
        let capped = BlueprintSize {
            limits: SizeLimits {
                max_width: Some(2048),
                max_height: Some(2048),
                ..SizeLimits::default()
            },
            ..open(1024, 1024)
        };
        let choice = choose_size(SizeRequest::Largest, Some(WIDE), capped);
        assert_eq!((choice.width, choice.height), (2048, 1152));
        let choice = choose_size(exact(3840, 2160), None, capped);
        assert!(choice.capped);
        assert_eq!((choice.width, choice.height), (2048, 1152));
    }

    #[test]
    fn the_largest_size_on_a_small_model_is_its_own_not_4096() {
        // RealVisXL, Animagine, Pony: about a megapixel, on SDXL's 64 px buckets.
        for arch in [RecipeArch::Sdxl, RecipeArch::Pony, RecipeArch::Illustrious] {
            let choice = choose_size(SizeRequest::Largest, None, on(arch));
            assert_eq!((choice.width, choice.height), (1024, 1024), "{arch}");
            assert!(!choice.capped, "{arch}");
            assert_eq!(
                choice.note(None).unwrap(),
                "1024x1024 is the largest size this Blueprint makes. An upscale can make it \
                 bigger."
            );
            let choice = choose_size(SizeRequest::Largest, Some(WIDE), on(arch));
            assert_eq!((choice.width, choice.height), (1344, 768), "{arch}");
            assert_eq!(choice.aspect, Some(WIDE), "{arch}");
        }
        // FLUX 3 Image Klein keeps its native 4K.
        let choice = choose_size(SizeRequest::Largest, None, on(RecipeArch::Flux3));
        assert_eq!((choice.width, choice.height), (4096, 4096));
    }

    #[test]
    fn a_size_over_the_caps_is_made_at_them_and_says_so() {
        // 4K on Krea 2 RAW: its longest side is 1024.
        let choice = choose_size(named(2160, "4K"), None, on(RecipeArch::Krea2));
        assert_eq!((choice.width, choice.height), (1024, 576));
        assert!(choice.capped);
        assert_eq!(
            choice.note(None).unwrap(),
            "It was asked for 4K, which is more than this Blueprint makes, so it is 1024x576, \
             the largest it makes at that shape. Tell the user in one sentence that it is \
             1024x576, and that an upscale can make it bigger."
        );
        // Under the old 4096 cap, but over SDXL's 1.05 megapixels: now capped.
        let choice = choose_size(exact(3000, 2000), None, on(RecipeArch::Sdxl));
        assert!(choice.capped);
        assert_eq!((choice.width, choice.height), (1216, 832));
        assert!(choice.width * choice.height <= 1_050_000);
        let choice = choose_size(SizeRequest::LongSide(4096), None, on(RecipeArch::Sdxl));
        assert!(choice.capped);
        assert_eq!((choice.width, choice.height), (1024, 1024));
        // Ideogram 4's native 2K is not over its caps.
        let choice = choose_size(SizeRequest::LongSide(2048), None, on(RecipeArch::Ideogram4));
        assert_eq!((choice.width, choice.height), (2048, 2048));
        assert!(!choice.capped);
        assert_eq!(choice.note(None), None);
        // Qwen Image 2.1's 32 px grid.
        let choice = choose_size(named(2160, "4K"), None, on(RecipeArch::QwenImage21));
        assert!(choice.capped);
        assert_eq!((choice.width % 32, choice.height % 32), (0, 0));
        assert!(on(RecipeArch::QwenImage21)
            .caps
            .fits(choice.width, choice.height));
    }

    #[test]
    fn only_a_size_over_about_four_megapixels_needs_a_choice() {
        let flux3 = on(RecipeArch::Flux3);
        for (asked, aspect, ask) in [
            (named(2160, "4K"), None, true),
            (SizeRequest::Largest, None, true),
            (exact(3000, 2000), None, true),
            (SizeRequest::LongSide(2048), None, false),
            (named(1440, "1440p"), None, false),
            (exact(2048, 2048), Some(SQUARE), false),
        ] {
            let choice = choose_size(asked, aspect, flux3);
            assert_eq!(choice.needs_a_choice(), ask, "{asked}");
        }
        // Qwen Image 2.1 at its top end (its 2400 x 1792 bucket) asks; its square 2048² and
        // Ideogram 4's largest never do.
        let qwen21 = on(RecipeArch::QwenImage21);
        let top = choose_size(SizeRequest::Largest, Some(LANDSCAPE), qwen21);
        assert_eq!((top.width, top.height), (2400, 1792));
        assert!(top.needs_a_choice());
        assert!(!choose_size(SizeRequest::Largest, None, qwen21).needs_a_choice());
        let ideogram = choose_size(SizeRequest::Largest, None, on(RecipeArch::Ideogram4));
        assert_eq!((ideogram.width, ideogram.height), (2048, 2048));
        assert!(!ideogram.needs_a_choice());
        // A small model's largest never does.
        assert!(!choose_size(SizeRequest::Largest, None, on(RecipeArch::Sdxl)).needs_a_choice());
    }

    #[test]
    fn an_upscaled_picture_says_both_sizes() {
        let flux3 = on(RecipeArch::Flux3);
        let choice = choose_upscaled_size(named(2160, "4K"), None, flux3, 4);
        assert_eq!(
            choice.note(Some((3840, 2160))).unwrap(),
            "It was made at 1920x1088, then upscaled to 3840x2160. Tell the user it is \
             3840x2160."
        );
        // The job scales it to the finished size, so that size stands before it is read.
        assert_eq!(choice.note(None), choice.note(Some((3840, 2160))));
    }

    #[test]
    fn made_smaller_then_upscaled_lands_on_the_size_asked_for() {
        let flux3 = on(RecipeArch::Flux3);
        // "2K then upscaled to 4K", with a 2x and with a 4x upscaler: made at half the
        // size, finished at exactly 4K.
        for scale in [2, 4] {
            for (asked, aspect, base, finished) in [
                (named(2160, "4K"), None, (1920, 1088), (3840, 2160)),
                (exact(3840, 2160), None, (1920, 1088), (3840, 2160)),
                (exact(4096, 4096), Some(SQUARE), (2048, 2048), (4096, 4096)),
                (SizeRequest::Largest, None, (2048, 2048), (4096, 4096)),
            ] {
                let choice = choose_upscaled_size(asked, aspect, flux3, scale);
                let label = format!("{asked} {aspect:?} {scale}x");
                assert_eq!((choice.width, choice.height), base, "{label}");
                assert_eq!(choice.upscaled_to, Some(finished), "{label}");
                assert_eq!(choice.finished(), finished, "{label}");
                assert!(!choice.capped, "{label}");
                // The upscaler never falls short of the finished size.
                assert!(base.0 * scale >= finished.0 && base.1 * scale >= finished.1);
                // The same size as the question's native choice.
                let native = choose_size(asked, aspect, flux3);
                assert_eq!((native.width, native.height), finished, "{label}");
            }
        }
        // Off the Blueprint's grid, the finished picture still has the exact pixels asked
        // for: only the size it is made at goes on the grid.
        let choice = choose_upscaled_size(exact(3000, 2000), None, flux3, 4);
        assert_eq!((choice.width, choice.height), (1504, 1008));
        assert_eq!(choice.upscaled_to, Some((3000, 2000)));
        let choice = choose_upscaled_size(named(1080, "1080p"), None, flux3, 4);
        assert_eq!(choice.upscaled_to, Some((1920, 1080)));
        assert_eq!((choice.width, choice.height), (960, 544));
        assert_eq!(
            choice.note(None).unwrap(),
            "It was made at 960x544, then upscaled to 1920x1080. Tell the user it is \
             1920x1080."
        );
    }

    #[test]
    fn a_4x_upscaler_starts_smaller_only_past_the_quick_size() {
        let flux3 = on(RecipeArch::Flux3);
        // 8K: half is 3840 x 2160, slow to make. A 4x upscaler starts at about 2K instead;
        // a 2x upscaler needs the full half.
        let choice = choose_upscaled_size(named(4320, "8K"), None, flux3, 4);
        assert_eq!(choice.upscaled_to, Some((7680, 4320)));
        assert_eq!((choice.width, choice.height), (2736, 1552));
        assert!(choice.width * 4 >= 7680 && choice.height * 4 >= 4320);
        let choice = choose_upscaled_size(named(4320, "8K"), None, flux3, 2);
        assert_eq!(choice.upscaled_to, Some((7680, 4320)));
        assert_eq!((choice.width, choice.height), (3840, 2160));
    }

    #[test]
    fn an_upscale_reaches_past_the_blueprints_own_caps() {
        // Krea 2 RAW makes no side over 1024: 4K natively is 1024 x 576, but a 4x upscaler
        // takes it to 4K, and a 2x one as far as twice its largest.
        let krea = on(RecipeArch::Krea2);
        let choice = choose_upscaled_size(named(2160, "4K"), None, krea, 4);
        assert_eq!(choice.upscaled_to, Some((3840, 2160)));
        assert_eq!((choice.width, choice.height), (1024, 576));
        assert!(!choice.capped);
        assert_eq!(
            choice.note(None).unwrap(),
            "It was made at 1024x576, then upscaled to 3840x2160. Tell the user it is \
             3840x2160."
        );
        let choice = choose_upscaled_size(named(2160, "4K"), None, krea, 2);
        assert_eq!(choice.upscaled_to, Some((2048, 1152)));
        assert_eq!((choice.width, choice.height), (1024, 576));
        assert!(choice.capped);
        assert_eq!(
            choice.note(None).unwrap(),
            "It was asked for 4K, which is more than this Blueprint makes even with an \
             upscale, so it is 2048x1152, the largest it makes that way at that shape. Tell \
             the user in one sentence that it is 2048x1152. It was made at 1024x576, then \
             upscaled to 2048x1152. Tell the user it is 2048x1152."
        );
        // Never past 8K's long side, even where the upscaler would go further.
        let choice = choose_upscaled_size(exact(16000, 9000), None, on(RecipeArch::Flux3), 4);
        let (w, h) = choice.finished();
        assert!(w.max(h) <= UPSCALED_SIDE_MAX, "{w}x{h}");
        assert!(choice.capped);
    }

    #[test]
    fn every_family_makes_its_upscale_base_within_its_limits() {
        for (family, side, caps) in families() {
            let size = BlueprintSize {
                width: side,
                height: side,
                limits: SizeLimits::default(),
                caps,
            };
            for asked in [named(2160, "4K"), exact(3840, 2160), SizeRequest::Largest] {
                for scale in [2, 4] {
                    let choice = choose_upscaled_size(asked, None, size, scale);
                    let (w, h) = (choice.width, choice.height);
                    let label = format!("{family} {asked} {scale}x: {w}x{h}");
                    assert_eq!((w % caps.step, h % caps.step), (0, 0), "{label}");
                    assert!(caps.fits(w, h), "{label}: over {caps:?}");
                    let (fw, fh) = choice.finished();
                    assert!(fw.max(fh) <= UPSCALED_SIDE_MAX, "{label}");
                    // Made smaller than it finishes, never bigger.
                    assert!(w <= fw && h <= fh, "{label}: finishes at {fw}x{fh}");
                }
            }
        }
    }
}
