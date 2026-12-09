//! End-to-end checks of [`keep_untouched`] on synthetic pictures made here, plus the
//! checked-in fixture pairs.

use super::*;
use image::{Rgb, RgbaImage};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// A colourful, textured scene with its content moved by `(sx, sy)` pixels. No grey areas,
/// so a colour swap changes nearly every pixel.
fn scene(w: u32, h: u32, sx: f32, sy: f32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let (x, y) = (x as f32 - sx, y as f32 - sy);
        let r = 128.0 + 70.0 * (x * 0.11 + y * 0.03).sin();
        let g = 128.0 + 70.0 * (y * 0.09 - x * 0.05).sin();
        let b = 128.0 + 70.0 * ((x + y) * 0.07).sin();
        Rgb([r as u8, g as u8, b as u8])
    })
}

/// Small repeatable pseudo-random numbers in `-1..1`.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 20_001) as f32 / 10_000.0 - 1.0
    }
}

/// Adds VAE-style noise of up to `amp` to every channel.
fn add_noise(img: &mut RgbImage, amp: f32, seed: u64) {
    let mut n = Noise(seed);
    for px in img.pixels_mut() {
        for c in &mut px.0 {
            *c = (f32::from(*c) + amp * n.next()).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Paints a solid rectangle.
fn paint(img: &mut RgbImage, x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 3]) {
    for y in y0..y1 {
        for x in x0..x1 {
            img.put_pixel(x, y, Rgb(colour));
        }
    }
}

/// Adds `by` to every channel of every pixel.
fn brighten(img: &mut RgbImage, by: i16) {
    for px in img.pixels_mut() {
        for c in &mut px.0 {
            *c = (i16::from(*c) + by).clamp(0, 255) as u8;
        }
    }
}

fn run(original: RgbImage, edit: RgbImage) -> Outcome {
    run_with(original, edit, &KeepUntouchedParams::default())
}

fn run_with(original: RgbImage, edit: RgbImage, p: &KeepUntouchedParams) -> Outcome {
    keep_untouched(
        &DynamicImage::ImageRgb8(original),
        &DynamicImage::ImageRgb8(edit),
        p,
    )
}

fn skipped(outcome: &Outcome) -> Option<SkipReason> {
    match outcome {
        Outcome::Skipped { reason } => Some(*reason),
        Outcome::Applied { .. } => None,
    }
}

/// The applied result's picture, mask and changed share; panics on a skip.
fn applied(outcome: Outcome) -> (RgbImage, GrayImage, f32) {
    match outcome {
        Outcome::Applied {
            image,
            change_mask,
            changed,
            ..
        } => (image, change_mask, changed),
        Outcome::Skipped { reason } => panic!("skipped: {reason:?}"),
    }
}

/// Every pixel outside the change mask is exactly the original's; returns how many there are.
fn assert_untouched_outside_mask(original: &RgbImage, out: &RgbImage, mask: &GrayImage) -> usize {
    assert_eq!(out.dimensions(), original.dimensions());
    assert_eq!(mask.dimensions(), original.dimensions());
    let mut outside = 0;
    for ((o, e), m) in original.pixels().zip(out.pixels()).zip(mask.pixels()) {
        if m.0[0] == 0 {
            outside += 1;
            assert_eq!(o, e);
        }
    }
    outside
}

fn close(a: [u8; 3], b: [u8; 3], tol: i16) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| (i16::from(*x) - i16::from(y)).abs() <= tol)
}

#[test]
fn local_recolour_is_applied_and_everything_else_stays_exact() {
    let original = scene(320, 240, 0.0, 0.0);
    let mut edit = original.clone();
    paint(&mut edit, 100, 80, 160, 140, [30, 200, 60]);
    add_noise(&mut edit, 3.0, 1);
    // Edit models hand back their own size; this one is 80%.
    let edit = imageops::resize(&edit, 256, 192, FilterType::Triangle);

    let (out, mask, changed) = applied(run(original.clone(), edit));
    let patch = (60.0 * 60.0) / (320.0 * 240.0);
    assert!(changed > patch * 0.7 && changed < patch * 1.5, "{changed}");
    let outside = assert_untouched_outside_mask(&original, &out, &mask);
    assert!(outside as f32 > 0.8 * (320.0 * 240.0), "{outside}");
    assert!(close(out.get_pixel(130, 110).0, [30, 200, 60], 12));
    assert_eq!(mask.get_pixel(130, 110).0[0], 255);
}

#[test]
fn whole_picture_restyle_is_most_changed() {
    let original = scene(256, 192, 0.0, 0.0);
    let mut edit = RgbImage::from_fn(256, 192, |x, y| {
        let [r, g, b] = original.get_pixel(x, y).0;
        Rgb([b, r, g])
    });
    add_noise(&mut edit, 3.0, 2);
    assert_eq!(skipped(&run(original, edit)), Some(SkipReason::MostChanged));
}

#[test]
fn shifted_edit_is_moved() {
    let original = scene(256, 192, 0.0, 0.0);
    let mut edit = scene(256, 192, 24.0, 0.0);
    add_noise(&mut edit, 2.0, 3);
    assert_eq!(skipped(&run(original, edit)), Some(SkipReason::Moved));
}

#[test]
fn small_shift_is_lined_up_and_applied() {
    let original = scene(256, 192, 0.0, 0.0);
    let mut edit = scene(256, 192, 5.0, -3.0);
    paint(&mut edit, 60, 60, 110, 110, [220, 40, 200]);
    let (out, mask, changed) = applied(run(original.clone(), edit));
    let patch = (50.0 * 50.0) / (256.0 * 192.0);
    assert!(changed > patch * 0.7 && changed < patch * 1.5, "{changed}");
    assert_untouched_outside_mask(&original, &out, &mask);
    assert!(close(out.get_pixel(85, 85).0, [220, 40, 200], 12));
}

#[test]
fn transparent_original_is_skipped() {
    let mut original = RgbaImage::from_fn(64, 64, |x, y| image::Rgba([x as u8, y as u8, 90, 255]));
    original.put_pixel(3, 3, image::Rgba([0, 0, 0, 0]));
    let outcome = keep_untouched(
        &DynamicImage::ImageRgba8(original),
        &DynamicImage::ImageRgb8(scene(64, 64, 0.0, 0.0)),
        &KeepUntouchedParams::default(),
    );
    assert_eq!(skipped(&outcome), Some(SkipReason::Transparent));
}

#[test]
fn solid_rgba_original_is_not_transparent() {
    let base = scene(200, 150, 0.0, 0.0);
    let original = DynamicImage::ImageRgb8(base.clone()).to_rgba8();
    let mut edit = base.clone();
    paint(&mut edit, 40, 40, 90, 90, [20, 20, 220]);
    let outcome = keep_untouched(
        &DynamicImage::ImageRgba8(original),
        &DynamicImage::ImageRgb8(edit),
        &KeepUntouchedParams::default(),
    );
    let (out, mask, _) = applied(outcome);
    assert_untouched_outside_mask(&base, &out, &mask);
}

#[test]
fn change_of_shape_is_skipped() {
    let original = scene(256, 256, 0.0, 0.0);
    let edit = scene(256, 160, 0.0, 0.0);
    assert_eq!(
        skipped(&run(original, edit)),
        Some(SkipReason::ShapeChanged)
    );
}

#[test]
fn snapped_size_within_aspect_tol_is_not_a_shape_change() {
    // 300×200 is 1.5; 296×200 is 1.48, about 1.3% off: inside the 2% tolerance.
    let original = scene(300, 200, 0.0, 0.0);
    let mut edit = original.clone();
    paint(&mut edit, 120, 60, 180, 120, [240, 240, 30]);
    let edit = imageops::resize(&edit, 296, 200, FilterType::Lanczos3);
    let (out, mask, _) = applied(run(original.clone(), edit));
    assert_untouched_outside_mask(&original, &out, &mask);
}

#[test]
fn near_identical_edit_finds_nothing() {
    let original = scene(320, 240, 0.0, 0.0);
    let mut edit = original.clone();
    add_noise(&mut edit, 5.0, 4);
    let edit = imageops::resize(&edit, 256, 192, FilterType::Triangle);
    assert_eq!(
        skipped(&run(original, edit)),
        Some(SkipReason::NothingFound)
    );
}

#[test]
fn overall_brightness_shift_still_finds_only_the_local_change() {
    let original = scene(320, 240, 0.0, 0.0);
    let mut edit = original.clone();
    brighten(&mut edit, 18);
    paint(&mut edit, 200, 40, 260, 100, [20, 60, 230]);
    add_noise(&mut edit, 3.0, 5);
    let (out, mask, changed) = applied(run(original.clone(), edit));
    let patch = (60.0 * 60.0) / (320.0 * 240.0);
    assert!(changed > patch * 0.7 && changed < patch * 1.5, "{changed}");
    let outside = assert_untouched_outside_mask(&original, &out, &mask);
    assert!(outside as f32 > 0.8 * (320.0 * 240.0), "{outside}");
}

#[test]
fn big_change_fades_towards_the_edit_by_the_soft_blend() {
    let original = scene(320, 240, 0.0, 0.0);
    // The left 45% is repainted; the rest gets a tint too faint to count as changed. Past
    // half the picture, the alignment's median would sit in the repainted area, so the
    // soft blend starts lower here than its default.
    let mut edit = original.clone();
    brighten(&mut edit, 6);
    paint(&mut edit, 0, 0, 144, 240, [240, 30, 30]);
    let p = KeepUntouchedParams {
        soft_from: 0.35,
        match_output: false,
        ..KeepUntouchedParams::default()
    };
    let (out, mask, changed) = applied(run_with(original.clone(), edit.clone(), &p));
    assert!(changed > p.soft_from && changed < p.skip_above, "{changed}");

    // Outside the change mask, out = E·m' + O·(1 − m') with m' = 1 − s.
    let s = blend::soft_strength(changed, p.soft_from, p.skip_above);
    assert!(s > 0.0 && s < 1.0);
    let mp = ((1.0 - s) * 255.0).round() as u32;
    let mut checked = 0;
    for x in 0..320 {
        for y in 0..240 {
            if mask.get_pixel(x, y).0[0] != 0 {
                continue;
            }
            let (o, e) = (original.get_pixel(x, y).0, edit.get_pixel(x, y).0);
            let want: Vec<u8> = (0..3)
                .map(|c| {
                    let (ov, ev) = (u32::from(o[c]), u32::from(e[c]));
                    ((ev * mp + ov * (255 - mp) + 127) / 255) as u8
                })
                .collect();
            assert_eq!(out.get_pixel(x, y).0.to_vec(), want);
            checked += 1;
        }
    }
    assert!(checked > 10_000, "{checked}");
}

#[test]
fn soft_blend_meets_the_skip_line_without_a_jump() {
    let p = KeepUntouchedParams::default();
    // Just under the skip line the blend keeps (almost) all of the edit, like a skip does.
    let s = blend::soft_strength(p.skip_above - 1e-4, p.soft_from, p.skip_above);
    let mask = blend::soften(&GrayImage::new(4, 4), s);
    assert!(mask.pixels().all(|m| m.0[0] == 255));
    // Just over the soft line the blend is (almost) full strength.
    let s = blend::soft_strength(p.soft_from + 1e-4, p.soft_from, p.skip_above);
    let mask = blend::soften(&GrayImage::new(4, 4), s);
    assert!(mask.pixels().all(|m| m.0[0] == 0));
}

#[test]
fn every_skip_reason_has_its_line() {
    let lines = [
        (SkipReason::OriginalMissing, "the original was deleted"),
        (
            SkipReason::Transparent,
            "the picture has a transparent background",
        ),
        (SkipReason::ShapeChanged, "the shape changed"),
        (SkipReason::Moved, "the picture moved"),
        (SkipReason::MostChanged, "most of the picture changed"),
        (SkipReason::NothingFound, "couldn't find what changed"),
    ];
    for (reason, line) in lines {
        assert_eq!(reason.message(), line);
    }
    assert_eq!(
        serde_json::to_value(SkipReason::MostChanged).unwrap(),
        "mostChanged"
    );
}

#[test]
fn analysis_size_keeps_the_shape() {
    assert_eq!(analysis_size(2048, 1024, 1024), (1024, 512));
    assert_eq!(analysis_size(1000, 1500, 1024), (683, 1024));
    assert_eq!(analysis_size(640, 480, 1024), (640, 480));
}

/// What a fixture pair's `NN_expect.json` says should happen.
#[derive(Deserialize)]
struct Expect {
    /// `"applied"`, or a skip reason as JSON names it (`"mostChanged"`, …).
    outcome: String,
    /// The allowed range of the changed share, for an applied pair.
    #[serde(default)]
    changed: Option<[f32; 2]>,
}

/// The checked-in fixture folder, one subfolder per Blueprint id.
fn fixtures_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/chat/keep_untouched/fixtures")
}

/// Every fixture pair as its Blueprint folder and its `NN`, in order.
fn fixture_pairs() -> Vec<(PathBuf, String)> {
    let Ok(blueprints) = std::fs::read_dir(fixtures_root()) else {
        return Vec::new();
    };
    let mut pairs = Vec::new();
    for dir in blueprints
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
    {
        for name in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = name.file_name().into_string().unwrap_or_default();
            if let Some(nn) = name.strip_suffix("_original.png") {
                pairs.push((dir.clone(), nn.to_owned()));
            }
        }
    }
    pairs.sort();
    pairs
}

/// Runs one fixture pair with the default settings and checks it against its
/// `NN_expect.json`, when there is one. An applied pair must also come back at the
/// original's size and, below the soft blend, keep the original's exact pixels outside the
/// change mask.
fn check_fixture_pair(dir: &Path, nn: &str) -> Result<(), String> {
    let open = |name: String| image::open(dir.join(&name)).map_err(|e| format!("{name}: {e}"));
    let original = open(format!("{nn}_original.png"))?;
    let edit = open(format!("{nn}_edit.png"))?;
    let p = KeepUntouchedParams::default();
    let (got, changed) = match keep_untouched(&original, &edit, &p) {
        Outcome::Applied {
            image,
            change_mask,
            changed,
            ..
        } => {
            if image.dimensions() != original.dimensions() {
                return Err(format!("blend is {:?}", image.dimensions()));
            }
            if changed <= p.soft_from {
                let o = original.to_rgb8();
                let drifted = o
                    .pixels()
                    .zip(image.pixels())
                    .zip(change_mask.pixels())
                    .filter(|((a, b), m)| m.0[0] == 0 && a != b)
                    .count();
                if drifted > 0 {
                    return Err(format!(
                        "{drifted} pixels outside the mask aren't the original's"
                    ));
                }
            }
            ("applied".to_owned(), Some(changed))
        }
        Outcome::Skipped { reason } => {
            let name = serde_json::to_value(reason).map_err(|e| e.to_string())?;
            (name.as_str().unwrap_or_default().to_owned(), None)
        }
    };
    let Ok(text) = std::fs::read_to_string(dir.join(format!("{nn}_expect.json"))) else {
        return Ok(());
    };
    let expect: Expect = serde_json::from_str(&text).map_err(|e| format!("expect: {e}"))?;
    if got != expect.outcome {
        return Err(format!("got {got}, expected {}", expect.outcome));
    }
    if let (Some([lo, hi]), Some(c)) = (expect.changed, changed) {
        if !(lo..=hi).contains(&c) {
            return Err(format!("changed {c} not in {lo}–{hi}"));
        }
    }
    Ok(())
}

/// Runs every `fixtures/<blueprint-id>/NN_original.png` + `NN_edit.png` pair and checks it
/// against its `NN_expect.json` when there is one. Passes when the folder holds no pairs.
///
/// A pair takes a few seconds in a debug build, so the pairs run side by side, one per core.
#[test]
fn fixture_pairs_match_their_expectations() {
    let pairs = fixture_pairs();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    let workers = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(pairs.len());
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                while let Some((dir, nn)) = pairs.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(why) = check_fixture_pair(dir, nn) {
                        let label = format!("{}/{nn}", dir.display());
                        failures.lock().unwrap().push(format!("{label}: {why}"));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The robot pair put on white (its original's colour without the alpha) is a mostly flat
/// picture. Its alignment must not take a shift from the flat background's noise: before
/// `align::MIN_GAIN` it moved the edit 6 px and zoomed it 2%, which marked the robot's
/// whole outline as changed (16.5% instead of about 9.5%).
#[test]
fn robot_on_white_lines_up_without_a_move() {
    let dir = fixtures_root().join("flux3-image-klein");
    let original = image::open(dir.join("10_original.png")).unwrap().to_rgb8();
    let edit = image::open(dir.join("10_edit.png")).unwrap();
    let outcome = keep_untouched(
        &DynamicImage::ImageRgb8(original.clone()),
        &edit,
        &KeepUntouchedParams::default(),
    );
    let (out, mask, changed) = applied(outcome);
    // The hard hat, plus the head outline under it that the model redrew.
    assert!((0.07..=0.12).contains(&changed), "{changed}");
    assert_untouched_outside_mask(&original, &out, &mask);
}

/// Real edits moved by hand by a few pixels, as some Edit models do, are lined up again and
/// measure the same as unmoved. The median score of a smooth picture drops little at the
/// true shift (0.46 ΔE for 03, 0.18 for 09), so a margin between moves stopped the search
/// a pixel short and outlined every edge: 03 measured 12% and 09 20% changed.
#[test]
fn a_shifted_real_edit_is_lined_up() {
    let dir = fixtures_root().join("flux3-image-klein");
    let check = |nn: &str, (sx, sy): (i32, i32), lo: f32, hi: f32| {
        let original = image::open(dir.join(format!("{nn}_original.png"))).unwrap();
        let edit = image::open(dir.join(format!("{nn}_edit.png")))
            .unwrap()
            .to_rgb8();
        let (w, h) = edit.dimensions();
        let shifted = RgbImage::from_fn(w, h, |x, y| {
            let x = (x as i32 - sx).clamp(0, w as i32 - 1) as u32;
            let y = (y as i32 - sy).clamp(0, h as i32 - 1) as u32;
            *edit.get_pixel(x, y)
        });
        let outcome = keep_untouched(
            &original,
            &DynamicImage::ImageRgb8(shifted),
            &KeepUntouchedParams::default(),
        );
        let (_, _, changed) = applied(outcome);
        assert!(
            (lo..=hi).contains(&changed),
            "{nn} moved by ({sx}, {sy}): changed {changed}"
        );
    };
    // The same ranges as their `NN_expect.json`.
    std::thread::scope(|s| {
        s.spawn(|| check("03", (3, -1), 0.06, 0.09));
        s.spawn(|| check("09", (5, 3), 0.001, 0.0025));
    });
}

/// Timing on a 2 MP original with a ~1 MP edit. Run it with
/// `cargo test --release -- --ignored keep_untouched_timing --nocapture`.
#[test]
#[ignore = "timing: run in release with --ignored"]
fn keep_untouched_timing() {
    let original = scene(1632, 1224, 0.0, 0.0);
    let mut edit = original.clone();
    paint(&mut edit, 500, 400, 800, 700, [30, 200, 60]);
    add_noise(&mut edit, 3.0, 6);
    let edit = imageops::resize(&edit, 1184, 888, FilterType::Triangle);
    let (o, e) = (
        DynamicImage::ImageRgb8(original),
        DynamicImage::ImageRgb8(edit),
    );
    let p = KeepUntouchedParams::default();
    let start = std::time::Instant::now();
    let outcome = keep_untouched(&o, &e, &p);
    let took = start.elapsed();
    println!("keep_untouched on a 1632×1224 original: {took:?}");
    assert!(skipped(&outcome).is_none());
    if !cfg!(debug_assertions) {
        assert!(took.as_secs_f32() < 1.0, "took {took:?}");
    }
}
