//! "Keep untouched areas" on a chat Edit's pictures as they are saved (spec section 7, "Where
//! it runs"): the host side of the pure pass in [`crate::chat::keep_untouched`].
//!
//! - [`plan`] decides whether a job runs the pass (a chat Edit with the pass on, whose
//!   graph didn't already put back what it didn't change), finds the thread's original and
//!   loads it once for the whole job.
//! - [`KeepUntouchedRun::keep`] runs the pass on one picture ComfyUI made: the gallery gets
//!   the blend, with a [`KeepUntouchedRecord`] for its metadata.
//! - [`keep_files`] keeps the raw edit and the change mask in the thread's folder,
//!   `{library}/chat/<thread>/`, listed on the chat message (`chat_message_assets`). Their
//!   paths never go in the gallery metadata or in `parts_json`.
//!
//! The pass's settings ride on the job's params ([`GenerateParams::keep_untouched`]), never
//! in `values`.

use crate::blueprints::ManifestFile;
use crate::chat::keep_untouched::{keep_untouched, KeepUntouchedParams, Outcome, SkipReason};
use crate::chat::store::thread_input_relative;
use crate::db::{AssetRole, Db};
use crate::ipc::{ChatJobRef, GenerateParams, KeepUntouchedRecord};
use image::{DynamicImage, GenericImageView, ImageDecoder, ImageFormat};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use uuid::Uuid;

/// Most gallery rows followed up an Edit chain looking for its original. No thread gets
/// near this; it only guards against a loop in the links.
const CHAIN_MAX: u32 = 1000;

/// A picture the pass compares an edit against.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Reference {
    /// Its gallery row; `None` for a picture the user dropped in (a chat input).
    pub(super) id: Option<String>,
    /// Its file.
    pub(super) path: PathBuf,
}

/// A [`Reference`] loaded at full size.
struct Loaded {
    id: Option<String>,
    image: DynamicImage,
}

impl Loaded {
    /// `reference`'s picture, or `None` when it can't be read.
    fn open(reference: &Reference) -> Option<Self> {
        let image = open_picture(&reference.path)?;
        Some(Self {
            id: reference.id.clone(),
            image,
        })
    }
}

/// The pass for one chat Edit job: its settings, the thread's original, and the picture the
/// Edit started from (the previous step), to fall back to when most of the picture changed
/// since the original (decision 9).
pub(super) struct KeepUntouchedRun {
    params: KeepUntouchedParams,
    /// The chat message the job belongs to: where the raw edit and change mask are listed.
    chat: ChatJobRef,
    /// The original as found when the run started, or its gallery id alone (`image: None`)
    /// when it was found but can't be read. `None` when it wasn't found.
    original: Option<(Option<String>, Option<DynamicImage>)>,
    /// The previous step, when it isn't the original itself.
    previous: Option<Reference>,
    /// The previous step, loaded the first time a picture of the job falls back to it.
    previous_loaded: OnceLock<Option<Loaded>>,
}

/// What the pass made of one picture: what the gallery file gets, and its record.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Kept {
    /// The gallery file's bytes when the pass applied: the blend as a PNG, at the original's
    /// full size. `None` when it skipped: the gallery keeps the raw edit.
    pub(super) blend: Option<Vec<u8>>,
    /// The change mask as a grey PNG (white is the edit), when the pass applied.
    pub(super) change_mask: Option<Vec<u8>>,
    /// The gallery picture's size: the blend's, else the raw edit's. `None` when the edit
    /// can't be read.
    pub(super) size: Option<(u32, u32)>,
    /// How the pass went, for the gallery metadata.
    pub(super) record: KeepUntouchedRecord,
}

/// The pass for the job with `params` on Blueprint `manifest`, when it is a chat Edit with
/// the pass on: the original found ([`find_original`]) and loaded. `None` for any other job,
/// a non-chat Edit included. `values` are the job's values as it runs them.
///
/// `None` too when the Edit's own graph already put back what it didn't change (Ideogram
/// 4.6's snapback, [`crate::recipe::edit_restores_untouched`]). Every step of such a chain
/// keeps the unchanged pixels of the step before exactly, so they are the original's, as
/// the pass would make them. Blending again would only matter at the edges of what changed,
/// where a second feather and colour match on top of the snapback's soften the edit.
///
/// It runs once ComfyUI is done, so it never fails the job: an original it can't look up
/// (the DB can't be read) counts as gone, and each picture skips with "the original was
/// deleted".
pub(super) fn plan(
    db: &Mutex<Db>,
    params: &GenerateParams,
    manifest: &ManifestFile,
    values: &HashMap<String, Value>,
) -> Option<KeepUntouchedRun> {
    let (Some(chat), Some(settings)) = (&params.chat, &params.keep_untouched) else {
        return None;
    };
    if !settings.on || crate::recipe::edit_restores_untouched(manifest, values) {
        return None;
    }
    // The run already staged the picture from these settings, so they read.
    let start = crate::recipe::read_img2img(values).ok()??;
    if !start.edit {
        return None;
    }
    let previous = Reference {
        id: non_empty(start.source_id.as_deref()),
        path: PathBuf::from(&start.path),
    };
    let found = db
        .lock()
        .map_err(|e| e.to_string())
        .and_then(|db| find_original(&db, &chat.thread_id, &previous));
    let original = match found {
        Ok(found) => found,
        Err(e) => {
            log::warn!("keep untouched areas: couldn't look up the original: {e}");
            None
        }
    };
    let original = original.map(|found| {
        let image = open_picture(&found.path);
        (found, image)
    });
    Some(KeepUntouchedRun::new(
        settings.clone(),
        chat.clone(),
        original,
        previous,
    ))
}

/// The thread's original for an Edit that starts from `start`: follow the gallery links
/// (`source_id`, [`Db::gallery_lineage`]) up from `start` until a picture that wasn't made by
/// a chat Edit of this thread. A chain that reaches a picture the user dropped in (no
/// gallery row) ends at that file, when a message of the thread lists it as an input
/// ([`Db::chat_input_path`]). `None` when a picture on the way was deleted, or the dropped-in
/// file is gone or not the thread's.
///
/// A picture another thread's Edit made counts as an original here: it was picked.
///
/// # Errors
/// When the DB can't be read.
pub(super) fn find_original(
    db: &Db,
    thread_id: &str,
    start: &Reference,
) -> Result<Option<Reference>, String> {
    let Some(id) = &start.id else {
        return dropped_in(db, thread_id, &start.path);
    };
    let mut wanted = id.clone();
    for item in db.gallery_lineage(id, CHAIN_MAX)? {
        if item.id != wanted {
            // The list stops at a missing row, so this never happens; never guess if it does.
            return Ok(None);
        }
        match chat_edit_source(&item.metadata_json, thread_id) {
            None => {
                return Ok(Some(Reference {
                    id: Some(item.id),
                    path: PathBuf::from(item.path),
                }))
            }
            Some(EditSource::Gallery(source)) => wanted = source,
            Some(EditSource::DroppedIn(path)) => {
                return dropped_in(db, thread_id, Path::new(&path))
            }
        }
    }
    // The chain went on to a picture that is no longer in the gallery.
    Ok(None)
}

/// Where a chat Edit's picture came from.
#[derive(Debug, PartialEq, Eq)]
enum EditSource {
    /// A gallery row.
    Gallery(String),
    /// A picture the user dropped in: its file, as the Edit's values name it.
    DroppedIn(String),
}

/// Where the picture with gallery metadata `metadata_json` came from, when a chat Edit of
/// thread `thread_id` made it; `None` for any other picture. Reads the JSON loosely, so a row
/// an older build wrote is just "not a chat Edit".
fn chat_edit_source(metadata_json: &str, thread_id: &str) -> Option<EditSource> {
    let meta: Value = serde_json::from_str(metadata_json).ok()?;
    if meta.pointer("/chat/threadId").and_then(Value::as_str) != Some(thread_id) {
        return None;
    }
    let img2img = meta.pointer("/values/img2img")?;
    if img2img.get("edit").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    match non_empty(meta.get("sourceId").and_then(Value::as_str)) {
        Some(source) => Some(EditSource::Gallery(source)),
        None => img2img
            .get("path")
            .and_then(Value::as_str)
            .map(|path| EditSource::DroppedIn(path.to_string())),
    }
}

/// The dropped-in picture at `path` as an original, when a message of thread `thread_id`
/// lists it as an input and the file is still there. A full path from gallery metadata may
/// name the folder the library was in before it moved: the input is then found by its place
/// in the thread's folder ([`thread_input_relative`]), where it is now.
fn dropped_in(db: &Db, thread_id: &str, path: &Path) -> Result<Option<Reference>, String> {
    let text = path.to_string_lossy();
    let mut listed = db.chat_input_path(thread_id, &text)?;
    if listed.is_none() {
        if let Some(relative) = thread_input_relative(thread_id, &text) {
            listed = db.chat_input_path(thread_id, &relative)?;
        }
    }
    Ok(listed
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .map(|path| Reference { id: None, path }))
}

/// `s` trimmed, when it has any text.
fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// The picture at `path` as ComfyUI's `LoadImage` sees it (turned by its EXIF orientation),
/// or `None` when it can't be read.
fn open_picture(path: &Path) -> Option<DynamicImage> {
    let reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    decode_oriented(reader)
}

/// The picture in `bytes`, turned by its EXIF orientation, or `None` when it can't be read.
fn decode_picture(bytes: &[u8]) -> Option<DynamicImage> {
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    decode_oriented(reader)
}

fn decode_oriented<R: std::io::BufRead + std::io::Seek>(
    reader: image::ImageReader<R>,
) -> Option<DynamicImage> {
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Some(image)
}

/// `image` as PNG bytes.
fn png(image: DynamicImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    image
        .write_to(&mut out, ImageFormat::Png)
        .map_err(|e| format!("couldn't write the blended picture: {e}"))?;
    Ok(out.into_inner())
}

impl KeepUntouchedRun {
    fn new(
        params: KeepUntouchedParams,
        chat: ChatJobRef,
        original: Option<(Reference, Option<DynamicImage>)>,
        previous: Reference,
    ) -> Self {
        // Falling back only helps when the previous step is another picture.
        let previous = match &original {
            Some((found, _)) if found.id != previous.id => Some(previous),
            _ => None,
        };
        Self {
            params,
            chat,
            original: original.map(|(found, image)| (found.id, image)),
            previous,
            previous_loaded: OnceLock::new(),
        }
    }

    /// The chat message the job belongs to.
    pub(super) fn chat(&self) -> &ChatJobRef {
        &self.chat
    }

    /// The previous step, loaded on first use; `None` when there is none or it can't be read.
    fn previous(&self) -> Option<&Loaded> {
        self.previous_loaded
            .get_or_init(|| self.previous.as_ref().and_then(Loaded::open))
            .as_ref()
    }

    /// Run the pass on `edit` (one picture ComfyUI made, as encoded bytes) against the
    /// thread's original. When it skips because most of the picture changed since the
    /// original, it tries again against the previous step (decision 9), and records the
    /// picture it ended up comparing against.
    ///
    /// # Errors
    /// When the blend or its change mask can't be encoded.
    pub(super) fn keep(&self, edit: &[u8]) -> Result<Kept, String> {
        let edit = decode_picture(edit);
        let edit_size = edit.as_ref().map(GenericImageView::dimensions);
        let original_id = self.original.as_ref().and_then(|(id, _)| id.clone());
        let (Some(edit), Some((_, Some(original)))) = (edit, &self.original) else {
            return Ok(skipped(SkipReason::OriginalMissing, original_id, edit_size));
        };
        let mut against = (original_id, original);
        let mut outcome = keep_untouched(original, &edit, &self.params);
        if matches!(
            outcome,
            Outcome::Skipped {
                reason: SkipReason::MostChanged
            }
        ) {
            if let Some(previous) = self.previous() {
                outcome = keep_untouched(&previous.image, &edit, &self.params);
                against = (previous.id.clone(), &previous.image);
            }
        }
        let (against_id, against_image) = against;
        match outcome {
            Outcome::Skipped { reason } => Ok(skipped(reason, against_id, edit_size)),
            Outcome::Applied {
                image,
                change_mask,
                changed,
                threshold,
            } => {
                let size = image.dimensions();
                // Grow and feather are shares of the short edge; the record says pixels at
                // the full size.
                let p = self.params.sanitized();
                let short = f64::from(against_image.width().min(against_image.height()));
                Ok(Kept {
                    blend: Some(png(DynamicImage::ImageRgb8(image))?),
                    change_mask: Some(png(DynamicImage::ImageLuma8(change_mask))?),
                    size: Some(size),
                    record: KeepUntouchedRecord {
                        applied: true,
                        skipped_reason: None,
                        changed_fraction: Some(f64::from(changed)),
                        threshold: Some(f64::from(threshold)),
                        grow: Some(f64::from(p.grow) * short),
                        feather: Some(f64::from(p.feather) * short),
                        original_id: against_id,
                    },
                })
            }
        }
    }
}

/// The pass kept the raw edit, for `reason`.
fn skipped(reason: SkipReason, original_id: Option<String>, size: Option<(u32, u32)>) -> Kept {
    Kept {
        blend: None,
        change_mask: None,
        size,
        record: KeepUntouchedRecord {
            applied: false,
            skipped_reason: Some(reason.message().to_string()),
            changed_fraction: None,
            threshold: None,
            grow: None,
            feather: None,
            original_id,
        },
    }
}

/// Keep a blended Edit's raw picture (`raw_edit`, ComfyUI's bytes, with extension `ext`) and
/// its change mask (a grey PNG) in thread `chat.thread_id`'s folder, and list them on the
/// chat message as `raw_edit` and `change_mask` assets of gallery row `gallery_id` (named in
/// their `meta_json`). The DB stores the paths relative to the library; nothing else does.
/// Nothing is left behind when it fails part way.
///
/// # Errors
/// When the thread id isn't one the app makes, a file can't be written, or the message is
/// gone.
pub(super) fn keep_files(
    db: &Mutex<Db>,
    library: &Path,
    chat: &ChatJobRef,
    gallery_id: &str,
    raw_edit: (&[u8], &str),
    change_mask: &[u8],
) -> Result<(), String> {
    let dir = crate::chat::store::thread_dir(library, &chat.thread_id)?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let files = [
        (AssetRole::RawEdit, raw_edit.0, raw_edit.1),
        (AssetRole::ChangeMask, change_mask, "png"),
    ]
    .map(|(role, bytes, ext)| {
        let path = dir.join(format!(
            "{}_{}.{ext}",
            role.as_str(),
            Uuid::new_v4().simple()
        ));
        (role, bytes, path)
    });
    let meta = serde_json::json!({ "galleryItemId": gallery_id }).to_string();
    let written = (|| {
        for (_, bytes, path) in &files {
            fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let db = db.lock().map_err(|e| e.to_string())?;
        for (role, _, path) in &files {
            db.add_chat_asset(
                &chat.message_id,
                *role,
                None,
                Some(&path.to_string_lossy()),
                &meta,
            )?;
        }
        Ok(())
    })();
    if written.is_err() {
        for (_, _, path) in &files {
            let _ = fs::remove_file(path);
        }
    }
    written
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::db::job_tests::{execute, shared_db_with, SharedTempDb};
    use crate::db::{ChatRole, ChatStatus, NewChatMessage};
    use image::{GrayImage, Rgb, RgbImage};

    /// A colourful, textured scene (no flat areas, so a restyle changes nearly every pixel).
    pub(crate) fn scene(w: u32, h: u32) -> RgbImage {
        RgbImage::from_fn(w, h, |x, y| {
            let (x, y) = (x as f32, y as f32);
            let r = 128.0 + 70.0 * (x * 0.11 + y * 0.03).sin();
            let g = 128.0 + 70.0 * (y * 0.09 - x * 0.05).sin();
            let b = 128.0 + 70.0 * ((x + y) * 0.07).sin();
            Rgb([r as u8, g as u8, b as u8])
        })
    }

    /// `img` with a solid green square painted at (60, 40) to (110, 90): a local edit.
    pub(crate) fn with_patch(img: &RgbImage) -> RgbImage {
        let mut out = img.clone();
        for y in 40..90 {
            for x in 60..110 {
                out.put_pixel(x, y, Rgb([30, 200, 60]));
            }
        }
        out
    }

    /// `img` with its channels swapped: every pixel changed (a whole-picture restyle).
    pub(crate) fn restyled(img: &RgbImage) -> RgbImage {
        RgbImage::from_fn(img.width(), img.height(), |x, y| {
            let [r, g, b] = img.get_pixel(x, y).0;
            Rgb([b, r, g])
        })
    }

    /// `img` as PNG bytes.
    pub(crate) fn png_of(img: &RgbImage) -> Vec<u8> {
        png(DynamicImage::ImageRgb8(img.clone())).unwrap()
    }

    pub(crate) fn chat_ref(thread_id: &str) -> ChatJobRef {
        ChatJobRef {
            thread_id: thread_id.into(),
            message_id: "m1".into(),
        }
    }

    /// A run of the pass against `original` (gallery row `g0`), whose Edit started from
    /// `previous` (gallery row `g1`) when given.
    pub(crate) fn run_against(
        original: &RgbImage,
        previous: Option<&RgbImage>,
    ) -> KeepUntouchedRun {
        let found = Reference {
            id: Some("g0".into()),
            path: PathBuf::from("original.png"),
        };
        let start = Reference {
            id: Some(if previous.is_some() { "g1" } else { "g0" }.into()),
            path: PathBuf::from("previous.png"),
        };
        let run = KeepUntouchedRun::new(
            KeepUntouchedParams::default(),
            chat_ref("t1"),
            Some((found, Some(DynamicImage::ImageRgb8(original.clone())))),
            start,
        );
        if let Some(previous) = previous {
            let _ = run.previous_loaded.set(Some(Loaded {
                id: Some("g1".into()),
                image: DynamicImage::ImageRgb8(previous.clone()),
            }));
        }
        run
    }

    #[test]
    fn a_local_edit_is_blended_at_the_originals_size() {
        let original = scene(256, 192);
        // Edit models hand back their own size.
        let edit = image::imageops::resize(
            &with_patch(&original),
            224,
            168,
            image::imageops::FilterType::Triangle,
        );
        let kept = run_against(&original, None).keep(&png_of(&edit)).unwrap();
        assert!(kept.record.applied, "{:?}", kept.record);
        assert_eq!(kept.size, Some((256, 192)));
        assert_eq!(kept.record.original_id.as_deref(), Some("g0"));
        assert_eq!(kept.record.skipped_reason, None);
        assert!(kept.record.changed_fraction.unwrap() > 0.0);
        // 1.5% and 0.75% of the 192-pixel short edge.
        assert!((kept.record.grow.unwrap() - 2.88).abs() < 1e-3);
        assert!((kept.record.feather.unwrap() - 1.44).abs() < 1e-3);
        let blend = image::load_from_memory(kept.blend.as_ref().unwrap()).unwrap();
        assert_eq!(blend.dimensions(), (256, 192));
        let mask = image::load_from_memory(kept.change_mask.as_ref().unwrap()).unwrap();
        assert!(matches!(mask, DynamicImage::ImageLuma8(_)), "a grey PNG");
        assert_eq!(mask.dimensions(), (256, 192));
        // Far from the patch, the blend has the original's pixels exactly.
        assert_eq!(
            blend.to_rgb8().get_pixel(5, 180),
            original.get_pixel(5, 180)
        );
    }

    #[test]
    fn most_changed_against_the_original_falls_back_to_the_previous_step() {
        let original = scene(256, 192);
        let previous = restyled(&original);
        let edit = with_patch(&previous);

        // With no previous step to fall back to, it skips.
        let kept = run_against(&original, None).keep(&png_of(&edit)).unwrap();
        assert!(!kept.record.applied);
        assert_eq!(
            kept.record.skipped_reason.as_deref(),
            Some("most of the picture changed")
        );
        assert_eq!(kept.blend, None);
        assert_eq!(kept.size, Some((256, 192)));

        let kept = run_against(&original, Some(&previous))
            .keep(&png_of(&edit))
            .unwrap();
        assert!(kept.record.applied, "{:?}", kept.record);
        assert_eq!(kept.record.original_id.as_deref(), Some("g1"));
        let blend = image::load_from_memory(kept.blend.as_ref().unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(blend.get_pixel(5, 180), previous.get_pixel(5, 180));
    }

    #[test]
    fn a_missing_original_skips_as_deleted() {
        let edit = png_of(&scene(64, 48));
        let start = Reference {
            id: Some("g1".into()),
            path: PathBuf::from("previous.png"),
        };
        let gone = KeepUntouchedRun::new(
            KeepUntouchedParams::default(),
            chat_ref("t1"),
            None,
            start.clone(),
        );
        let kept = gone.keep(&edit).unwrap();
        assert_eq!(
            kept.record.skipped_reason.as_deref(),
            Some("the original was deleted")
        );
        assert_eq!((kept.record.original_id, kept.size), (None, Some((64, 48))));

        // Found but unreadable: its id is still recorded.
        let unreadable = KeepUntouchedRun::new(
            KeepUntouchedParams::default(),
            chat_ref("t1"),
            Some((
                Reference {
                    id: Some("g0".into()),
                    path: PathBuf::from("original.png"),
                },
                None,
            )),
            start,
        );
        let kept = unreadable.keep(&edit).unwrap();
        assert_eq!(
            kept.record.skipped_reason.as_deref(),
            Some("the original was deleted")
        );
        assert_eq!(kept.record.original_id.as_deref(), Some("g0"));
    }

    fn temp_db() -> SharedTempDb {
        shared_db_with(&[]).0
    }

    /// A user message in a new thread; returns the thread and message ids.
    fn thread_with_message(db: &Db) -> (String, String) {
        let thread = db.create_chat_thread("", "{}").unwrap();
        let message = db
            .insert_chat_message(&NewChatMessage {
                thread_id: &thread.id,
                parent_id: None,
                role: ChatRole::User,
                status: ChatStatus::Done,
                content: "make it red",
                parts_json: "[]",
            })
            .unwrap();
        (thread.id, message.id)
    }

    /// A gallery row for a file at `rel` in the library at `library`, with `meta`.
    fn gallery_row(db: &Db, library: &Path, rel: &str, meta: Value) -> String {
        let path = rel.split('/').fold(library.to_path_buf(), |p, c| p.join(c));
        db.add_gallery_item(None, &path.to_string_lossy(), None, &meta.to_string())
            .unwrap()
            .id
    }

    /// The metadata of a chat Edit of thread `thread` from gallery row `source` (or from the
    /// dropped-in file `path` when `source` is `None`).
    fn chat_edit(thread: &str, source: Option<&str>, path: &str) -> Value {
        serde_json::json!({
            "chat": { "threadId": thread, "messageId": "m" },
            "sourceId": source,
            "values": { "img2img": { "path": path, "sourceId": source, "edit": true } },
        })
    }

    fn from_gallery(id: &str) -> Reference {
        Reference {
            id: Some(id.into()),
            path: PathBuf::from("ignored.png"),
        }
    }

    #[test]
    fn the_original_is_the_first_picture_up_the_chain_not_made_by_a_chat_edit() {
        let t = temp_db();
        let db = t.db.lock().unwrap();
        let lib = t.dir();
        let (thread, _) = thread_with_message(&db);
        let fox = serde_json::json!({ "prompt": "a fox" });
        let original = gallery_row(&db, lib, "gallery/o.png", fox);
        let first = gallery_row(
            &db,
            lib,
            "gallery/e1.png",
            chat_edit(&thread, Some(&original), "o"),
        );
        let second = gallery_row(
            &db,
            lib,
            "gallery/e2.png",
            chat_edit(&thread, Some(&first), "e1"),
        );

        let found = find_original(&db, &thread, &from_gallery(&second)).unwrap();
        assert_eq!(
            found,
            Some(Reference {
                id: Some(original.clone()),
                path: PathBuf::from(db.get_gallery_item(&original).unwrap().unwrap().path),
            })
        );
        // The first edit's original is the picture it started from.
        let first_edit = find_original(&db, &thread, &from_gallery(&original)).unwrap();
        assert_eq!(first_edit.unwrap().id, Some(original.clone()));
        // Another thread's Edit counts as a picked picture: it is the original.
        let other = find_original(&db, "another-thread", &from_gallery(&second)).unwrap();
        assert_eq!(other.unwrap().id, Some(second.clone()));

        // A deleted picture on the way: the original is gone.
        db.delete_gallery_items(&[original]).unwrap();
        assert_eq!(
            find_original(&db, &thread, &from_gallery(&second)).unwrap(),
            None
        );
    }

    #[test]
    fn a_dropped_in_original_is_found_through_the_threads_input_asset() {
        let t = temp_db();
        let db = t.db.lock().unwrap();
        let lib = t.dir();
        let (thread, message) = thread_with_message(&db);
        let input = lib
            .join("chat")
            .join(&thread)
            .join("inputs")
            .join("input_a.png");
        fs::create_dir_all(input.parent().unwrap()).unwrap();
        fs::write(&input, png_of(&scene(8, 8))).unwrap();
        let input_text = input.to_string_lossy().into_owned();
        let dropped = Reference {
            id: None,
            path: input.clone(),
        };

        // Not listed by the thread: not used.
        assert_eq!(find_original(&db, &thread, &dropped).unwrap(), None);

        db.add_chat_asset(&message, AssetRole::Input, None, Some(&input_text), "{}")
            .unwrap();
        let expected = Some(dropped.clone());
        // An Edit straight from the dropped-in picture...
        assert_eq!(find_original(&db, &thread, &dropped).unwrap(), expected);
        // ...and one further down the chain both find it.
        let first = gallery_row(
            &db,
            lib,
            "gallery/e1.png",
            chat_edit(&thread, None, &input_text),
        );
        let second = gallery_row(
            &db,
            lib,
            "gallery/e2.png",
            chat_edit(&thread, Some(&first), "e1"),
        );
        assert_eq!(
            find_original(&db, &thread, &from_gallery(&second)).unwrap(),
            expected
        );
        // Another thread doesn't list the dropped-in file, so it can't use it.
        let (other, _) = thread_with_message(&db);
        assert_eq!(find_original(&db, &other, &dropped).unwrap(), None);
        // Its file deleted: the original is gone.
        fs::remove_file(&input).unwrap();
        assert_eq!(
            find_original(&db, &thread, &from_gallery(&second)).unwrap(),
            None
        );
    }

    #[test]
    fn a_dropped_in_original_is_still_found_after_the_library_moved() {
        let t = temp_db();
        let db = t.db.lock().unwrap();
        let lib = t.dir();
        let (thread, message) = thread_with_message(&db);
        let input = lib
            .join("chat")
            .join(&thread)
            .join("inputs")
            .join("input_a.png");
        fs::create_dir_all(input.parent().unwrap()).unwrap();
        fs::write(&input, png_of(&scene(8, 8))).unwrap();
        db.add_chat_asset(
            &message,
            AssetRole::Input,
            None,
            Some(&input.to_string_lossy()),
            "{}",
        )
        .unwrap();
        // The Edit ran before the move: its gallery metadata keeps the old folder's path.
        let old = format!(r"D:\Old Library\chat\{thread}\inputs\input_a.png");
        let edit = gallery_row(&db, lib, "gallery/e1.png", chat_edit(&thread, None, &old));

        let found = find_original(&db, &thread, &from_gallery(&edit)).unwrap();
        assert_eq!(
            found,
            Some(Reference {
                id: None,
                path: input.clone(),
            })
        );
        // Still only the thread's own inputs: another thread, or another file, finds nothing.
        let (other, _) = thread_with_message(&db);
        let elsewhere = gallery_row(
            &db,
            lib,
            "gallery/e2.png",
            chat_edit(&other, None, &old.replace(&thread, &other)),
        );
        assert_eq!(
            find_original(&db, &other, &from_gallery(&elsewhere)).unwrap(),
            None
        );
        let renamed = gallery_row(
            &db,
            lib,
            "gallery/e3.png",
            chat_edit(&thread, None, &old.replace("input_a", "input_b")),
        );
        assert_eq!(
            find_original(&db, &thread, &from_gallery(&renamed)).unwrap(),
            None
        );
    }

    #[test]
    fn a_loop_in_the_links_ends() {
        let t = temp_db();
        let db = t.db.lock().unwrap();
        let lib = t.dir();
        let (thread, _) = thread_with_message(&db);
        let a = gallery_row(&db, lib, "gallery/a.png", chat_edit(&thread, None, "x.png"));
        let b = gallery_row(&db, lib, "gallery/b.png", chat_edit(&thread, Some(&a), "a"));
        // Now `a` came from `b`: a loop no build writes.
        execute(
            &db,
            "UPDATE gallery_items SET metadata_json = ?1 WHERE id = ?2",
            rusqlite::params![chat_edit(&thread, Some(&b), "b").to_string(), a],
        );
        assert_eq!(
            find_original(&db, &thread, &from_gallery(&b)).unwrap(),
            None
        );
    }

    fn params(chat: Option<ChatJobRef>, keep: Option<KeepUntouchedParams>) -> GenerateParams {
        GenerateParams {
            blueprint_id: "b".into(),
            chat,
            keep_untouched: keep,
            ..GenerateParams::default()
        }
    }

    fn values(img2img: Value) -> HashMap<String, Value> {
        HashMap::from([("img2img".to_string(), img2img)])
    }

    /// A Blueprint of `arch` with no models: enough for the plan, which reads only the
    /// arch and the flow type.
    fn blueprint(arch: &str) -> ManifestFile {
        serde_json::from_value(serde_json::json!({
            "id": "b", "name": "B", "category": "image", "runtime": "comfyui", "arch": arch,
            "flowType": "txt2img"
        }))
        .unwrap()
    }

    #[test]
    fn only_a_chat_edit_with_the_pass_on_runs_it() {
        let t = temp_db();
        let db = &t.db;
        let edit = values(serde_json::json!({ "path": "a.png", "sourceId": "g0", "edit": true }));
        let vary = values(serde_json::json!({ "path": "a.png", "sourceId": "g0" }));
        let on = Some(KeepUntouchedParams::default());
        let off = Some(KeepUntouchedParams {
            on: false,
            ..KeepUntouchedParams::default()
        });
        let chat = Some(chat_ref("t1"));
        let flux3 = blueprint("flux3");

        let planned = plan(db, &params(chat.clone(), on.clone()), &flux3, &edit);
        let planned = planned.expect("a chat Edit runs the pass");
        // `g0` isn't in the gallery: the run goes ahead and skips each picture as deleted.
        assert!(planned.original.is_none());
        assert_eq!(planned.chat(), &chat_ref("t1"));

        // A non-chat Edit is untouched, even with settings on its params.
        assert!(plan(db, &params(None, on.clone()), &flux3, &edit).is_none());
        assert!(plan(db, &params(chat.clone(), off), &flux3, &edit).is_none());
        assert!(plan(db, &params(chat.clone(), None), &flux3, &edit).is_none());
        assert!(plan(db, &params(chat.clone(), on.clone()), &flux3, &vary).is_none());
        assert!(plan(db, &params(chat, on), &flux3, &HashMap::new()).is_none());
    }

    #[test]
    fn an_edit_whose_graph_snaps_back_skips_the_pass() {
        let t = temp_db();
        let db = &t.db;
        let edit = values(serde_json::json!({ "path": "a.png", "sourceId": "g0", "edit": true }));
        let chat_edit = params(Some(chat_ref("t1")), Some(KeepUntouchedParams::default()));
        // Ideogram 4.6's own Ideogram46Snapback already put the unchanged pixels back: the
        // pass would blend the restored picture a second time.
        assert!(plan(db, &chat_edit, &blueprint("ideogram4.6"), &edit).is_none());
        // Every other arch that edits still gets the pass.
        for arch in ["flux2", "flux3"] {
            assert!(
                plan(db, &chat_edit, &blueprint(arch), &edit).is_some(),
                "{arch}"
            );
        }
    }

    #[test]
    fn the_raw_edit_and_change_mask_are_kept_in_the_threads_folder_and_listed() {
        let t = temp_db();
        let lib = t.dir();
        let (thread, message) = thread_with_message(&t.db.lock().unwrap());
        let chat = ChatJobRef {
            thread_id: thread.clone(),
            message_id: message.clone(),
        };
        let mask = png(DynamicImage::ImageLuma8(GrayImage::new(4, 4))).unwrap();
        keep_files(&t.db, lib, &chat, "g9", (b"raw png", "png"), &mask).unwrap();

        let assets = t.db.lock().unwrap().list_chat_assets(&message).unwrap();
        let roles: Vec<AssetRole> = assets.iter().map(|a| a.role).collect();
        assert_eq!(roles, [AssetRole::RawEdit, AssetRole::ChangeMask]);
        let dir = lib.join("chat").join(&thread);
        for asset in &assets {
            let path = PathBuf::from(asset.path.as_deref().unwrap());
            assert_eq!(path.parent(), Some(dir.as_path()), "{path:?}");
            assert_eq!(asset.gallery_item_id, None);
            assert_eq!(asset.meta_json, r#"{"galleryItemId":"g9"}"#);
            // Never an input a generate may read.
            assert!(crate::chat::store::chat_input_file(lib, &path).is_none());
        }
        assert_eq!(
            fs::read(assets[0].path.as_deref().unwrap()).unwrap(),
            b"raw png"
        );
        assert_eq!(fs::read(assets[1].path.as_deref().unwrap()).unwrap(), mask);

        // A message that is gone leaves nothing behind.
        let gone = ChatJobRef {
            thread_id: thread,
            message_id: "gone".into(),
        };
        assert!(keep_files(&t.db, lib, &gone, "g9", (b"raw", "png"), &mask).is_err());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
    }
}
