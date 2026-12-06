//! Labels and summaries of GPU jobs for the queue and History. Job params are read here and
//! nowhere else: the screens get the prompt, size and seed already worked out.

use crate::blueprints;
use crate::db::{GalleryItem, Job, JobKind, JobStatus};
use crate::ipc::{
    ChatJobRef, GenerateBatch, GenerateParams, JobHistorySummary, RemoveBackgroundParams,
    SelectMaskParams, UpscaleImageParams,
};
use crate::upscale::UpscaleRequest;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use tauri::AppHandle;

/// Short label for a job: the Blueprint name for generate, what an Upscale job does, the tool
/// name for Prompt Tools, "Chat" for a chat reply.
/// Blueprint names are looked up once per id in `cache`.
pub fn label_for_job_cached(
    app: &AppHandle,
    job: &Job,
    cache: &mut HashMap<String, String>,
) -> String {
    match job.kind {
        JobKind::Generate => {
            if let Ok(params) = GenerateParams::parse(&job.params_json) {
                let id = params.blueprint_id;
                if let Some(name) = cache.get(&id) {
                    return name.clone();
                }
                if let Ok(detail) = blueprints::get_detail(app, &id) {
                    if !detail.name.is_empty() {
                        cache.insert(id, detail.name.clone());
                        return detail.name;
                    }
                }
            }
            "Generate image".into()
        }
        JobKind::Upscale => UpscaleImageParams::parse(&job.params_json)
            .map_or("Upscale image", |p| upscale_label(&p.upscale))
            .into(),
        JobKind::PromptTools => prompt_tools_label(&job.params_json).into(),
        JobKind::SelectMask => crate::generate::SELECT_MASK_LABEL.into(),
        JobKind::RemoveBackground => crate::generate::REMOVE_BACKGROUND_LABEL.into(),
        JobKind::Chat => "Chat".into(),
    }
}

/// `"the dog"`: what a Select by name job looks for, quoted, for its queue chip and History.
fn select_mask_prompt(params_json: &str) -> Option<String> {
    let params = SelectMaskParams::parse(params_json).ok()?;
    let query = params.query.trim();
    (!query.is_empty()).then(|| format!("\"{}\"", truncate_prompt(query, 160)))
}

/// The prompt of the image a Remove background job cuts out, for its queue chip.
fn remove_background_prompt(params_json: &str) -> Option<String> {
    let params = RemoveBackgroundParams::parse(params_json).ok()?;
    Some(params.prompt)
        .filter(|s| !s.trim().is_empty())
        .map(|s| truncate_prompt(&s, 160))
}

/// True when an Upscale job refines with Ultimate SD Upscale after enlarging (SUPIR and
/// SeedVR2 do their own refining, so the toggle does nothing for them).
fn refines(request: &UpscaleRequest) -> bool {
    request.usdu && !crate::upscale::model_refines_itself(&request.model_id)
}

/// Label of an Upscale job: whether it only enlarges, or refines too.
pub fn upscale_label(request: &UpscaleRequest) -> &'static str {
    if refines(request) {
        "Upscale + refine"
    } else {
        "Upscale image"
    }
}

/// Settings line of an Upscale job: the model, and the refine's enlarge when it is on
/// (`4x UltraSharp · refine 2×`).
fn upscale_meta(request: &UpscaleRequest) -> Option<String> {
    let mut parts = Vec::new();
    parts.extend(crate::upscale::model_name(&request.model_id).map(str::to_string));
    if refines(request) {
        // Only 2× or 4× reach the graph (`parse_upscale_opts`).
        let scale = if request.usdu_scale.unwrap_or(2) >= 4 {
            4
        } else {
            2
        };
        parts.push(format!("refine {scale}×"));
    }
    meta_line(parts)
}

/// "Image to Prompt" / "Prompt Enhancer" from a Prompt Tools job's params.
pub(super) fn prompt_tools_label(params_json: &str) -> &'static str {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(params_json) {
        // An Image to Prompt job has a `mode` too (for several images): check images first.
        if v.get("imagePaths").is_some() || v.get("imagePath").is_some() {
            return "Image to Prompt";
        }
        if v.get("prompt").is_some() || v.get("mode").is_some() {
            return "Prompt Enhancer";
        }
    }
    "Prompt Tools"
}

/// The images a Prompt Tools job's params name: an Image to Prompt job's `imagePaths`, or
/// the one `imagePath` of a job an older build queued. Empty for an enhance.
fn tool_image_paths(v: &Value) -> Vec<&str> {
    let paths: Vec<&str> = match v.get("imagePaths").and_then(Value::as_array) {
        Some(list) => list.iter().filter_map(Value::as_str).collect(),
        None => v
            .get("imagePath")
            .and_then(Value::as_str)
            .into_iter()
            .collect(),
    };
    paths.into_iter().filter(|p| !p.is_empty()).collect()
}

/// The settings a Prompt Tools job shows: its format, then its mode (an enhance's, or the
/// mode an Image to Prompt set ran in; a single image ignores its mode, so none is shown).
fn tool_settings(v: &Value, images: &[&str]) -> Vec<String> {
    let text = |key: &str| v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty());
    let mut parts: Vec<String> = text("format").into_iter().map(str::to_string).collect();
    if images.len() != 1 {
        parts.extend(text("mode").map(str::to_string));
    }
    parts
}

fn truncate_prompt(s: &str, max: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn json_num(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_u64().map(|n| n as i64))
        .or_else(|| v.as_f64().map(|n| n as i64))
        .or_else(|| v.as_str()?.parse().ok())
}

/// Size (`1024×768`, only when both sides are above 0) and seed labels from a generate's
/// control values. `field` looks one value up by control id.
fn size_and_seed<'a>(
    field: impl Fn(&str) -> Option<&'a Value>,
) -> (Option<String>, Option<String>) {
    let side = |id| field(id).and_then(json_num).filter(|n| *n > 0);
    let size = side("width")
        .zip(side("height"))
        .map(|(w, h)| format!("{w}×{h}"));
    let seed = field("seed").and_then(json_num).map(|s| s.to_string());
    (size, seed)
}

/// A generate's `values.img2img` when it started from an image (a Vary), else `None`.
fn img2img_of<'a>(field: impl Fn(&str) -> Option<&'a Value>) -> Option<&'a Value> {
    field(crate::recipe::IMG2IMG_KEY).filter(|v| v.is_object())
}

/// `vary 60%`: how much of its start image a Vary redrew. An inpaint (a mask) says
/// `inpaint 100%`, an outpaint `outpaint 100%`. An edit redraws nothing, so it says `edit`.
fn vary_label(img2img: &Value) -> String {
    let denoise = img2img
        .get("denoise")
        .and_then(Value::as_f64)
        .unwrap_or(crate::recipe::IMG2IMG_DENOISE_DEFAULT);
    let request = serde_json::from_value::<crate::recipe::Img2ImgRequest>(img2img.clone()).ok();
    if request.as_ref().is_some_and(|r| r.edit) {
        return "edit".into();
    }
    let kind = match &request {
        Some(r) if r.growth().is_some() => "outpaint",
        Some(r) if r.mask().is_some() => "inpaint",
        _ => "vary",
    };
    format!("{kind} {}%", (denoise * 100.0).round() as i64)
}

/// `controlnet depth`: what a generate's control image showed, when it had one (`None` for a
/// cleared or junk `values.controlnet`).
fn controlnet_label<'a>(field: impl Fn(&str) -> Option<&'a Value>) -> Option<String> {
    let request: crate::recipe::ControlNetRequest =
        serde_json::from_value(field(crate::recipe::CONTROLNET_KEY)?.clone()).ok()?;
    Some(format!("controlnet {}", request.control_type.as_str()))
}

/// `style 60%`: how strongly a generate followed its style reference picture, when it had
/// one (`None` for a cleared or junk `values.styleReference`).
fn style_label<'a>(field: impl Fn(&str) -> Option<&'a Value>) -> Option<String> {
    let request: crate::recipe::StyleReferenceRequest =
        serde_json::from_value(field(crate::recipe::STYLE_REFERENCE_KEY)?.clone()).ok()?;
    Some(format!(
        "style {}%",
        (request.strength_or_default() * 100.0).round() as i64
    ))
}

/// `parts` joined with ` · `, or `None` when there are none.
fn meta_line(parts: Vec<String>) -> Option<String> {
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Prompt and settings lines for a queue chip, from a job's stored params.
pub(super) fn summarize_params(
    kind: JobKind,
    params_json: &str,
) -> (Option<String>, Option<String>) {
    if kind == JobKind::Generate {
        let Ok(GenerateParams { values, batch, .. }) = GenerateParams::parse(params_json) else {
            return (None, None);
        };
        let values = values.0;
        let prompt = values
            .get("prompt")
            .and_then(|p| p.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| truncate_prompt(s, 160));
        let (size, seed) = size_and_seed(|id| values.get(id));
        let mut parts = Vec::new();
        parts.extend(size);
        if let Some(seed) = seed {
            parts.push(format!("seed {seed}"));
        }
        parts.extend(img2img_of(|id| values.get(id)).map(vary_label));
        parts.extend(controlnet_label(|id| values.get(id)));
        parts.extend(style_label(|id| values.get(id)));
        if let Some(batch) = batch {
            parts.push(format!("{} of {}", batch.index + 1, batch.count));
        }
        return (prompt, meta_line(parts));
    }
    if kind == JobKind::Upscale {
        let Ok(params) = UpscaleImageParams::parse(params_json) else {
            return (None, None);
        };
        let prompt = Some(params.prompt.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| truncate_prompt(s, 160));
        return (prompt, upscale_meta(&params.upscale));
    }
    if kind == JobKind::SelectMask {
        return (select_mask_prompt(params_json), None);
    }
    if kind == JobKind::RemoveBackground {
        return (remove_background_prompt(params_json), None);
    }
    // A chat reply's params are the conversation, not a prompt to show on a chip.
    if kind == JobKind::Chat {
        return (None, None);
    }

    // Prompt Tools
    let Ok(v) = serde_json::from_str::<Value>(params_json) else {
        return (None, None);
    };
    let prompt = v
        .get("prompt")
        .and_then(|p| p.as_str())
        .filter(|s| !s.trim().is_empty())
        .map(|s| truncate_prompt(s, 160));
    let images = tool_image_paths(&v);
    let mut parts = tool_settings(&v, &images);
    // The first image's file name; a set says how many more it reads.
    if let Some(first) = images.first() {
        let name = std::path::Path::new(first)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(first);
        parts.push(match images.len() {
            1 => name.to_string(),
            n => format!("{name} +{}", n - 1),
        });
    }
    (prompt, meta_line(parts))
}

/// The batch a generate job belongs to, read from its stored params.
pub(super) fn generate_batch(kind: JobKind, params_json: &str) -> Option<GenerateBatch> {
    if kind != JobKind::Generate {
        return None;
    }
    GenerateParams::parse(params_json).ok()?.batch
}

/// The chat message whose turn queued `job`, read from the `chat` field of its stored params
/// (every params type Chat queues has one: generate, upscale, Select by name and Remove
/// background). `None` for a job the Image screens queued, and for params that don't parse.
pub fn job_chat_ref(job: &Job) -> Option<ChatJobRef> {
    /// Only the marker: the rest of the params is skipped, not parsed.
    #[derive(Deserialize)]
    struct Marker {
        #[serde(default)]
        chat: Option<ChatJobRef>,
    }
    serde_json::from_str::<Marker>(&job.params_json).ok()?.chat
}

/// What History shows for a finished job, from its stored params and `first_image` (the
/// first gallery row it made, if any).
pub fn history_summary(
    kind: JobKind,
    status: JobStatus,
    params_json: &str,
    first_image: Option<&GalleryItem>,
) -> JobHistorySummary {
    match kind {
        JobKind::Generate => generate_history(status, params_json, first_image),
        JobKind::Upscale => upscale_history(status, params_json, first_image),
        JobKind::PromptTools => prompt_tools_history(params_json),
        JobKind::SelectMask => select_mask_history(params_json),
        JobKind::RemoveBackground => remove_background_history(status, params_json, first_image),
        // History leaves chat replies out (`Db::list_history_page`); the thread shows them.
        JobKind::Chat => JobHistorySummary::default(),
    }
}

/// A Select by name run: what it looked for, in the picture it looked in. Its mask went to
/// the mask editor, so there is nothing to retry from History.
fn select_mask_history(params_json: &str) -> JobHistorySummary {
    JobHistorySummary {
        prompt: select_mask_prompt(params_json),
        input_image_path: SelectMaskParams::parse(params_json)
            .ok()
            .map(|p| p.image_path)
            .filter(|p| !p.is_empty()),
        ..JobHistorySummary::default()
    }
}

/// A Remove background job: the prompt of the picture it cut out (its own record when it
/// saved one), and that picture.
fn remove_background_history(
    status: JobStatus,
    params_json: &str,
    first_image: Option<&GalleryItem>,
) -> JobHistorySummary {
    let params = RemoveBackgroundParams::parse(params_json).ok();
    let image_prompt = first_image
        .and_then(|item| serde_json::from_str::<Value>(&item.metadata_json).ok())
        .and_then(|record| record.get("prompt")?.as_str().map(str::to_string));
    JobHistorySummary {
        prompt: image_prompt
            .or_else(|| params.as_ref().map(|p| p.prompt.clone()))
            .filter(|s| !s.trim().is_empty()),
        input_image_path: params
            .as_ref()
            .map(|p| p.source_path.clone())
            .filter(|p| !p.is_empty()),
        can_retry: params.is_some() && matches!(status, JobStatus::Failed | JobStatus::Cancelled),
        ..JobHistorySummary::default()
    }
}

/// An Upscale job's prompt and settings. Its source image stands in for a result it never
/// saved. No size or seed: the stored values are the source's, not the enlarged image's.
fn upscale_history(
    status: JobStatus,
    params_json: &str,
    first_image: Option<&GalleryItem>,
) -> JobHistorySummary {
    let params = UpscaleImageParams::parse(params_json).ok();
    let image_prompt = first_image
        .and_then(|item| serde_json::from_str::<Value>(&item.metadata_json).ok())
        .and_then(|record| record.get("prompt")?.as_str().map(str::to_string));
    let prompt = image_prompt
        .or_else(|| params.as_ref().map(|p| p.prompt.clone()))
        .filter(|s| !s.trim().is_empty());
    JobHistorySummary {
        prompt,
        input_image_path: params
            .as_ref()
            .map(|p| p.source_path.clone())
            .filter(|p| !p.is_empty()),
        meta_line: params.as_ref().and_then(|p| upscale_meta(&p.upscale)),
        can_retry: params.is_some() && matches!(status, JobStatus::Failed | JobStatus::Cancelled),
        ..JobHistorySummary::default()
    }
}

/// A generate's prompt, size and seed. A saved image's own record says what made it; a job
/// with no image (failed, cancelled, or its images deleted) shows the params it was queued
/// with, so a crash never loses the prompt.
fn generate_history(
    status: JobStatus,
    params_json: &str,
    first_image: Option<&GalleryItem>,
) -> JobHistorySummary {
    let params = GenerateParams::parse(params_json).ok();
    let image_record = first_image
        .and_then(|item| serde_json::from_str::<Value>(&item.metadata_json).ok())
        .filter(Value::is_object);
    // Same shape as an image record: `prompt` beside the control `values`.
    let source = image_record.unwrap_or_else(|| match &params {
        Some(p) => json!({ "prompt": p.values.0.get("prompt"), "values": p.values.0 }),
        None => Value::Null,
    });
    let prompt = source
        .get("prompt")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string);
    let values = source.get("values");
    let (size_label, seed_label) = size_and_seed(|id| values?.get(id));
    let img2img = img2img_of(|id| values?.get(id));
    let mut parts = Vec::new();
    parts.extend(size_label.clone());
    parts.extend(seed_label.as_ref().map(|s| format!("seed {s}")));
    parts.extend(img2img.map(vary_label));
    parts.extend(controlnet_label(|id| values?.get(id)));
    parts.extend(style_label(|id| values?.get(id)));
    JobHistorySummary {
        prompt,
        size_label,
        seed_label,
        // A Vary shows the image it started from.
        input_image_path: img2img
            .and_then(|v| v.get("path")?.as_str())
            .filter(|p| !p.is_empty())
            .map(str::to_string),
        meta_line: meta_line(parts),
        can_retry: params.is_some() && matches!(status, JobStatus::Failed | JobStatus::Cancelled),
        ..JobHistorySummary::default()
    }
}

/// A Prompt Tools run's input and output. An enhance (a text idea, no image) shows both; Image
/// to Prompt shows its source image and the prompt it wrote.
fn prompt_tools_history(params_json: &str) -> JobHistorySummary {
    let Ok(v) = serde_json::from_str::<Value>(params_json) else {
        return JobHistorySummary::default();
    };
    fn text(value: Option<&Value>) -> Option<&str> {
        value.and_then(Value::as_str)
    }
    let result = v.get("result");
    let output_prompt = text(result.and_then(|r| r.get("prompt"))).map(str::to_string);
    let images = tool_image_paths(&v);
    // A set shows its first image, and says how many it read.
    let input_image_path = images.first().map(|p| (*p).to_string());
    let idea = text(v.get("prompt"));
    let is_enhance = idea.is_some()
        && input_image_path.is_none()
        && (text(result.and_then(|r| r.get("format"))) == Some("enhance")
            || v.get("mode").is_some_and(|m| !m.is_null()));
    let input_prompt = idea
        .filter(|s| is_enhance && !s.trim().is_empty())
        .map(str::to_string);
    let prompt = if is_enhance {
        output_prompt.clone().or_else(|| input_prompt.clone())
    } else {
        output_prompt.clone()
    };
    let mut parts = tool_settings(&v, &images);
    if images.len() > 1 {
        parts.push(format!("{} images", images.len()));
    }
    JobHistorySummary {
        prompt,
        input_prompt,
        output_prompt,
        input_image_path,
        is_enhance,
        meta_line: meta_line(parts),
        ..JobHistorySummary::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_summary_shows_prompt_size_and_seed() {
        let params = r#"{"blueprintId":"b","values":{"prompt":" a cat ","width":1024,"height":"768","seed":7}}"#;
        let (prompt, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(prompt.as_deref(), Some("a cat"));
        assert_eq!(meta.as_deref(), Some("1024×768 · seed 7"));
        assert_eq!(generate_batch(JobKind::Generate, params), None);
    }

    #[test]
    fn a_vary_says_how_much_it_redraws_and_shows_its_start_image() {
        let params = r#"{"blueprintId":"b","values":{"prompt":"a cat","seed":7,"img2img":{"path":"C:/gallery/start.png","denoise":0.35}}}"#;
        let (_, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(meta.as_deref(), Some("seed 7 · vary 35%"));

        let failed = history_summary(JobKind::Generate, JobStatus::Failed, params, None);
        assert_eq!(failed.meta_line.as_deref(), Some("seed 7 · vary 35%"));
        assert_eq!(
            failed.input_image_path.as_deref(),
            Some("C:/gallery/start.png")
        );

        // No denoise sent: the default. A cleared start image (null) is no Vary.
        let default = r#"{"blueprintId":"b","values":{"img2img":{"path":"a.png"}}}"#;
        assert_eq!(
            summarize_params(JobKind::Generate, default).1.as_deref(),
            Some("vary 60%")
        );
        let cleared = r#"{"blueprintId":"b","values":{"seed":1,"img2img":null}}"#;
        assert_eq!(
            summarize_params(JobKind::Generate, cleared).1.as_deref(),
            Some("seed 1")
        );
        let plain = history_summary(JobKind::Generate, JobStatus::Failed, cleared, None);
        assert_eq!(plain.input_image_path, None);
    }

    #[test]
    fn an_inpaint_or_outpaint_says_so() {
        let meta = |img2img: &str| {
            let params = format!(r#"{{"blueprintId":"b","values":{{"img2img":{img2img}}}}}"#);
            summarize_params(JobKind::Generate, &params).1
        };
        assert_eq!(
            meta(r#"{"path":"a.png","denoise":1,"maskPath":"m.png"}"#).as_deref(),
            Some("inpaint 100%")
        );
        assert_eq!(
            meta(r#"{"path":"a.png","denoise":0.8,"maskPath":"m.png","outpaint":{"left":64}}"#)
                .as_deref(),
            Some("outpaint 80%")
        );
        // A blank mask and an outpaint of nothing are a plain Vary.
        assert_eq!(
            meta(r#"{"path":"a.png","denoise":0.5,"maskPath":"","outpaint":{"left":0}}"#)
                .as_deref(),
            Some("vary 50%")
        );
    }

    #[test]
    fn an_edit_says_so_and_shows_its_picture() {
        let params = r#"{"blueprintId":"b","values":{"prompt":"make the sky purple","seed":7,"img2img":{"path":"C:/gallery/sky.png","edit":true}}}"#;
        let (prompt, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(prompt.as_deref(), Some("make the sky purple"));
        assert_eq!(meta.as_deref(), Some("seed 7 · edit"));
        let failed = history_summary(JobKind::Generate, JobStatus::Failed, params, None);
        assert_eq!(
            failed.input_image_path.as_deref(),
            Some("C:/gallery/sky.png")
        );
    }

    #[test]
    fn a_controlnet_generate_says_what_its_control_image_shows() {
        let params = r#"{"blueprintId":"b","values":{"seed":7,"img2img":{"path":"s.png","denoise":0.5},"controlnet":{"path":"C:/gallery/pose.png","controlType":"pose","model":"p.safetensors","strength":0.8}}}"#;
        let (_, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(meta.as_deref(), Some("seed 7 · vary 50% · controlnet pose"));
        let failed = history_summary(JobKind::Generate, JobStatus::Failed, params, None);
        assert_eq!(
            failed.meta_line.as_deref(),
            Some("seed 7 · vary 50% · controlnet pose")
        );
        // The history thumbnail stays the Vary's start image.
        assert_eq!(failed.input_image_path.as_deref(), Some("s.png"));

        // Cleared (null) or junk: no label.
        for junk in [r#"null"#, r#"{"path":"a.png"}"#, r#""a.png""#] {
            let params =
                format!(r#"{{"blueprintId":"b","values":{{"seed":1,"controlnet":{junk}}}}}"#);
            assert_eq!(
                summarize_params(JobKind::Generate, &params).1.as_deref(),
                Some("seed 1"),
                "{junk}"
            );
        }
    }

    #[test]
    fn a_style_reference_generate_says_how_strongly_it_follows_the_picture() {
        let params = r#"{"blueprintId":"b","values":{"seed":3,"controlnet":{"path":"c.png","controlType":"depth","model":"d.safetensors"},"styleReference":{"path":"C:/gallery/look.png","strength":0.75}}}"#;
        let (_, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(
            meta.as_deref(),
            Some("seed 3 · controlnet depth · style 75%")
        );
        let done = history_summary(JobKind::Generate, JobStatus::Completed, params, None);
        assert_eq!(
            done.meta_line.as_deref(),
            Some("seed 3 · controlnet depth · style 75%")
        );
        // The default strength when none was sent; cleared or junk says nothing.
        let default =
            r#"{"blueprintId":"b","values":{"seed":1,"styleReference":{"path":"a.png"}}}"#;
        assert_eq!(
            summarize_params(JobKind::Generate, default).1.as_deref(),
            Some("seed 1 · style 60%")
        );
        for junk in [r#"null"#, r#"{"strength":0.5}"#, r#""a.png""#] {
            let params =
                format!(r#"{{"blueprintId":"b","values":{{"seed":1,"styleReference":{junk}}}}}"#);
            assert_eq!(
                summarize_params(JobKind::Generate, &params).1.as_deref(),
                Some("seed 1"),
                "{junk}"
            );
        }
    }

    #[test]
    fn a_batch_job_says_where_it_sits_in_its_batch() {
        let params =
            r#"{"blueprintId":"b","values":{"seed":8},"batch":{"id":"x","index":1,"count":4}}"#;
        let (_, meta) = summarize_params(JobKind::Generate, params);
        assert_eq!(meta.as_deref(), Some("seed 8 · 2 of 4"));
        assert_eq!(
            generate_batch(JobKind::Generate, params),
            Some(GenerateBatch {
                id: "x".into(),
                index: 1,
                count: 4
            })
        );
        assert_eq!(generate_batch(JobKind::PromptTools, params), None);
    }

    #[test]
    fn prompt_tools_labels_and_summary() {
        let image = r#"{"imagePath":"C:/tmp/photo.png","format":"flux"}"#;
        assert_eq!(prompt_tools_label(image), "Image to Prompt");
        assert_eq!(
            summarize_params(JobKind::PromptTools, image).1.as_deref(),
            Some("flux · photo.png")
        );
        assert_eq!(
            prompt_tools_label(r#"{"prompt":"x","mode":"expand"}"#),
            "Prompt Enhancer"
        );
        assert_eq!(prompt_tools_label("not json"), "Prompt Tools");
    }

    #[test]
    fn an_image_to_prompt_set_is_named_and_summed_up() {
        // It has a `mode`, like an enhance, but names images: Image to Prompt.
        let set = r#"{"imagePaths":["C:/tmp/a.png","C:/tmp/b.png","C:/tmp/c.png"],"format":"general","mode":"difference","result":{"prompt":"- Image 1 is a photo"}}"#;
        assert_eq!(prompt_tools_label(set), "Image to Prompt");
        assert_eq!(
            summarize_params(JobKind::PromptTools, set).1.as_deref(),
            Some("general · difference · a.png +2")
        );
        let summary = tool(set);
        assert!(!summary.is_enhance);
        assert_eq!(summary.input_image_path.as_deref(), Some("C:/tmp/a.png"));
        assert_eq!(
            summary.meta_line.as_deref(),
            Some("general · difference · 3 images")
        );
        assert_eq!(
            summary.output_prompt.as_deref(),
            Some("- Image 1 is a photo")
        );
        // A list of one image ignores its mode, so none is shown.
        let one = r#"{"imagePaths":["C:/tmp/a.png"],"format":"json","mode":"common"}"#;
        assert_eq!(prompt_tools_label(one), "Image to Prompt");
        assert_eq!(
            summarize_params(JobKind::PromptTools, one).1.as_deref(),
            Some("json · a.png")
        );
        assert_eq!(tool(one).meta_line.as_deref(), Some("json"));
    }

    fn image(metadata_json: &str) -> GalleryItem {
        GalleryItem {
            id: "g1".into(),
            job_id: Some("j1".into()),
            path: "a.png".into(),
            thumbnail_path: None,
            thumbnail_rev: 0,
            metadata_json: metadata_json.into(),
            created_at: 0,
            favorite: false,
            category: crate::media::MediaCategory::Image,
        }
    }

    const GENERATE: &str = r#"{"blueprintId":"b","values":{"prompt":"a red fox","width":832,"height":1216,"seed":42}}"#;

    const UPSCALE: &str = r#"{"sourceId":"g0","sourcePath":"C:/gallery/fox.png","prompt":"a red fox","upscale":{"modelId":"4x-ultrasharp","usdu":true,"usduScale":4}}"#;

    #[test]
    fn an_upscale_job_says_what_it_runs() {
        let (prompt, meta) = summarize_params(JobKind::Upscale, UPSCALE);
        assert_eq!(prompt.as_deref(), Some("a red fox"));
        assert_eq!(meta.as_deref(), Some("4x UltraSharp · refine 4×"));
        assert_eq!(generate_batch(JobKind::Upscale, UPSCALE), None);

        let plain = UpscaleRequest {
            model_id: "4x-ultrasharp".into(),
            ..UpscaleRequest::default()
        };
        assert_eq!(upscale_label(&plain), "Upscale image");
        assert_eq!(upscale_meta(&plain).as_deref(), Some("4x UltraSharp"));
        let refine = UpscaleRequest {
            usdu: true,
            ..plain.clone()
        };
        assert_eq!(upscale_label(&refine), "Upscale + refine");
        assert_eq!(
            upscale_meta(&refine).as_deref(),
            Some("4x UltraSharp · refine 2×")
        );
        // SUPIR and SeedVR2 refine by themselves: the toggle changes nothing.
        for model in ["supir-v0q", "seedvr2-3b"] {
            let restore = UpscaleRequest {
                model_id: model.into(),
                usdu: true,
                ..UpscaleRequest::default()
            };
            assert_eq!(upscale_label(&restore), "Upscale image", "{model}");
        }
    }

    #[test]
    fn an_upscale_shows_its_source_until_it_saves_an_image() {
        let failed = history_summary(JobKind::Upscale, JobStatus::Failed, UPSCALE, None);
        assert_eq!(
            failed,
            JobHistorySummary {
                prompt: Some("a red fox".into()),
                input_image_path: Some("C:/gallery/fox.png".into()),
                meta_line: Some("4x UltraSharp · refine 4×".into()),
                can_retry: true,
                ..JobHistorySummary::default()
            }
        );
        let done = history_summary(
            JobKind::Upscale,
            JobStatus::Completed,
            UPSCALE,
            Some(&image(r#"{"prompt":"a fox, upscaled"}"#)),
        );
        assert_eq!(done.prompt.as_deref(), Some("a fox, upscaled"));
        assert!(!done.can_retry);
        assert!(!history_summary(JobKind::Upscale, JobStatus::Failed, "{}", None).can_retry);
    }

    #[test]
    fn a_failed_or_cancelled_generate_shows_its_stored_prompt_and_can_be_retried() {
        for status in [JobStatus::Failed, JobStatus::Cancelled] {
            let summary = history_summary(JobKind::Generate, status, GENERATE, None);
            assert_eq!(
                summary,
                JobHistorySummary {
                    prompt: Some("a red fox".into()),
                    size_label: Some("832×1216".into()),
                    seed_label: Some("42".into()),
                    meta_line: Some("832×1216 · seed 42".into()),
                    can_retry: true,
                    ..JobHistorySummary::default()
                }
            );
        }
    }

    #[test]
    fn only_a_failed_or_cancelled_generate_with_readable_params_can_be_retried() {
        let completed = history_summary(JobKind::Generate, JobStatus::Completed, GENERATE, None);
        assert!(!completed.can_retry);
        assert_eq!(completed.prompt.as_deref(), Some("a red fox"));
        let unreadable = history_summary(JobKind::Generate, JobStatus::Failed, "{", None);
        assert_eq!(unreadable, JobHistorySummary::default());
        let tool = history_summary(
            JobKind::PromptTools,
            JobStatus::Failed,
            r#"{"prompt":"idea","mode":"expand"}"#,
            None,
        );
        assert!(!tool.can_retry);
    }

    #[test]
    fn a_saved_image_record_wins_over_the_params() {
        let item = image(r#"{"prompt":"hi","values":{"width":512,"height":"512","seed":9}}"#);
        let summary = history_summary(
            JobKind::Generate,
            JobStatus::Completed,
            GENERATE,
            Some(&item),
        );
        assert_eq!(summary.prompt.as_deref(), Some("hi"));
        assert_eq!(summary.meta_line.as_deref(), Some("512×512 · seed 9"));

        // An old record without a prompt shows none; an empty size or seed is left out.
        let old = image(r#"{"values":{"width":0,"height":512,"seed":""}}"#);
        let summary = history_summary(
            JobKind::Generate,
            JobStatus::Completed,
            GENERATE,
            Some(&old),
        );
        assert_eq!(summary.prompt, None);
        assert_eq!(summary.size_label, None);
        assert_eq!(summary.seed_label, None);
        assert_eq!(summary.meta_line, None);

        // A record that can't be read falls back to the params.
        let broken = image("{");
        let summary = history_summary(
            JobKind::Generate,
            JobStatus::Completed,
            GENERATE,
            Some(&broken),
        );
        assert_eq!(summary.prompt.as_deref(), Some("a red fox"));
    }

    fn tool(params: &str) -> JobHistorySummary {
        history_summary(JobKind::PromptTools, JobStatus::Completed, params, None)
    }

    #[test]
    fn an_enhance_shows_its_idea_and_result() {
        let summary = tool(
            r#"{"prompt":"idea","mode":"expand","format":"general","result":{"prompt":"enhanced","format":"enhance"}}"#,
        );
        assert_eq!(
            summary,
            JobHistorySummary {
                prompt: Some("enhanced".into()),
                input_prompt: Some("idea".into()),
                output_prompt: Some("enhanced".into()),
                is_enhance: true,
                meta_line: Some("general · expand".into()),
                ..JobHistorySummary::default()
            }
        );
        // A blank idea is not shown as input.
        let blank = tool(
            r#"{"prompt":"   ","mode":"expand","result":{"prompt":"out","format":"enhance"}}"#,
        );
        assert!(blank.is_enhance);
        assert_eq!(blank.input_prompt, None);
        // With no result (failed or cancelled), the idea is the prompt.
        let failed = tool(r#"{"prompt":"idea","mode":"expand","result":{"format":"enhance"}}"#);
        assert_eq!(failed.prompt.as_deref(), Some("idea"));
        assert_eq!(failed.output_prompt, None);
        // A prompt without a mode or an enhance result is not an enhance.
        assert!(!tool(r#"{"prompt":"idea","result":{"prompt":"done"}}"#).is_enhance);
    }

    #[test]
    fn image_to_prompt_shows_its_source_image_and_prompt() {
        let summary =
            tool(r#"{"imagePath":"/img.png","format":"json","result":{"prompt":"from image"}}"#);
        assert_eq!(
            summary,
            JobHistorySummary {
                prompt: Some("from image".into()),
                output_prompt: Some("from image".into()),
                input_image_path: Some("/img.png".into()),
                meta_line: Some("json".into()),
                ..JobHistorySummary::default()
            }
        );
        let not_text = tool(r#"{"imagePath":"/x.png","result":{"prompt":123}}"#);
        assert_eq!(not_text.prompt, None);
        assert_eq!(tool("not json"), JobHistorySummary::default());
    }

    const SELECT: &str = r#"{"imagePath":"C:/lib/prompt-tools/upload_1.png","query":"the dog"}"#;

    const CUTOUT: &str =
        r#"{"sourceId":"g0","sourcePath":"C:/gallery/fox.png","prompt":"a red fox"}"#;

    #[test]
    fn select_by_name_shows_what_it_looked_for_and_where() {
        let (prompt, meta) = summarize_params(JobKind::SelectMask, SELECT);
        assert_eq!(prompt.as_deref(), Some("\"the dog\""));
        assert_eq!(meta, None);
        let summary = history_summary(JobKind::SelectMask, JobStatus::Failed, SELECT, None);
        assert_eq!(
            summary,
            JobHistorySummary {
                prompt: Some("\"the dog\"".into()),
                input_image_path: Some("C:/lib/prompt-tools/upload_1.png".into()),
                ..JobHistorySummary::default()
            }
        );
        assert!(
            !summary.can_retry,
            "its mask goes to the editor, not History"
        );
        assert_eq!(
            history_summary(JobKind::SelectMask, JobStatus::Failed, "{}", None),
            JobHistorySummary::default()
        );
    }

    #[test]
    fn remove_background_shows_its_source_and_can_be_retried_when_it_failed() {
        let (prompt, meta) = summarize_params(JobKind::RemoveBackground, CUTOUT);
        assert_eq!(prompt.as_deref(), Some("a red fox"));
        assert_eq!(meta, None);
        assert_eq!(generate_batch(JobKind::RemoveBackground, CUTOUT), None);

        let failed = history_summary(JobKind::RemoveBackground, JobStatus::Failed, CUTOUT, None);
        assert_eq!(failed.prompt.as_deref(), Some("a red fox"));
        assert_eq!(
            failed.input_image_path.as_deref(),
            Some("C:/gallery/fox.png")
        );
        assert!(failed.can_retry);
        // Done: the saved cut-out's own record says what it shows.
        let done = history_summary(
            JobKind::RemoveBackground,
            JobStatus::Completed,
            CUTOUT,
            Some(&image(
                r#"{"prompt":"a fox, cut out","backgroundRemoved":true}"#,
            )),
        );
        assert_eq!(done.prompt.as_deref(), Some("a fox, cut out"));
        assert!(!done.can_retry);
        assert!(
            !history_summary(JobKind::RemoveBackground, JobStatus::Failed, "{}", None).can_retry
        );
    }

    #[test]
    fn a_chat_reply_shows_no_prompt_and_cannot_be_retried() {
        // Its params hold the conversation: nothing of it goes on a chip or in History.
        let params = r#"{"chat":{"threadId":"t1","messageId":"m1"},"prompt":"hi"}"#;
        assert_eq!(summarize_params(JobKind::Chat, params), (None, None));
        assert_eq!(generate_batch(JobKind::Chat, params), None);
        let summary = history_summary(JobKind::Chat, JobStatus::Failed, params, None);
        assert_eq!(summary, JobHistorySummary::default());
        assert!(!summary.can_retry);
    }
}
