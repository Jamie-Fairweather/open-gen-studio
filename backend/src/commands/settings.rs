use super::state::AppState;
use super::util::run_blocking;
use crate::blueprints;
use crate::comfy::LaunchOptions;
use crate::db::{Db, SettingKey};
use crate::gpu::{
    GpuVendor, NvidiaVariant, SETTING_GPU_VENDOR, SETTING_NVIDIA_VARIANT,
    SETTING_NVIDIA_VARIANT_CARD,
};
use crate::ipc::BlueprintsUpdated;
use crate::providers::{
    HfAccess, ProviderKind, TokenCheck, SETTING_CIVITAI_TOKEN, SETTING_HF_TOKEN,
};
use crate::secrets;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use tauri::{AppHandle, State};
use tauri_specta::Event;

const SECRET_SETTING_KEYS: &[&str] = &[SETTING_HF_TOKEN, SETTING_CIVITAI_TOKEN];

/// Which provider tokens exist and where they come from (never the secrets themselves).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProviderTokenStatus {
    /// A Hugging Face token is saved in the OS credential store.
    pub huggingface: bool,
    /// A CivitAI API key is saved in the OS credential store.
    pub civitai: bool,
    /// Environment variable (`HF_TOKEN` / `HUGGING_FACE_HUB_TOKEN`) that also supplies a
    /// Hugging Face token. Downloads use it whenever no token is saved; Clear can't stop it.
    pub huggingface_env_var: Option<String>,
    /// `CIVITAI_API_KEY` when set. Downloads use it whenever no key is saved; Clear can't stop it.
    pub civitai_env_var: Option<String>,
    /// Why the saved Hugging Face token couldn't be read from the OS credential store.
    pub huggingface_error: Option<String>,
    /// Why the saved CivitAI API key couldn't be read from the OS credential store.
    pub civitai_error: Option<String>,
}

/// Whether the provider confirmed a token as it was saved. A token the provider refuses is
/// never saved: `set_provider_token` fails instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum TokenSaveCheck {
    /// The provider accepted the token.
    Verified,
    /// The provider could not be asked (offline, timeout, rate limit), so it was saved
    /// unchecked; a wrong token still shows up when a download starts.
    Unverified,
}

/// Save or refuse a token from what its provider said about it.
fn save_decision(provider: ProviderKind, check: TokenCheck) -> Result<TokenSaveCheck, String> {
    match check {
        TokenCheck::Valid => Ok(TokenSaveCheck::Verified),
        TokenCheck::Unknown => Ok(TokenSaveCheck::Unverified),
        TokenCheck::Rejected => Err(match provider {
            ProviderKind::HuggingFace => "Hugging Face did not accept this token. Check that you copied all of it, or create a new one at huggingface.co/settings/tokens."
                .into(),
            ProviderKind::CivitAi => "CivitAI did not accept this API key. Check that you copied all of it, or create a new one at civitai.com/user/account (API Keys section)."
                .into(),
        }),
    }
}

/// Saved-or-not plus the read error, from one credential-store read.
fn saved_token_state(read: Result<Option<String>, String>) -> (bool, Option<String>) {
    match read {
        Ok(token) => (token.is_some(), None),
        Err(e) => (false, Some(e)),
    }
}

/// After `provider`'s token changed: retry the sizes its files refused to give (known sizes
/// stay, a token never changes them) and refresh the catalog.
fn refresh_after_token_change(app: &AppHandle, provider: ProviderKind) {
    blueprints::forget_failed_size_probes(provider);
    blueprints::enqueue_size_probe(app);
}

#[tauri::command]
#[specta::specta]
pub fn list_settings(state: State<'_, AppState>) -> Result<HashMap<String, String>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    Ok(db
        .list_settings()?
        .into_iter()
        .filter(|(key, _)| !SECRET_SETTING_KEYS.contains(&key.as_str()))
        .collect())
}

/// Save one screen-owned setting. `key` is a [`SettingKey`], so a key the screens don't own
/// (a provider token, the backend's own rows) is refused before this runs.
///
/// A setting that changes which model files Blueprints pick (the GPU vendor, smaller model
/// files) sends `blueprints://updated`, so the screens list the new files and sizes.
#[tauri::command]
#[specta::specta]
pub fn set_setting(
    app: AppHandle,
    state: State<'_, AppState>,
    key: SettingKey,
    value: String,
) -> Result<(), String> {
    {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        save_setting(&db, key, &value)?;
    }
    if blueprints::file_choice_depends_on(key) {
        let _ = BlueprintsUpdated(String::new()).emit(&app);
    }
    Ok(())
}

/// Check and store `value` (trimmed) under `key`.
fn save_setting(db: &Db, key: SettingKey, value: &str) -> Result<(), String> {
    let value = value.trim();
    match key {
        // Don't re-probe hardware here: a cold WMI/nvidia-smi detect blocks the
        // UI on "Saving…" (and can hang if another detect is already running).
        SettingKey::GpuVendor => {
            let vendor =
                GpuVendor::parse(value).ok_or_else(|| format!("Invalid gpu_vendor: {value}"))?;
            return save_gpu_vendor(db, vendor.as_str());
        }
        SettingKey::NvidiaPortableOverride
            if !value.is_empty() && NvidiaVariant::parse(value).is_none() =>
        {
            return Err(format!(
                "Invalid nvidia_portable_override: {value} (use {}, {}, or empty)",
                NvidiaVariant::Modern.as_str(),
                NvidiaVariant::Cu126.as_str()
            ));
        }
        _ => {}
    }
    db.set_setting(key.as_str(), value)
}

/// Save `gpu_vendor`; a different vendor drops the saved NVIDIA build (and its card) so the
/// next install probes the card again instead of reusing another vendor's answer, and drops
/// the GPU picked for ComfyUI, whose number meant one of the old vendor's cards. A new card
/// from the same vendor is caught at install time by comparing the saved card.
fn save_gpu_vendor(db: &Db, value: &str) -> Result<(), String> {
    let previous = db
        .get_setting(SETTING_GPU_VENDOR)?
        .as_deref()
        .and_then(GpuVendor::parse);
    if previous != GpuVendor::parse(value) {
        db.delete_setting(SETTING_NVIDIA_VARIANT)?;
        db.delete_setting(SETTING_NVIDIA_VARIANT_CARD)?;
        LaunchOptions::forget_cuda_device(db)?;
    }
    db.set_setting(SETTING_GPU_VENDOR, value)
}

#[tauri::command]
#[specta::specta]
pub async fn set_provider_token(
    app: AppHandle,
    provider: ProviderKind,
    value: String,
) -> Result<TokenSaveCheck, String> {
    run_blocking(move || {
        // Ask the provider first, so a mistyped token fails here instead of as a late
        // 401/403 in the download queue.
        let check = save_decision(provider, crate::providers::check_token(provider, &value))?;
        secrets::set(provider, &value)?;
        crate::providers::set_stored_token(provider, secrets::get(provider)?);
        refresh_after_token_change(&app, provider);
        Ok(check)
    })
    .await
}

/// For each Hugging Face file URL, whether the token downloads would use can fetch it (in
/// the same order). Run before queueing a gated model, so a missing license acceptance or
/// a refused token is caught before the download starts.
#[tauri::command]
#[specta::specta]
pub async fn check_hf_access(urls: Vec<String>) -> Result<Vec<HfAccess>, String> {
    run_blocking(move || {
        Ok(urls
            .iter()
            .map(|url| crate::providers::hf_access(url))
            .collect())
    })
    .await
}

/// The license of the image safety check's classifier, which installs with Official
/// Blueprints: Settings > About lists it with the other model licenses.
#[tauri::command]
#[specta::specta]
pub fn get_image_check_license() -> blueprints::ModelLicense {
    crate::safety::image_check::MODEL_LICENSE.to_license()
}

#[tauri::command]
#[specta::specta]
pub async fn clear_provider_token(app: AppHandle, provider: ProviderKind) -> Result<(), String> {
    run_blocking(move || {
        secrets::delete(provider)?;
        crate::providers::set_stored_token(provider, None);
        refresh_after_token_change(&app, provider);
        Ok(())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn provider_token_status() -> Result<ProviderTokenStatus, String> {
    run_blocking(token_status).await
}

fn token_status() -> Result<ProviderTokenStatus, String> {
    let (huggingface, huggingface_error) =
        saved_token_state(secrets::get(ProviderKind::HuggingFace));
    let (civitai, civitai_error) = saved_token_state(secrets::get(ProviderKind::CivitAi));
    let env_var = |provider| crate::providers::env_token_var(provider).map(str::to_string);
    Ok(ProviderTokenStatus {
        huggingface,
        civitai,
        huggingface_env_var: env_var(ProviderKind::HuggingFace),
        civitai_env_var: env_var(ProviderKind::CivitAi),
        huggingface_error,
        civitai_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credential_store_errors_are_reported_not_hidden() {
        assert_eq!(saved_token_state(Ok(Some("t".into()))), (true, None));
        assert_eq!(saved_token_state(Ok(None)), (false, None));
        assert_eq!(
            saved_token_state(Err("access denied".into())),
            (false, Some("access denied".into()))
        );
    }

    #[test]
    fn refused_tokens_are_not_saved_and_unchecked_ones_say_so() {
        assert_eq!(
            save_decision(ProviderKind::HuggingFace, TokenCheck::Valid),
            Ok(TokenSaveCheck::Verified)
        );
        assert_eq!(
            save_decision(ProviderKind::CivitAi, TokenCheck::Unknown),
            Ok(TokenSaveCheck::Unverified)
        );
        let hf = save_decision(ProviderKind::HuggingFace, TokenCheck::Rejected).unwrap_err();
        assert!(hf.contains("Hugging Face did not accept"), "{hf}");
        let civitai = save_decision(ProviderKind::CivitAi, TokenCheck::Rejected).unwrap_err();
        assert!(civitai.contains("CivitAI did not accept"), "{civitai}");
    }

    #[test]
    fn changing_gpu_vendor_forgets_the_saved_nvidia_build() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-gpu-vendor-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        let db = Db::open(&dir).unwrap();
        let variant = |db: &Db| db.get_setting(SETTING_NVIDIA_VARIANT).unwrap();

        let card = |db: &Db| db.get_setting(SETTING_NVIDIA_VARIANT_CARD).unwrap();

        save_gpu_vendor(&db, "nvidia").unwrap();
        db.set_setting(SETTING_NVIDIA_VARIANT, "cu126").unwrap();
        db.set_setting(SETTING_NVIDIA_VARIANT_CARD, "GTX 1080")
            .unwrap();

        // Same vendor (even spelled differently) keeps the saved build.
        save_gpu_vendor(&db, " NVIDIA ").unwrap();
        assert_eq!(variant(&db).as_deref(), Some("cu126"));
        assert_eq!(card(&db).as_deref(), Some("GTX 1080"));

        save_gpu_vendor(&db, "amd").unwrap();
        assert_eq!(variant(&db), None);
        assert_eq!(card(&db), None);
        assert_eq!(
            db.get_setting(SETTING_GPU_VENDOR).unwrap().as_deref(),
            Some("amd")
        );

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn temp_db(name: &str) -> (Db, std::path::PathBuf) {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("ogs-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        (Db::open(&dir).unwrap(), dir)
    }

    #[test]
    fn changing_gpu_vendor_forgets_the_gpu_picked_for_comfy() {
        let (db, dir) = temp_db("vendor-cuda");
        save_setting(&db, SettingKey::GpuVendor, "nvidia").unwrap();
        let picked = LaunchOptions {
            low_vram: true,
            cuda_device: Some(1),
            disable_metadata: false,
        };
        picked.save(&db).unwrap();

        save_setting(&db, SettingKey::GpuVendor, "nvidia").unwrap();
        assert_eq!(LaunchOptions::load(&db).unwrap(), picked);

        save_setting(&db, SettingKey::GpuVendor, "amd").unwrap();
        assert_eq!(
            LaunchOptions::load(&db).unwrap(),
            LaunchOptions {
                cuda_device: None,
                ..picked
            }
        );
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_values_are_trimmed_and_checked() {
        let (db, dir) = temp_db("save-setting");
        let get = |key: SettingKey| db.get_setting(key.as_str()).unwrap();

        save_setting(&db, SettingKey::SelectedBlueprint, "  official@flux \n").unwrap();
        assert_eq!(
            get(SettingKey::SelectedBlueprint).as_deref(),
            Some("official@flux")
        );

        save_setting(&db, SettingKey::GpuVendor, " NVIDIA ").unwrap();
        assert_eq!(get(SettingKey::GpuVendor).as_deref(), Some("nvidia"));
        let err = save_setting(&db, SettingKey::GpuVendor, "voodoo").unwrap_err();
        assert!(err.contains("Invalid gpu_vendor"), "{err}");
        assert_eq!(get(SettingKey::GpuVendor).as_deref(), Some("nvidia"));

        save_setting(&db, SettingKey::NvidiaPortableOverride, " cu126 ").unwrap();
        assert_eq!(
            get(SettingKey::NvidiaPortableOverride).as_deref(),
            Some("cu126")
        );
        save_setting(&db, SettingKey::NvidiaPortableOverride, "  ").unwrap();
        assert_eq!(get(SettingKey::NvidiaPortableOverride).as_deref(), Some(""));
        let err = save_setting(&db, SettingKey::NvidiaPortableOverride, "cu999").unwrap_err();
        assert!(err.contains("Invalid nvidia_portable_override"), "{err}");

        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
