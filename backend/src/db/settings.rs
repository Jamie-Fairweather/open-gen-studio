use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use specta::Type;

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
        }
    }
}

/// The paths in setting `key`'s JSON value (JSON pointers), stored relative to the library
/// folder. Only the Studio session holds one: the image Image-to-Prompt last had open
/// (`imageToPrompt.imagePath`, written by `frontend/lib/tools-session/persist.ts`).
pub(super) fn setting_path_fields(key: &str) -> &'static [&'static str] {
    if key == SettingKey::StudioSession.as_str() {
        &["/imageToPrompt/imagePath"]
    } else {
        &[]
    }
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
