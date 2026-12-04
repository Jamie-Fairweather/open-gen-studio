//! Temp image staging for Prompt Tools.

use crate::comfy;
use image::imageops::FilterType;
use image::GenericImageView;
use std::fs;
use std::path::PathBuf;
use tauri::AppHandle;
use uuid::Uuid;

/// Longest edge for Image→Prompt inputs. Larger frames can lock up QwenVL.
const PROMPT_INPUT_MAX_EDGE: u32 = 1920;

fn comfy_input_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let portable = comfy::live_portable_root_for_app(app)
        .map_err(|_| "ComfyUI portable not found - install the runtime first".to_string())?;
    let dir = portable.join("ComfyUI").join("input");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub(crate) fn stage_input_image(app: &AppHandle, image_path: &str) -> Result<String, String> {
    let src = PathBuf::from(image_path);
    if !src.is_file() {
        return Err(format!("image not found: {image_path}"));
    }

    let img = image::open(&src).map_err(|e| format!("open input image: {e}"))?;
    let (w, h) = img.dimensions();
    let input_dir = comfy_input_dir(app)?;

    if w <= PROMPT_INPUT_MAX_EDGE && h <= PROMPT_INPUT_MAX_EDGE {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("png")
            .to_ascii_lowercase();
        let filename = format!("oga_prompt_{}.{}", Uuid::new_v4().simple(), ext);
        let dest = input_dir.join(&filename);
        fs::copy(&src, &dest).map_err(|e| format!("failed to stage image: {e}"))?;
        return Ok(filename);
    }

    let resized = img.resize(
        PROMPT_INPUT_MAX_EDGE,
        PROMPT_INPUT_MAX_EDGE,
        FilterType::Triangle,
    );
    let filename = format!("oga_prompt_{}.jpg", Uuid::new_v4().simple());
    let dest = input_dir.join(&filename);
    resized
        .save_with_format(&dest, image::ImageFormat::Jpeg)
        .map_err(|e| format!("failed to stage downscaled image: {e}"))?;
    Ok(filename)
}

/// Persist bytes from the webview (upload / paste) into app temp for Comfy staging.
pub fn save_temp_image(app: &AppHandle, bytes: Vec<u8>, ext: &str) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("empty image data".into());
    }
    let ext_lower = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    let safe_ext = match ext_lower.as_str() {
        "jpg" | "jpeg" => "jpg",
        "webp" => "webp",
        "png" | "" => "png",
        other if other.len() <= 8 && other.chars().all(|c| c.is_ascii_alphanumeric()) => other,
        _ => "png",
    };
    let dir = crate::app_paths::app_data_dir(app)?.join("prompt-tools");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("upload_{}.{}", Uuid::new_v4().simple(), safe_ext));
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}
