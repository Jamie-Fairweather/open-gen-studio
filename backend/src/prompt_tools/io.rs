//! Image staging for Prompt Tools, Upscale jobs, Select by name and Remove background jobs,
//! and img2img ("Vary"), inpaint and ControlNet generates.
//!
//! Two kinds of copies exist, and neither is kept for long (they can be personal photos):
//! - An *upload* (`{library}/prompt-tools/upload_*`): an image the user dropped, pasted or
//!   picked from disk (or an inpaint mask they painted, or one Select by name made), saved so
//!   the panel (Image to Prompt, or the Studio's start or control image) can show it and run
//!   on it. It is deleted when the panel lets go of it ([`discard_upload`]) and at launch
//!   ([`sweep`]), unless a job in the queue still reads it or a saved session still shows it
//!   (the Studio's Vary start image and its mask, or a picture waiting in a Chat draft, which
//!   are kept across a restart).
//! - A *staged input* (`ComfyUI/input/oga_prompt_*`, `oga_upscale_*` for an Upscale job,
//!   `oga_img2img_*` for a Vary, `oga_mask_*` for an inpaint mask, `oga_control_*` for a
//!   ControlNet image, `oga_style_*` for a style reference picture, or `oga_segment_*` for
//!   Select by name and Remove background): the copy ComfyUI loads for one run.
//!   [`StagedInput`] deletes it when the run ends, whatever the outcome.
//!
//! Only PNG, JPEG and WebP are accepted, decided from the bytes rather than the file name
//! ([`crate::image_bytes`]).

use crate::comfy;
use crate::commands::AppState;
use crate::db::{Db, Job};
use crate::gpu_jobs::{self, JobKind};
use crate::image_bytes::{self, format_extension, UNSUPPORTED_IMAGE};
use image::imageops::FilterType;
use image::{GenericImageView, ImageFormat};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
use uuid::Uuid;

/// Longest edge for a single Image→Prompt input. Larger frames can lock up QwenVL.
const PROMPT_INPUT_MAX_EDGE: u32 = 1920;
/// Longest edge for each input when Image→Prompt reads several: every image adds its own
/// tokens to the one context, so six at full size would crowd it (and VRAM).
const PROMPT_SET_INPUT_MAX_EDGE: u32 = 1024;

/// Folder under the library holding uploads.
const UPLOADS_DIR: &str = "prompt-tools";
/// File name prefix of an upload.
const UPLOAD_PREFIX: &str = "upload_";
/// File name prefix of a Prompt Tools input staged in ComfyUI's input folder.
const STAGED_PREFIX: &str = "oga_prompt_";
/// File name prefix of an Upscale job's input staged in ComfyUI's input folder.
const UPSCALE_STAGED_PREFIX: &str = "oga_upscale_";
/// File name prefix of a Vary's start image staged in ComfyUI's input folder.
const IMG2IMG_STAGED_PREFIX: &str = "oga_img2img_";
/// File name prefix of a ControlNet's control image staged in ComfyUI's input folder.
const CONTROLNET_STAGED_PREFIX: &str = "oga_control_";
/// File name prefix of an inpaint mask staged in ComfyUI's input folder.
const MASK_STAGED_PREFIX: &str = "oga_mask_";
/// File name prefix of a style reference picture staged in ComfyUI's input folder.
const STYLE_STAGED_PREFIX: &str = "oga_style_";
/// File name prefix of a Select by name or Remove background picture staged in ComfyUI's
/// input folder.
const SEGMENT_STAGED_PREFIX: &str = "oga_segment_";
/// Every staged-input prefix, for the leftover sweep.
const STAGED_PREFIXES: [&str; 7] = [
    STAGED_PREFIX,
    UPSCALE_STAGED_PREFIX,
    IMG2IMG_STAGED_PREFIX,
    CONTROLNET_STAGED_PREFIX,
    MASK_STAGED_PREFIX,
    STYLE_STAGED_PREFIX,
    SEGMENT_STAGED_PREFIX,
];

/// Image paths in a generate's values that a queued job reads (JSON pointers under
/// `values`): the Vary start image and its inpaint mask, the ControlNet control image and
/// the style reference picture.
const GENERATE_IMAGE_FIELDS: [&str; 4] = [
    "/img2img/path",
    "/img2img/maskPath",
    "/controlnet/path",
    "/styleReference/path",
];

/// True for a file name with an extension Prompt Tools writes.
fn has_image_extension(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["png", "jpg", "jpeg", "webp"]
        .iter()
        .any(|ext| lower.ends_with(&format!(".{ext}")))
}

fn comfy_input_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let portable = comfy::live_portable_root_for_app(app)
        .map_err(|_| "ComfyUI portable not found - install the runtime first".to_string())?;
    Ok(portable.join("ComfyUI").join("input"))
}

fn uploads_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join(UPLOADS_DIR))
}

/// The copy of an input image ComfyUI loads for one run. Dropping it deletes the file, so a
/// run that ends any way (done, failed, cancelled) leaves nothing behind.
#[derive(Debug)]
pub(crate) struct StagedInput {
    path: PathBuf,
}

impl StagedInput {
    /// The name ComfyUI's `LoadImage` node is given.
    pub(crate) fn filename(&self) -> String {
        self.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

impl Drop for StagedInput {
    fn drop(&mut self) {
        if let Err(e) = fs::remove_file(&self.path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                log::warn!("couldn't delete {}: {e}", self.path.display());
            }
        }
    }
}

/// Copy each of `image_paths` into ComfyUI's input folder for one Image to Prompt run, in
/// order, each shrunk when too large ([`prompt_input_max_edge`]). All or nothing: when one
/// image fails its checks, the copies already made are deleted and the error names it.
///
/// # Errors
/// When an image is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_input_images(
    app: &AppHandle,
    image_paths: &[String],
) -> Result<Vec<StagedInput>, String> {
    let input_dir = comfy_input_dir(app)?;
    stage_prompt_inputs(image_paths, &input_dir)
}

/// Copy the pictures of one chat model call into ComfyUI's input folder, in order: each
/// `(path, max_side)` shrunk so its longest side is at most `max_side`, the size the chat's
/// token budget gave it (`PicturePart::max_side` in `chat::agent::conversation`). A picture
/// with no size, or a larger one, is held to Image to Prompt's single-image edge, past which
/// the model can lock up. All or nothing, like [`stage_input_images`].
///
/// # Errors
/// When a picture is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_chat_images(
    app: &AppHandle,
    pictures: &[(String, Option<u32>)],
) -> Result<Vec<StagedInput>, String> {
    let input_dir = comfy_input_dir(app)?;
    stage_chat_inputs(pictures, &input_dir)
}

/// Longest edge for each Image→Prompt input when a run reads `count` images. Several
/// images share the model's context, so each is kept smaller than a single one.
fn prompt_input_max_edge(count: usize) -> u32 {
    if count > 1 {
        PROMPT_SET_INPUT_MAX_EDGE
    } else {
        PROMPT_INPUT_MAX_EDGE
    }
}

/// [`stage_input_images`] into `input_dir`.
fn stage_prompt_inputs(
    image_paths: &[String],
    input_dir: &Path,
) -> Result<Vec<StagedInput>, String> {
    let max_edge = prompt_input_max_edge(image_paths.len());
    let sized: Vec<(&str, u32)> = image_paths
        .iter()
        .map(|path| (path.as_str(), max_edge))
        .collect();
    stage_sized_inputs(&sized, input_dir)
}

/// [`stage_chat_images`] into `input_dir`.
fn stage_chat_inputs(
    pictures: &[(String, Option<u32>)],
    input_dir: &Path,
) -> Result<Vec<StagedInput>, String> {
    let sized: Vec<(&str, u32)> = pictures
        .iter()
        .map(|(path, max_side)| {
            let edge = max_side.map_or(PROMPT_INPUT_MAX_EDGE, |side| {
                side.clamp(1, PROMPT_INPUT_MAX_EDGE)
            });
            (path.as_str(), edge)
        })
        .collect();
    stage_sized_inputs(&sized, input_dir)
}

/// Copy each `(path, max_edge)` into `input_dir` as a Prompt Tools input, in order, each
/// shrunk to its own edge. When one fails, the copies already made are deleted and, when
/// there are several, the error says which.
fn stage_sized_inputs(
    images: &[(&str, u32)],
    input_dir: &Path,
) -> Result<Vec<StagedInput>, String> {
    images
        .iter()
        .enumerate()
        .map(|(i, (path, max_edge))| {
            stage_into(Path::new(path), input_dir, STAGED_PREFIX, Some(*max_edge)).map_err(|e| {
                if images.len() > 1 {
                    format!("Image {}: {e}", i + 1)
                } else {
                    e
                }
            })
        })
        // Stops at the first failure; the copies collected so far are dropped (deleted).
        .collect()
}

/// Copy `image_path` into ComfyUI's input folder for one Upscale run, at full size: the job
/// enlarges exactly the image the user picked.
///
/// # Errors
/// When the image is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_upscale_input(
    app: &AppHandle,
    image_path: &Path,
) -> Result<StagedInput, String> {
    let input_dir = comfy_input_dir(app)?;
    stage_into(image_path, &input_dir, UPSCALE_STAGED_PREFIX, None)
}

/// Copy `image_path` into ComfyUI's input folder as a Vary's start image, at full size: the
/// graph scales it to the job's size itself, and an inpaint pastes its result back onto it
/// at that full size.
///
/// # Errors
/// When the image is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_img2img_input(
    app: &AppHandle,
    image_path: &Path,
) -> Result<StagedInput, String> {
    let input_dir = comfy_input_dir(app)?;
    stage_into(image_path, &input_dir, IMG2IMG_STAGED_PREFIX, None)
}

/// Copy `image_path` into ComfyUI's input folder as a ControlNet's control image, at full
/// size: the graph scales it to the job's size itself.
///
/// # Errors
/// When the image is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_controlnet_input(
    app: &AppHandle,
    image_path: &Path,
) -> Result<StagedInput, String> {
    let input_dir = comfy_input_dir(app)?;
    stage_into(image_path, &input_dir, CONTROLNET_STAGED_PREFIX, None)
}

/// Copy `image_path` into ComfyUI's input folder as a style reference picture, at full size:
/// the image encoder crops and scales it itself.
///
/// # Errors
/// When the image is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_style_input(app: &AppHandle, image_path: &Path) -> Result<StagedInput, String> {
    let input_dir = comfy_input_dir(app)?;
    stage_into(image_path, &input_dir, STYLE_STAGED_PREFIX, None)
}

/// Copy `image_path` into ComfyUI's input folder for one Select by name or Remove
/// background run, at full size: the mask must line up with the picture pixel for pixel,
/// and the cut-out keeps the picture's size.
///
/// # Errors
/// When the image is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_segment_input(
    app: &AppHandle,
    image_path: &Path,
) -> Result<StagedInput, String> {
    let input_dir = comfy_input_dir(app)?;
    stage_into(image_path, &input_dir, SEGMENT_STAGED_PREFIX, None)
}

/// Copy the inpaint mask at `mask_path` into ComfyUI's input folder for one run, as a grey
/// PNG of exactly `size` (the start image's [`displayed_size`]). The graph lays the mask
/// over the start image pixel for pixel when it outpaints too, so it must match; the
/// Studio may paint it smaller. Also returns the bounding box of its painted pixels at that
/// size (`None` when nothing is painted), which the inpaint crops around.
///
/// # Errors
/// When the mask is missing, isn't a PNG, JPEG or WebP image, or can't be written.
pub(crate) fn stage_mask_input(
    app: &AppHandle,
    mask_path: &Path,
    size: (u32, u32),
) -> Result<(StagedInput, Option<crate::recipe::PixelBox>), String> {
    let input_dir = comfy_input_dir(app)?;
    stage_mask_into(mask_path, &input_dir, size)
}

/// The size ComfyUI's `LoadImage` gives the image at `path`: its pixels, turned by its EXIF
/// orientation as ComfyUI (and the Studio's picture of it) turns them.
///
/// # Errors
/// When the image can't be opened or isn't a PNG, JPEG or WebP image.
pub(crate) fn displayed_size(path: &Path) -> Result<(u32, u32), String> {
    use image::metadata::Orientation;
    use image::ImageDecoder;
    let mut decoder = image::ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| format!("open input image: {e}"))?
        .into_decoder()
        .map_err(|e| format!("open input image: {e}"))?;
    let (w, h) = decoder.dimensions();
    let turned = matches!(
        decoder.orientation().unwrap_or(Orientation::NoTransforms),
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    );
    Ok(if turned { (h, w) } else { (w, h) })
}

/// Write the mask `src` into `input_dir` as a grey `oga_mask_<id>.png` of `width` x `height`;
/// returns it with the bounding box of its painted pixels.
fn stage_mask_into(
    src: &Path,
    input_dir: &Path,
    (width, height): (u32, u32),
) -> Result<(StagedInput, Option<crate::recipe::PixelBox>), String> {
    if !src.is_file() {
        return Err(format!("mask not found: {}", src.display()));
    }
    let mask = image::ImageReader::open(src)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| format!("open inpaint mask: {e}"))?
        .decode()
        .map_err(|e| format!("open inpaint mask: {e}"))?;
    let mut grey = mask.to_luma8();
    if grey.dimensions() != (width, height) {
        grey = image::imageops::resize(&grey, width, height, FilterType::Triangle);
    }
    fs::create_dir_all(input_dir).map_err(|e| e.to_string())?;
    let staged = StagedInput {
        path: input_dir.join(format!(
            "{MASK_STAGED_PREFIX}{}.png",
            Uuid::new_v4().simple()
        )),
    };
    grey.save_with_format(&staged.path, ImageFormat::Png)
        .map_err(|e| format!("failed to stage inpaint mask: {e}"))?;
    let painted = crate::recipe::painted_box(width, height, grey.as_raw());
    Ok((staged, painted))
}

/// True when `path` is an upload this app saved (an image the user dropped, pasted or
/// picked) in the library at `library`, so a job may read it. Gallery images and chat
/// inputs are checked with [`crate::generate::allowed_input`].
pub(crate) fn is_library_upload(library: &Path, path: &Path) -> bool {
    is_upload(&library.join(UPLOADS_DIR), path)
}

/// Copy `src` into `input_dir` as `{prefix}<id>.<ext>`. An image with a side longer than
/// `max_edge` is shrunk to a JPEG first.
fn stage_into(
    src: &Path,
    input_dir: &Path,
    prefix: &str,
    max_edge: Option<u32>,
) -> Result<StagedInput, String> {
    if !src.is_file() {
        return Err(format!("image not found: {}", src.display()));
    }
    let reader = image::ImageReader::open(src)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| format!("open input image: {e}"))?;
    let ext = reader
        .format()
        .and_then(format_extension)
        .ok_or_else(|| UNSUPPORTED_IMAGE.to_string())?;
    let img = reader
        .decode()
        .map_err(|e| format!("open input image: {e}"))?;
    let (w, h) = img.dimensions();
    fs::create_dir_all(input_dir).map_err(|e| e.to_string())?;
    let id = Uuid::new_v4().simple();

    let Some(max_edge) = max_edge.filter(|max| w > *max || h > *max) else {
        let staged = StagedInput {
            path: input_dir.join(format!("{prefix}{id}.{ext}")),
        };
        fs::copy(src, &staged.path).map_err(|e| format!("failed to stage image: {e}"))?;
        return Ok(staged);
    };

    let resized = img.resize(max_edge, max_edge, FilterType::Triangle);
    let staged = StagedInput {
        path: input_dir.join(format!("{prefix}{id}.jpg")),
    };
    resized
        .to_rgb8()
        .save_with_format(&staged.path, ImageFormat::Jpeg)
        .map_err(|e| format!("failed to stage downscaled image: {e}"))?;
    Ok(staged)
}

/// Save an image from the webview (upload / paste / drop) for Image to Prompt or one of the
/// Studio's image inputs (the Vary start image, the style reference picture, the ControlNet
/// control image) and return its path. Its type comes from its bytes.
///
/// # Errors
/// When `bytes` is empty, too large or not a PNG, JPEG or WebP image, or the file can't be
/// written.
pub fn save_temp_image(app: &AppHandle, bytes: &[u8]) -> Result<String, String> {
    let path = save_upload(&uploads_dir(app)?, bytes)?;
    Ok(path.display().to_string())
}

/// Save the image on the system clipboard as an upload, like [`save_temp_image`] (the same
/// folder, checks and cleanup, for Image to Prompt and the Studio's image inputs alike), and
/// return its path, or `None` when the clipboard holds no image. A copied image file (File
/// Explorer's Copy) is taken as is; a copied picture (a browser's Copy image, a screenshot)
/// is saved as a PNG.
///
/// # Errors
/// When the clipboard can't be opened, the copied file can't be read or isn't a PNG, JPEG
/// or WebP image, or the upload can't be written.
pub fn paste_clipboard_image(app: &AppHandle) -> Result<Option<String>, String> {
    let Some(copied) = read_clipboard()? else {
        return Ok(None);
    };
    let path = save_copied(&uploads_dir(app)?, copied)?;
    Ok(Some(path.display().to_string()))
}

/// What Paste can take from the clipboard.
enum Copied {
    /// A file copied in the file manager.
    File(PathBuf),
    /// A copied picture, `width` x `height` RGBA pixels.
    Picture {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
}

/// The image on the system clipboard: the first copied file, else a copied picture, else
/// `None`.
fn read_clipboard() -> Result<Option<Copied>, String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| format!("clipboard unavailable: {e}"))?;
    if let Some(file) = clipboard
        .get()
        .file_list()
        .ok()
        .and_then(|files| files.into_iter().next())
    {
        return Ok(Some(Copied::File(file)));
    }
    match clipboard.get_image() {
        Ok(image) => Ok(Some(Copied::Picture {
            width: image.width,
            height: image.height,
            rgba: image.bytes.into_owned(),
        })),
        Err(arboard::Error::ContentNotAvailable) => Ok(None),
        Err(e) => Err(format!("couldn't read the clipboard: {e}")),
    }
}

/// Save what was copied into `dir` as an upload: a copied file as it is, a picture as a PNG.
/// Both pass the same type and size checks as any other upload.
fn save_copied(dir: &Path, copied: Copied) -> Result<PathBuf, String> {
    let bytes = match copied {
        Copied::File(path) => read_copied_file(&path)?,
        Copied::Picture {
            width,
            height,
            rgba,
        } => clipboard_png(width, height, rgba)?,
    };
    save_upload(dir, &bytes)
}

/// The bytes of a file copied in the file manager, refused before reading when too large.
fn read_copied_file(path: &Path) -> Result<Vec<u8>, String> {
    let len = fs::metadata(path)
        .map_err(|e| format!("couldn't read the copied file: {e}"))?
        .len();
    image_bytes::check_size(usize::try_from(len).unwrap_or(usize::MAX))?;
    fs::read(path).map_err(|e| format!("couldn't read the copied file: {e}"))
}

/// Encode a clipboard picture (`width` x `height`, RGBA) as a PNG.
fn clipboard_png(width: usize, height: usize, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    let (Ok(w), Ok(h)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err("the clipboard image is too large".into());
    };
    let image = image::RgbaImage::from_raw(w, h, rgba)
        .ok_or_else(|| "the clipboard image is damaged".to_string())?;
    let mut out = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("couldn't save the clipboard image: {e}"))?;
    Ok(out.into_inner())
}

fn save_upload(dir: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    let ext = image_bytes::image_extension(bytes)?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{UPLOAD_PREFIX}{}.{ext}", Uuid::new_v4().simple()));
    fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// Comparable form of a path (case-folded where the file system ignores case).
fn path_key(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if cfg!(any(windows, target_os = "macos")) {
        s.to_lowercase()
    } else {
        s
    }
}

/// Image paths that jobs in the queue (waiting, running or paused) will read: each of an
/// Image to Prompt job's `imagePaths` (`imagePath` for one an older build queued), each of a
/// chat reply's `imagePaths`, a Select by name job's `imagePath`, and a generate's Vary start
/// image (`values.img2img.path`), inpaint mask (`values.img2img.maskPath`) and ControlNet
/// control image (`values.controlnet.path`). Upscale and Remove background read gallery
/// images only.
fn paths_in_use(jobs: &[Job]) -> HashSet<String> {
    jobs.iter()
        .filter_map(|job| {
            let params = serde_json::from_str::<serde_json::Value>(&job.params_json).ok()?;
            Some(match job.kind {
                JobKind::PromptTools | JobKind::SelectMask | JobKind::Chat => {
                    let list = params.get("imagePaths").and_then(|v| v.as_array());
                    list.into_iter()
                        .flatten()
                        .cloned()
                        .map(Some)
                        .chain([params.get("imagePath").cloned()])
                        .collect()
                }
                JobKind::Generate => GENERATE_IMAGE_FIELDS
                    .iter()
                    .map(|field| params.get("values")?.pointer(field).cloned())
                    .collect(),
                JobKind::Upscale | JobKind::RemoveBackground => Vec::new(),
            })
        })
        .flatten()
        .flatten()
        .filter_map(|path| path.as_str().map(|p| path_key(Path::new(p))))
        .collect()
}

/// Image paths the saved sessions show (the Studio's Vary start image and its mask, the
/// pictures waiting in Chat's drafts), kept for the next launch to show again.
fn session_paths(app: &AppHandle) -> Result<HashSet<String>, String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    saved_session_paths(&db)
}

/// [`session_paths`] read from `db`, as path keys.
fn saved_session_paths(db: &Db) -> Result<HashSet<String>, String> {
    Ok(db
        .session_paths()?
        .iter()
        .map(|p| path_key(Path::new(p)))
        .collect())
}

fn active_jobs(app: &AppHandle) -> Result<Vec<Job>, String> {
    let state = app.state::<AppState>();
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.list_active_jobs()
}

/// True when `path` is an upload directly inside `dir` (never a gallery image or anything
/// else the user picked).
fn is_upload(dir: &Path, path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    name.starts_with(UPLOAD_PREFIX)
        && has_image_extension(name)
        && path
            .parent()
            .is_some_and(|parent| path_key(parent) == path_key(dir))
}

/// Uploads in `dir` that no job in the queue reads.
fn unused_uploads(dir: &Path, in_use: &HashSet<String>) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .filter(|p| is_upload(dir, p) && !in_use.contains(&path_key(p)))
        .collect()
}

/// Staged inputs in ComfyUI's input folder.
fn staged_inputs(input_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(input_dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter(|e| {
            e.file_name().to_str().is_some_and(|n| {
                STAGED_PREFIXES.iter().any(|p| n.starts_with(p)) && has_image_extension(n)
            })
        })
        .map(|e| e.path())
        .collect()
}

/// Delete the upload at `path` once the Image-to-Prompt panel lets go of it (cleared or
/// replaced). Anything that isn't an upload, or that a queued job still reads, is left alone.
///
/// # Errors
/// When the library or the queue can't be read.
pub fn discard_upload(app: &AppHandle, path: &str) -> Result<(), String> {
    let dir = uploads_dir(app)?;
    let path = Path::new(path);
    if !is_upload(&dir, path) || paths_in_use(&active_jobs(app)?).contains(&path_key(path)) {
        return Ok(());
    }
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            log::warn!("couldn't delete {}: {e}", path.display());
            Ok(())
        }
        _ => Ok(()),
    }
}

/// The uploads in the library at `library` that `keep` (path keys) doesn't name. Only
/// `prompt-tools/upload_*` files are ever listed: a chat thread's copies of its inputs and
/// masks live in `chat/<thread>/inputs/`, which no sweep touches
/// (`docs/adr/0003-chat-input-storage.md`).
pub(crate) fn unused_library_uploads(library: &Path, keep: &HashSet<String>) -> Vec<PathBuf> {
    unused_uploads(&library.join(UPLOADS_DIR), keep)
}

/// Image copies that may be deleted now: uploads no queued job reads and no saved session
/// shows, and staged inputs while no job is running (any GPU job kind may be
/// reading one: Prompt Tools, an Upscale, or a Vary generate).
///
/// # Errors
/// When the library, the queue or the saved session can't be read.
pub(crate) fn leftover_files(app: &AppHandle) -> Result<Vec<PathBuf>, String> {
    let mut keep = paths_in_use(&active_jobs(app)?);
    keep.extend(session_paths(app)?);
    let mut out = unused_library_uploads(&crate::app_paths::app_data_dir(app)?, &keep);
    if gpu_jobs::running_kind().is_none() {
        if let Ok(input) = comfy_input_dir(app) {
            out.extend(staged_inputs(&input));
        }
    }
    Ok(out)
}

/// Delete [`leftover_files`] (at launch, before any job runs).
pub fn sweep(app: &AppHandle) {
    let files = match leftover_files(app) {
        Ok(files) => files,
        Err(e) => {
            log::warn!("Prompt Tools upload cleanup: {e}");
            return;
        }
    };
    for path in files {
        if let Err(e) = fs::remove_file(&path) {
            log::warn!("couldn't delete {}: {e}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::JobStatus;
    use crate::image_bytes::tests::encoded;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "oga-prompt-io-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn job(kind: JobKind, image: &str) -> Job {
        Job {
            id: "j".into(),
            status: JobStatus::Paused,
            kind,
            params_json: serde_json::json!({ "imagePath": image }).to_string(),
            error: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    #[test]
    fn uploads_take_their_type_from_the_bytes() {
        let dir = tmp("save");
        let png = save_upload(&dir, &encoded(ImageFormat::Png, 4, 4)).unwrap();
        assert!(png.to_string_lossy().ends_with(".png"));
        let jpg = save_upload(&dir, &encoded(ImageFormat::Jpeg, 4, 4)).unwrap();
        assert!(jpg.to_string_lossy().ends_with(".jpg"));
        assert!(is_upload(&dir, &png) && is_upload(&dir, &jpg));

        // SEC-18: a script or archive named `.png` is refused, whatever the webview says.
        for bad in [
            &b"#!/bin/sh\nrm -rf /"[..],
            b"PK\x03\x04zip",
            b"<svg/>",
            b"",
        ] {
            assert!(save_upload(&dir, bad).is_err());
        }
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_clipboard_picture_is_saved_as_a_png() {
        let dir = tmp("paste");
        // 2 x 1 RGBA: one red and one see-through pixel.
        let picture = Copied::Picture {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 0, 0, 0],
        };
        let saved = save_copied(&dir, picture).unwrap();
        assert!(saved.to_string_lossy().ends_with(".png"));
        let back = image::open(&saved).unwrap().to_rgba8();
        assert_eq!(back.dimensions(), (2, 1));
        assert_eq!(back.get_pixel(0, 0).0, [255, 0, 0, 255]);
        // Too few bytes for the size it claims.
        assert!(clipboard_png(4, 4, vec![0; 3]).is_err());

        // A copied file is read as it is, and refused when it isn't an image we take.
        let file = dir.join("copied.jfif");
        fs::write(&file, encoded(ImageFormat::Jpeg, 2, 2)).unwrap();
        assert!(save_copied(&dir, Copied::File(file))
            .unwrap()
            .to_string_lossy()
            .ends_with(".jpg"));
        assert!(read_copied_file(&dir.join("missing.png")).is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_pasted_image_is_an_upload_like_any_other() {
        let dir = tmp("paste-shared");
        let outside = tmp("paste-shared-src");
        // Pasted for the Vary start image, the style reference and the ControlNet image:
        // each is an upload in the one uploads folder, so a queued job that reads it keeps
        // it and the sweep deletes it once nothing does.
        let pasted: Vec<PathBuf> = (0..3)
            .map(|_| {
                let picture = Copied::Picture {
                    width: 1,
                    height: 1,
                    rgba: vec![0, 0, 255, 255],
                };
                save_copied(&dir, picture).unwrap()
            })
            .collect();
        assert!(pasted.iter().all(|p| is_upload(&dir, p)));
        let path = |i: usize| pasted[i].display().to_string();
        let queued = Job {
            params_json: serde_json::json!({
                "blueprintId": "sdxl-base",
                "values": {
                    "img2img": { "path": path(0) },
                    "styleReference": { "path": path(1), "strength": 0.6 },
                    "controlnet": {
                        "path": path(2), "controlType": "depth", "model": "d.safetensors"
                    }
                }
            })
            .to_string(),
            ..job(JobKind::Generate, "")
        };
        assert!(unused_uploads(&dir, &paths_in_use(&[queued])).is_empty());
        let mut swept = unused_uploads(&dir, &HashSet::new());
        swept.sort();
        let mut all = pasted.clone();
        all.sort();
        assert_eq!(swept, all);

        // The same checks as an upload: a copied file that isn't an image we take, or one
        // over the size cap (refused before it is read), saves nothing.
        let text = outside.join("notes.png");
        fs::write(&text, b"just text").unwrap();
        assert!(save_copied(&dir, Copied::File(text)).is_err());
        let huge = outside.join("huge.png");
        fs::File::create(&huge)
            .unwrap()
            .set_len(image_bytes::MAX_IMAGE_BYTES as u64 + 1)
            .unwrap();
        assert!(save_copied(&dir, Copied::File(huge)).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::remove_dir_all(&outside);
    }

    #[test]
    fn only_unused_uploads_are_cleaned() {
        let dir = tmp("unused");
        let kept = save_upload(&dir, &encoded(ImageFormat::Png, 2, 2)).unwrap();
        let old = save_upload(&dir, &encoded(ImageFormat::Png, 2, 2)).unwrap();
        // Not uploads: never touched.
        fs::write(dir.join("notes.txt"), b"x").unwrap();
        fs::write(dir.join("gallery.png"), b"x").unwrap();

        let in_use = paths_in_use(&[
            job(JobKind::PromptTools, &kept.display().to_string()),
            job(JobKind::Generate, &old.display().to_string()),
        ]);
        assert_eq!(unused_uploads(&dir, &in_use), vec![old.clone()]);
        assert!(!is_upload(&dir, &dir.join("gallery.png")));

        // A queued Vary keeps its start image.
        let vary = Job {
            params_json: serde_json::json!({
                "blueprintId": "sdxl-base",
                "values": { "img2img": { "path": old.display().to_string(), "denoise": 0.5 } }
            })
            .to_string(),
            ..job(JobKind::Generate, "")
        };
        let in_use = paths_in_use(&[job(JobKind::PromptTools, &kept.display().to_string()), vary]);
        assert!(unused_uploads(&dir, &in_use).is_empty());
        // So does a queued ControlNet generate its control image, and one with both keeps both.
        let generate = |values: serde_json::Value| Job {
            params_json: serde_json::json!({ "blueprintId": "sdxl-base", "values": values })
                .to_string(),
            ..job(JobKind::Generate, "")
        };
        let control = serde_json::json!({
            "path": old.display().to_string(), "controlType": "depth", "model": "d.safetensors"
        });
        let in_use = paths_in_use(&[
            job(JobKind::PromptTools, &kept.display().to_string()),
            generate(serde_json::json!({ "controlnet": control })),
        ]);
        assert!(unused_uploads(&dir, &in_use).is_empty());
        let both = generate(serde_json::json!({
            "img2img": { "path": kept.display().to_string() },
            "controlnet": control
        }));
        assert!(unused_uploads(&dir, &paths_in_use(&[both])).is_empty());
        // A queued inpaint keeps its mask as well as its start image.
        let inpaint = generate(serde_json::json!({
            "img2img": { "path": kept.display().to_string(), "maskPath": old.display().to_string() }
        }));
        assert!(unused_uploads(&dir, &paths_in_use(&[inpaint])).is_empty());
        // A cleared control image (null) keeps nothing.
        let cleared = generate(serde_json::json!({ "controlnet": null }));
        assert_eq!(paths_in_use(&[cleared]), HashSet::new());
        // A queued style reference keeps its picture.
        let styled = generate(serde_json::json!({
            "styleReference": { "path": old.display().to_string(), "strength": 0.6 }
        }));
        let in_use = paths_in_use(&[
            job(JobKind::PromptTools, &kept.display().to_string()),
            styled,
        ]);
        assert!(unused_uploads(&dir, &in_use).is_empty());
        // A queued Select by name keeps the picture it masks; a Remove background reads a
        // gallery image, never an upload.
        let in_use = paths_in_use(&[
            job(JobKind::SelectMask, &kept.display().to_string()),
            job(JobKind::RemoveBackground, &old.display().to_string()),
        ]);
        assert_eq!(unused_uploads(&dir, &in_use), vec![old.clone()]);
        // An upload-looking name outside the folder is not ours.
        let elsewhere = dir.join("sub").join(old.file_name().unwrap());
        assert!(!is_upload(&dir, &elsewhere));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_sweep_keeps_the_pictures_waiting_in_a_chat_draft() {
        let library = tmp("chat-draft");
        let dir = library.join(UPLOADS_DIR);
        fs::create_dir_all(&dir).unwrap();
        let drafted = save_upload(&dir, &encoded(ImageFormat::Png, 2, 2)).unwrap();
        let sent = save_upload(&dir, &encoded(ImageFormat::Png, 2, 2)).unwrap();
        let db = Db::open(&library).unwrap();
        let draft = drafted.display().to_string();
        let session = serde_json::json!({
            "v": 1,
            "threadId": null,
            "drafts": { "new": { "text": "", "pictures": [
                { "input": { "kind": "file", "path": draft }, "path": draft },
                { "input": { "kind": "gallery", "id": "g1" }, "path": null },
            ] } },
        });
        db.set_setting(
            crate::db::SettingKey::ChatSession.as_str(),
            &session.to_string(),
        )
        .unwrap();
        // Only the upload no draft holds any more goes.
        assert_eq!(
            unused_library_uploads(&library, &saved_session_paths(&db).unwrap()),
            vec![sent]
        );
        drop(db);
        let _ = fs::remove_dir_all(&library);
    }

    #[test]
    fn a_queued_image_to_prompt_job_keeps_every_image_it_reads() {
        let dir = tmp("set-in-use");
        let uploads: Vec<PathBuf> = (0..4)
            .map(|_| save_upload(&dir, &encoded(ImageFormat::Png, 2, 2)).unwrap())
            .collect();
        let path = |i: usize| uploads[i].display().to_string();
        let set = Job {
            params_json: serde_json::json!({
                "imagePaths": [path(0), path(1), path(2)],
                "format": "general",
                "target": "auto",
                "mode": "common"
            })
            .to_string(),
            ..job(JobKind::PromptTools, "")
        };
        // Only the fourth upload is free to delete.
        assert_eq!(
            unused_uploads(&dir, &paths_in_use(&[set])),
            vec![uploads[3].clone()]
        );
        // A job an older build queued names one `imagePath`.
        let old = job(JobKind::PromptTools, &path(3));
        assert!(paths_in_use(&[old]).contains(&path_key(&uploads[3])));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_image_of_a_set_is_staged_checked_and_cleaned_up() {
        let base = tmp("stage-set");
        let input = base.join("input");
        let png = base.join("a.png");
        fs::write(&png, encoded(ImageFormat::Png, 4, 4)).unwrap();
        let big = base.join("big.webp");
        fs::write(&big, encoded(ImageFormat::WebP, 1500, 10)).unwrap();
        let paths = vec![png.display().to_string(), big.display().to_string()];

        let staged = stage_prompt_inputs(&paths, &input).unwrap();
        assert_eq!(staged.len(), 2);
        assert_eq!(staged_inputs(&input).len(), 2);
        // Kept in order; in a set, each image is shrunk to the smaller edge.
        assert!(staged[0].filename().ends_with(".png"));
        let shrunk = image::open(input.join(staged[1].filename())).unwrap();
        assert_eq!(shrunk.width(), PROMPT_SET_INPUT_MAX_EDGE);
        drop(staged);
        assert!(staged_inputs(&input).is_empty());

        // On its own the same image keeps its size: under the single-image edge.
        let one = stage_prompt_inputs(&paths[1..], &input).unwrap();
        assert!(one[0].filename().ends_with(".webp"));
        drop(one);

        // One bad image refuses the whole run, says which one, and leaves nothing behind.
        let text = base.join("notes.png");
        fs::write(&text, b"just text").unwrap();
        let bad = vec![
            png.display().to_string(),
            text.display().to_string(),
            big.display().to_string(),
        ];
        let err = stage_prompt_inputs(&bad, &input).unwrap_err();
        assert!(err.starts_with("Image 2: "), "{err}");
        assert!(staged_inputs(&input).is_empty());
        let missing = vec![base.join("gone.png").display().to_string()];
        let err = stage_prompt_inputs(&missing, &input).unwrap_err();
        assert!(err.starts_with("image not found"), "{err}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn each_chat_picture_is_staged_at_the_size_its_budget_gave_it() {
        let base = tmp("stage-chat");
        let input = base.join("input");
        let wide = base.join("wide.png");
        fs::write(&wide, encoded(ImageFormat::Png, 1600, 800)).unwrap();
        let small = base.join("small.png");
        fs::write(&small, encoded(ImageFormat::Png, 300, 200)).unwrap();
        let huge = base.join("huge.png");
        fs::write(&huge, encoded(ImageFormat::Png, 2400, 600)).unwrap();
        let path = |p: &Path| p.display().to_string();
        let pictures = vec![
            // The current picture and an older one, as the token budget sized them.
            (path(&wide), Some(1024)),
            (path(&wide), Some(512)),
            // Already small enough: sent as it is, never scaled up.
            (path(&small), Some(512)),
            // No size, or one past the model's safe edge: held to that edge.
            (path(&huge), None),
            (path(&huge), Some(4096)),
        ];

        let staged = stage_chat_inputs(&pictures, &input).unwrap();
        let sizes: Vec<(u32, u32)> = staged
            .iter()
            .map(|s| image::image_dimensions(input.join(s.filename())).unwrap())
            .collect();
        assert_eq!(
            sizes,
            [
                (1024, 512),
                (512, 256),
                (300, 200),
                (PROMPT_INPUT_MAX_EDGE, 480),
                (PROMPT_INPUT_MAX_EDGE, 480),
            ]
        );
        assert!(staged[2].filename().ends_with(".png"), "kept as it was");
        drop(staged);
        assert!(staged_inputs(&input).is_empty());

        // One bad picture refuses the call and says which.
        let missing = vec![
            (path(&wide), Some(512)),
            (path(&base.join("gone.png")), None),
        ];
        let err = stage_chat_inputs(&missing, &input).unwrap_err();
        assert!(err.starts_with("Image 2: image not found"), "{err}");
        assert!(staged_inputs(&input).is_empty());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_mask_is_staged_grey_at_the_start_image_size() {
        let base = tmp("mask");
        let input = base.join("input");
        // Painted at half size: a white left half on black.
        let mut painted = image::RgbaImage::from_pixel(4, 2, image::Rgba([0, 0, 0, 255]));
        for y in 0..2 {
            for x in 0..2 {
                painted.put_pixel(x, y, image::Rgba([255, 255, 255, 255]));
            }
        }
        let src = base.join("upload_mask.png");
        painted.save(&src).unwrap();

        let (staged, painted) = stage_mask_into(&src, &input, (8, 4)).unwrap();
        // The painted box is found at the start image's size: the left half, and the
        // scaled edge's faint pixel next to it.
        let painted = painted.unwrap();
        assert_eq!((painted.x, painted.y, painted.height), (0, 0, 4));
        assert!((4..=5).contains(&painted.width), "{painted:?}");
        let name = staged.filename();
        assert!(name.starts_with(MASK_STAGED_PREFIX) && name.ends_with(".png"));
        let back = image::open(input.join(&name)).unwrap();
        assert_eq!(back.color(), image::ColorType::L8);
        let grey = back.to_luma8();
        assert_eq!(grey.dimensions(), (8, 4));
        assert_eq!(grey.get_pixel(0, 0).0, [255]);
        assert_eq!(grey.get_pixel(7, 3).0, [0]);
        // It is a staged input: swept with the others, and gone when the run ends.
        assert_eq!(staged_inputs(&input), vec![input.join(&name)]);
        drop(staged);
        assert!(staged_inputs(&input).is_empty());

        // The same size is copied as it is.
        let (same, painted) = stage_mask_into(&src, &input, (4, 2)).unwrap();
        assert_eq!(
            painted,
            Some(crate::recipe::PixelBox {
                x: 0,
                y: 0,
                width: 2,
                height: 2
            })
        );
        assert_eq!(
            image::open(input.join(same.filename()))
                .unwrap()
                .to_luma8()
                .dimensions(),
            (4, 2)
        );
        assert!(stage_mask_into(&base.join("gone.png"), &input, (4, 2)).is_err());
        drop(same);

        // A mask with nothing painted has no box.
        let blank = base.join("upload_blank.png");
        image::RgbaImage::from_pixel(4, 2, image::Rgba([0, 0, 0, 255]))
            .save(&blank)
            .unwrap();
        let (none, painted) = stage_mask_into(&blank, &input, (4, 2)).unwrap();
        assert_eq!(painted, None);
        drop(none);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn the_displayed_size_is_the_image_size() {
        let base = tmp("size");
        let png = base.join("a.png");
        fs::write(&png, encoded(ImageFormat::Png, 6, 3)).unwrap();
        assert_eq!(displayed_size(&png), Ok((6, 3)));
        let jpg = base.join("a.jpg");
        fs::write(&jpg, encoded(ImageFormat::Jpeg, 5, 2)).unwrap();
        assert_eq!(displayed_size(&jpg), Ok((5, 2)));
        assert!(displayed_size(&base.join("gone.png")).is_err());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn staged_inputs_are_deleted_when_the_run_ends() {
        let base = tmp("stage");
        let input = base.join("input");
        let src = base.join("photo.webp");
        fs::write(&src, encoded(ImageFormat::WebP, 8, 8)).unwrap();
        fs::write(base.join("user.png"), b"x").unwrap();

        let staged = stage_into(&src, &input, STAGED_PREFIX, Some(PROMPT_INPUT_MAX_EDGE)).unwrap();
        let name = staged.filename();
        assert!(name.starts_with(STAGED_PREFIX) && name.ends_with(".webp"));
        assert_eq!(staged_inputs(&input), vec![input.join(&name)]);
        drop(staged);
        assert!(staged_inputs(&input).is_empty());

        // A large image is shrunk to a JPEG; that copy goes too.
        let big = base.join("big.png");
        fs::write(&big, encoded(ImageFormat::Png, 2000, 10)).unwrap();
        let staged = stage_into(&big, &input, STAGED_PREFIX, Some(PROMPT_INPUT_MAX_EDGE)).unwrap();
        assert!(staged.filename().ends_with(".jpg"));
        drop(staged);
        assert_eq!(fs::read_dir(&input).unwrap().count(), 0);

        // An Upscale input keeps its full size and type, and is swept like the others.
        let staged = stage_into(&big, &input, UPSCALE_STAGED_PREFIX, None).unwrap();
        let name = staged.filename();
        assert!(name.starts_with(UPSCALE_STAGED_PREFIX) && name.ends_with(".png"));
        assert_eq!(
            fs::read(input.join(&name)).unwrap(),
            fs::read(&big).unwrap()
        );
        assert_eq!(staged_inputs(&input), vec![input.join(&name)]);
        drop(staged);
        assert!(staged_inputs(&input).is_empty());

        // So does a Vary's start image.
        let staged = stage_into(&big, &input, IMG2IMG_STAGED_PREFIX, None).unwrap();
        let name = staged.filename();
        assert!(name.starts_with(IMG2IMG_STAGED_PREFIX) && name.ends_with(".png"));
        assert_eq!(staged_inputs(&input), vec![input.join(&name)]);
        drop(staged);
        assert!(staged_inputs(&input).is_empty());

        // And a ControlNet's control image.
        let staged = stage_into(&big, &input, CONTROLNET_STAGED_PREFIX, None).unwrap();
        let name = staged.filename();
        assert!(name.starts_with(CONTROLNET_STAGED_PREFIX) && name.ends_with(".png"));
        assert_eq!(staged_inputs(&input), vec![input.join(&name)]);
        drop(staged);
        assert!(staged_inputs(&input).is_empty());

        // Not an accepted image type.
        let text = base.join("notes.png");
        fs::write(&text, b"just text").unwrap();
        assert!(stage_into(&text, &input, STAGED_PREFIX, None).is_err());
        let _ = fs::remove_dir_all(&base);
    }
}
