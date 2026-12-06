//! `generate_image`: new pictures from words, on the thread's Blueprint
//! ([`super::thread_blueprint`]).
//!
//! The job always gets `seed: 0`, so each picture gets its own random seed (the queue picks
//! them, `generate::plan_batch`), and the count the call gave: 1 unless the user asked for
//! more, at most [`super::schema::COUNT_MAX`]. The prompt runs as written: the host queues
//! with wildcards off, so braces are never expanded.
//!
//! # Shape to size
//!
//! Blueprints have one default size and no size presets, so this rule turns the call's
//! `shape` into a width and a height:
//! - No shape: the Blueprint's default size, as it is (no `width` or `height` is sent).
//! - A shape: square is 1:1, portrait 3:4 and landscape 4:3. The picture keeps the
//!   Blueprint's default pixel area (width × height), and each side is rounded to the
//!   nearest multiple of the Blueprint's size step, or of [`SIZE_STEP_FALLBACK`] (64) when
//!   it sets none. No Blueprint sets one today, and 64 suits every arch's latent and patch
//!   sizes.
//! - When the Blueprint's default already has the asked shape, it is used as it is, so a
//!   square on a 1328 × 1328 Blueprint stays 1328 × 1328 rather than rounding to 1344.
//!
//! On a 1024 × 1024 Blueprint: square 1024 × 1024, portrait 896 × 1152, landscape
//! 1152 × 896.

use super::args::Shape;
use super::host::BlueprintSize;
use super::{thread_blueprint, GenerateSpec, JobSpec, Stop, ToolContext, ToolHost, ToolStep};
use serde_json::json;
use std::collections::HashMap;

/// The step picture sides are rounded to when the Blueprint sets none.
pub(crate) const SIZE_STEP_FALLBACK: u32 = 64;

/// `shape`'s width and height parts: 1:1, 3:4 or 4:3.
fn ratio(shape: Shape) -> (u32, u32) {
    match shape {
        Shape::Square => (1, 1),
        Shape::Portrait => (3, 4),
        Shape::Landscape => (4, 3),
    }
}

/// The width and height for `shape` on a Blueprint whose default is `size` (see the
/// module's shape-to-size rule).
pub(crate) fn size_for_shape(shape: Shape, size: BlueprintSize) -> (u32, u32) {
    let (rw, rh) = ratio(shape);
    if u64::from(size.width) * u64::from(rh) == u64::from(size.height) * u64::from(rw) {
        return (size.width, size.height);
    }
    let step = f64::from(
        size.step
            .filter(|step| *step > 0)
            .unwrap_or(SIZE_STEP_FALLBACK),
    );
    let area = f64::from(size.width) * f64::from(size.height);
    let height = (area * f64::from(rh) / f64::from(rw)).sqrt();
    let width = height * f64::from(rw) / f64::from(rh);
    let snap = |side: f64| ((side / step).round().max(1.0) * step) as u32;
    (snap(width), snap(height))
}

/// The plan for `generate_image` with `prompt`, `shape` and `count`.
///
/// # Errors
/// [`Stop::Result`] when no Blueprint can make it ([`thread_blueprint`]) or the host can't
/// read what it needs.
pub(crate) fn plan(
    prompt: &str,
    shape: Option<Shape>,
    count: u32,
    ctx: &ToolContext<'_>,
    host: &impl ToolHost,
) -> Result<ToolStep, Stop> {
    let blueprints = host.blueprints().map_err(Stop::message)?;
    let blueprint = thread_blueprint(ctx.settings, &blueprints)?;
    let mut values = HashMap::from([
        ("prompt".to_string(), json!(prompt)),
        ("seed".to_string(), json!(0)),
    ]);
    if let Some(shape) = shape {
        let size = host.blueprint_size(&blueprint.id).map_err(Stop::message)?;
        let (width, height) = size_for_shape(shape, size);
        values.insert("width".into(), json!(width));
        values.insert("height".into(), json!(height));
    }
    Ok(ToolStep::Queue(vec![JobSpec::Generate(GenerateSpec {
        blueprint_id: blueprint.id.clone(),
        values: values.into(),
        count,
        keep_untouched: None,
    })]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(width: u32, height: u32) -> BlueprintSize {
        BlueprintSize {
            width,
            height,
            step: None,
        }
    }

    #[test]
    fn each_shape_keeps_the_default_area_rounded_to_64() {
        let square = size(1024, 1024);
        assert_eq!(size_for_shape(Shape::Square, square), (1024, 1024));
        assert_eq!(size_for_shape(Shape::Portrait, square), (896, 1152));
        assert_eq!(size_for_shape(Shape::Landscape, square), (1152, 896));
        for shape in [Shape::Square, Shape::Portrait, Shape::Landscape] {
            let (w, h) = size_for_shape(shape, square);
            assert_eq!((w % 64, h % 64), (0, 0), "{shape:?}");
            // Within a step's worth of the original area.
            let area = f64::from(w) * f64::from(h);
            assert!(
                (area / (1024.0 * 1024.0) - 1.0).abs() < 0.07,
                "{shape:?}: {area}"
            );
        }
    }

    #[test]
    fn a_default_that_already_has_the_shape_is_kept() {
        // Qwen Image 2512 makes 1328 x 1328, which isn't a multiple of 64.
        let qwen = size(1328, 1328);
        assert_eq!(size_for_shape(Shape::Square, qwen), (1328, 1328));
        assert_eq!(size_for_shape(Shape::Portrait, qwen), (1152, 1536));
        assert_eq!(size_for_shape(Shape::Landscape, qwen), (1536, 1152));
        // A portrait default asked for portrait stays; asked for square, it is squared.
        let tall = size(768, 1024);
        assert_eq!(size_for_shape(Shape::Portrait, tall), (768, 1024));
        assert_eq!(size_for_shape(Shape::Square, tall), (896, 896));
        assert_eq!(size_for_shape(Shape::Landscape, tall), (1024, 768));
    }

    #[test]
    fn the_blueprints_own_size_step_wins_over_64() {
        let stepped = BlueprintSize {
            width: 1024,
            height: 1024,
            step: Some(16),
        };
        assert_eq!(size_for_shape(Shape::Portrait, stepped), (880, 1184));
        assert_eq!(size_for_shape(Shape::Landscape, stepped), (1184, 880));
        // A zero step counts as none.
        let zero = BlueprintSize {
            step: Some(0),
            ..stepped
        };
        assert_eq!(size_for_shape(Shape::Portrait, zero), (896, 1152));
    }

    #[test]
    fn a_tiny_default_never_rounds_to_zero() {
        assert_eq!(size_for_shape(Shape::Portrait, size(40, 40)), (64, 64));
    }
}
