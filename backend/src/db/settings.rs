use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::data_path::pointed_mut;
use super::Db;
use crate::gpu::{SETTING_GPU_VENDOR, SETTING_NVIDIA_PORTABLE_OVERRIDE};

/// Every setting the screens may write with `set_setting`. Anything else is refused at the
/// IPC boundary: the backend's own rows (the saved NVIDIA build, the install-ledger marker,
/// ComfyUI launch options) have their own commands, and provider tokens live in the OS
/// credential store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum SettingKey {
    /// GPU vendor ComfyUI is installed for (`nvidia`, `amd`, `intel`).
    #[serde(rename = "gpu_vendor")]
    GpuVendor,
    /// Forced NVIDIA portable build (`modern`, `cu126`), or empty for automatic.
    #[serde(rename = "nvidia_portable_override")]
    NvidiaPortableOverride,
    /// Blueprint the Studio last had open.
    #[serde(rename = "selected_blueprint_id")]
    SelectedBlueprint,
    /// Gallery rail open (`1`) or closed (`0`).
    #[serde(rename = "ui_gallery_open")]
    GalleryOpen,
    /// Advanced settings section open (`1`) or closed (`0`).
    #[serde(rename = "ui_advanced_open")]
    AdvancedOpen,
    /// The Studio's last session (JSON).
    #[serde(rename = "ui_studio_session_v1")]
    StudioSession,
    /// Where the first-run wizard was left (JSON), or empty once it is done.
    #[serde(rename = "ui_first_run_v1")]
    FirstRunState,
    /// `1` once the first-run wizard has finished.
    #[serde(rename = "first_run_complete")]
    FirstRunComplete,
    /// Gated Hugging Face repos whose terms the user said they accepted (JSON list).
    #[serde(rename = "hf_gated_terms_accepted")]
    HfTermsAccepted,
    /// `0` turns off the OS notification when work finishes in the background; anything else
    /// (or no row) leaves it on.
    #[serde(rename = "notify_when_done")]
    NotifyWhenDone,
    /// `0` stops Export, Save as and drag-out from writing the prompt and settings into
    /// image copies (A1111-style `parameters` text: a PNG text chunk, or EXIF `UserComment`
    /// in a JPEG or WebP); anything else (or no row) writes them.
    #[serde(rename = "export_parameters")]
    ExportParameters,
    /// `0` makes Blueprints always use their standard model files; anything else (or no
    /// row) lets them pick a smaller file the GPU runs well (int8 on NVIDIA RTX 20-series and
    /// newer, nvfp4 on RTX 50) where the manifest offers one.
    #[serde(rename = "smaller_model_files")]
    SmallerModelFiles,
    /// The app version whose update offer the user dismissed with "Skip this version"; the
    /// launch check stays quiet about it. Empty or no row: nothing skipped.
    #[serde(rename = "update_skipped_version")]
    UpdateSkippedVersion,
    /// Settings → Start in: `studio` or `chat` opens in that mode at every launch; anything
    /// else (`last`, or no row, as on every install from before it) opens where the app was
    /// left ([`Self::LastMode`]). Setup never writes it: its pick only decides where the
    /// first launch lands.
    #[serde(rename = "start_in")]
    StartIn,
    /// The mode the app was last in (`studio` or `chat`), for Start in's "Where I left off".
    #[serde(rename = "ui_last_mode")]
    LastMode,
    /// Chat's last session (JSON): the open thread, and each thread's unsent draft with the
    /// pictures waiting in it.
    #[serde(rename = "ui_chat_session_v1")]
    ChatSession,
}

impl SettingKey {
    /// Every key, for tests that check each one round-trips.
    #[cfg(test)]
    pub const ALL: &'static [Self] = &[
        Self::GpuVendor,
        Self::NvidiaPortableOverride,
        Self::SelectedBlueprint,
        Self::GalleryOpen,
        Self::AdvancedOpen,
        Self::StudioSession,
        Self::FirstRunState,
        Self::FirstRunComplete,
        Self::HfTermsAccepted,
        Self::NotifyWhenDone,
        Self::ExportParameters,
        Self::SmallerModelFiles,
        Self::UpdateSkippedVersion,
        Self::StartIn,
        Self::LastMode,
        Self::ChatSession,
    ];

    /// The `settings.key` this setting is stored under (the same text the screens send).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::GpuVendor => SETTING_GPU_VENDOR,
            Self::NvidiaPortableOverride => SETTING_NVIDIA_PORTABLE_OVERRIDE,
            Self::SelectedBlueprint => "selected_blueprint_id",
            Self::GalleryOpen => "ui_gallery_open",
            Self::AdvancedOpen => "ui_advanced_open",
            Self::StudioSession => "ui_studio_session_v1",
            Self::FirstRunState => "ui_first_run_v1",
            Self::FirstRunComplete => "first_run_complete",
            Self::HfTermsAccepted => "hf_gated_terms_accepted",
            Self::NotifyWhenDone => "notify_when_done",
            Self::ExportParameters => "export_parameters",
            Self::SmallerModelFiles => "smaller_model_files",
            Self::UpdateSkippedVersion => "update_skipped_version",
            Self::StartIn => "start_in",
            Self::LastMode => "ui_last_mode",
            Self::ChatSession => "ui_chat_session_v1",
        }
    }
}

/// The paths in the Studio session (JSON pointers): the images Image-to-Prompt last had
/// open (the list `imageToPrompt.imagePaths`, written by
/// `frontend/lib/tools-session/persist.ts`; older builds saved one `imageToPrompt.imagePath`),
/// and the Vary start image and its inpaint mask (`startImage.path`, `startImage.maskPath`,
/// written by `frontend/lib/blueprint-session/image-persist.ts`).
const STUDIO_SESSION_PATH_FIELDS: &[&str] = &[
    "/imageToPrompt/imagePath",
    "/imageToPrompt/imagePaths",
    "/startImage/path",
    "/startImage/maskPath",
];

/// The paths in the Chat session (JSON pointers, `*` for every draft and every picture in
/// it), written by `frontend/lib/chat/session.ts`: each picture waiting in a thread's draft,
/// as the file it shows (`path`: the upload, or the Gallery picture's thumbnail) and, for
/// an upload, the file Send reads (`input.path`).
const CHAT_SESSION_PATH_FIELDS: &[&str] = &[
    "/drafts/*/pictures/*/path",
    "/drafts/*/pictures/*/input/path",
];

/// The sessions that show image files, each with its path fields: the upload sweep keeps
/// those files ([`Db::session_paths`]).
const SESSIONS: &[(SettingKey, &[&str])] = &[
    (SettingKey::StudioSession, STUDIO_SESSION_PATH_FIELDS),
    (SettingKey::ChatSession, CHAT_SESSION_PATH_FIELDS),
];

/// The paths in setting `key`'s JSON value (JSON pointers), stored relative to the library
/// folder. Only the sessions hold any ([`SESSIONS`]).
pub(super) fn setting_path_fields(key: &str) -> &'static [&'static str] {
    SESSIONS
        .iter()
        .find(|(session, _)| session.as_str() == key)
        .map_or(&[], |(_, fields)| fields)
}

/// The paths set in a session's JSON (`session`) at `fields`, each of a list's in order,
/// skipping empty and missing ones.
fn session_paths_in(session: &str, fields: &[&str]) -> Vec<String> {
    let Ok(mut json) = serde_json::from_str::<serde_json::Value>(session) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for field in fields {
        for value in pointed_mut(&mut json, field) {
            let items: Vec<&serde_json::Value> = match value {
                serde_json::Value::Array(items) => items.iter().collect(),
                one => vec![&*one],
            };
            out.extend(
                items
                    .into_iter()
                    .filter_map(serde_json::Value::as_str)
                    .filter(|p| !p.trim().is_empty())
                    .map(str::to_string),
            );
        }
    }
    out
}

impl Db {
    /// Every setting, paths resolved under the library folder.
    pub fn list_settings(&self) -> Result<Vec<(String, String)>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT key, value FROM settings ORDER BY key")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map([], |row| {
                let key: String = row.get(0)?;
                let value: String = row.get(1)?;
                let value = self.root.resolve_json(&value, setting_path_fields(&key));
                Ok((key, value))
            })
            .map_err(|e| e.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())
    }

    /// Setting `key`, paths resolved under the library folder.
    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let value: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM settings WHERE key = ?1",
                params![key],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        Ok(value.map(|v| self.root.resolve_json(&v, setting_path_fields(key))))
    }

    /// Store `value` under `key`, paths inside the library stored relative to it.
    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let value = self.root.store_json(value, setting_path_fields(key));
        self.conn
            .execute(
                "INSERT INTO settings (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                params![key, value],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// The image files the saved sessions show (the Studio's Vary start image and its
    /// inpaint mask and Image-to-Prompt images; the pictures waiting in Chat's drafts),
    /// resolved under the library folder. The upload sweep keeps them, so the sessions still
    /// show them after a restart. A session that is not saved, or not valid JSON, names none.
    ///
    /// # Errors
    /// When the settings table can't be read.
    pub fn session_paths(&self) -> Result<Vec<String>, String> {
        let mut out = Vec::new();
        for (key, fields) in SESSIONS {
            if let Some(session) = self.get_setting(key.as_str())? {
                out.extend(session_paths_in(&session, fields));
            }
        }
        Ok(out)
    }

    pub fn delete_setting(&self, key: &str) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM settings WHERE key = ?1", params![key])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_stored_under_the_name_the_screens_send() {
        for key in SettingKey::ALL {
            let sent = serde_json::to_value(key).unwrap();
            assert_eq!(sent, serde_json::json!(key.as_str()), "{key:?}");
            let back: SettingKey = serde_json::from_value(sent).unwrap();
            assert_eq!(back, *key);
        }
    }

    #[test]
    fn a_session_names_only_the_paths_it_sets() {
        let full = serde_json::json!({
            "v": 1,
            "imageToPrompt": { "imagePath": null },
            "startImage": { "path": "C:/lib/a.png", "maskPath": "C:/lib/m.png", "sourceId": "g1" },
        });
        assert_eq!(
            session_paths_in(&full.to_string(), STUDIO_SESSION_PATH_FIELDS),
            vec!["C:/lib/a.png".to_string(), "C:/lib/m.png".to_string()]
        );
        let no_mask =
            serde_json::json!({ "startImage": { "path": "C:/lib/a.png", "maskPath": "" } });
        assert_eq!(
            session_paths_in(&no_mask.to_string(), STUDIO_SESSION_PATH_FIELDS),
            vec!["C:/lib/a.png"]
        );
        for junk in [
            "",
            "not json",
            "[]",
            r#"{"startImage":null}"#,
            r#"{"startImage":{"path":7}}"#,
            r#"{"imageToPrompt":{"imagePaths":[7, "", null]}}"#,
        ] {
            assert!(
                session_paths_in(junk, STUDIO_SESSION_PATH_FIELDS).is_empty(),
                "{junk}"
            );
        }
    }

    #[test]
    fn every_image_to_prompt_image_in_a_session_is_a_path() {
        let session = serde_json::json!({
            "imageToPrompt": { "imagePaths": ["C:/lib/a.png", "C:/lib/b.png"] },
            "startImage": { "path": "C:/lib/s.png" },
        });
        assert_eq!(
            session_paths_in(&session.to_string(), STUDIO_SESSION_PATH_FIELDS),
            vec!["C:/lib/a.png", "C:/lib/b.png", "C:/lib/s.png"]
        );
        // A session an older build saved names one image.
        let old = serde_json::json!({ "imageToPrompt": { "imagePath": "C:/lib/a.png" } });
        assert_eq!(
            session_paths_in(&old.to_string(), STUDIO_SESSION_PATH_FIELDS),
            vec!["C:/lib/a.png"]
        );
    }

    #[test]
    fn a_chat_session_names_the_pictures_waiting_in_every_draft() {
        let session = serde_json::json!({
            "v": 1,
            "threadId": "t1",
            "drafts": {
                "t1": {
                    "text": "make it blue",
                    "pictures": [
                        {
                            "input": { "kind": "file", "path": "C:/lib/prompt-tools/upload_a.png" },
                            "path": "C:/lib/prompt-tools/upload_a.png",
                        },
                        {
                            "input": { "kind": "gallery", "id": "g1" },
                            "path": "C:/lib/gallery/thumbs/g1.webp",
                        },
                    ],
                },
                "new": {
                    "pictures": [{
                        "input": { "kind": "file", "path": "C:/lib/prompt-tools/upload_b.png" },
                        "path": "C:/lib/prompt-tools/upload_b.png",
                    }],
                },
            },
        });
        let mut paths = session_paths_in(&session.to_string(), CHAT_SESSION_PATH_FIELDS);
        paths.sort();
        paths.dedup();
        assert_eq!(
            paths,
            vec![
                "C:/lib/gallery/thumbs/g1.webp",
                "C:/lib/prompt-tools/upload_a.png",
                "C:/lib/prompt-tools/upload_b.png",
            ]
        );
        assert_eq!(
            setting_path_fields(SettingKey::ChatSession.as_str()),
            CHAT_SESSION_PATH_FIELDS
        );
        assert!(setting_path_fields(SettingKey::LastMode.as_str()).is_empty());
        for junk in ["", "{}", r#"{"drafts":[]}"#, r#"{"drafts":{"t1":null}}"#] {
            assert!(
                session_paths_in(junk, CHAT_SESSION_PATH_FIELDS).is_empty(),
                "{junk}"
            );
        }
    }

    #[test]
    fn keys_the_screens_may_not_write_are_refused() {
        for key in [
            "huggingface_token",
            "civitai_api_key",
            "gpu_nvidia_variant",
            "model_assets_backfill",
            "comfy_low_vram",
            "catalog_repo",
            "anything",
        ] {
            assert!(
                serde_json::from_value::<SettingKey>(serde_json::json!(key)).is_err(),
                "{key}"
            );
        }
    }
}
