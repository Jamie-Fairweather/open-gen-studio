use super::state::AppState;
use super::util::run_blocking;
use crate::blueprints;
use crate::db::Db;
use crate::download;
use crate::gpu::{
    GpuVendor, NvidiaVariant, SETTING_GPU_VENDOR, SETTING_NVIDIA_PORTABLE_OVERRIDE,
    SETTING_NVIDIA_VARIANT, SETTING_NVIDIA_VARIANT_CARD,
};
use crate::providers::{HfAccess, ProviderKind, TokenCheck};
use crate::secrets::{self, TokenProvider};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use tauri::{AppHandle, State};

const SECRET_SETTING_KEYS: &[&str] = &[download::SETTING_HF_TOKEN, download::SETTING_CIVITAI_TOKEN];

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
fn save_decision(provider: TokenProvider, check: TokenCheck) -> Result<TokenSaveCheck, String> {
    match check {
        TokenCheck::Valid => Ok(TokenSaveCheck::Verified),
        TokenCheck::Unknown => Ok(TokenSaveCheck::Unverified),
        TokenCheck::Rejected => Err(match provider {
            TokenProvider::HuggingFace => "Hugging Face did not accept this token. Check that you copied all of it, or create a new one at huggingface.co/settings/tokens."
                .into(),
            TokenProvider::CivitAi => "CivitAI did not accept this API key. Check that you copied all of it, or create a new one at civitai.com/user/account (API Keys section)."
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

fn provider_kind(provider: TokenProvider) -> ProviderKind {
    match provider {
        TokenProvider::HuggingFace => ProviderKind::HuggingFace,
        TokenProvider::CivitAi => ProviderKind::CivitAi,
    }
}

/// After `provider`'s token changed: retry the sizes its files refused to give (known sizes
/// stay, a token never changes them) and refresh the catalog.
fn refresh_after_token_change(app: &AppHandle, provider: TokenProvider) {
    blueprints::forget_failed_size_probes(provider_kind(provider));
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

#[tauri::command]
#[specta::specta]
pub fn set_setting(state: State<'_, AppState>, key: String, value: String) -> Result<(), String> {
    if SECRET_SETTING_KEYS.contains(&key.as_str()) {
        return Err(
            "Provider tokens must be saved with set_provider_token (OS credential store)".into(),
        );
    }

    if key == SETTING_GPU_VENDOR {
        // Don't re-probe hardware here: a cold WMI/nvidia-smi detect blocks the
        // UI on "Saving…" (and can hang if another detect is already running).
        if GpuVendor::parse(&value).is_none() {
            return Err(format!("Invalid gpu_vendor: {value}"));
        }
    } else if key == SETTING_NVIDIA_PORTABLE_OVERRIDE {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            let parsed = NvidiaVariant::parse(trimmed).ok_or_else(|| {
                format!(
                    "Invalid nvidia_portable_override: {value} (use {}, {}, or empty)",
                    NvidiaVariant::Modern.as_str(),
                    NvidiaVariant::Cu126.as_str()
                )
            })?;
            let _ = parsed.as_str();
        }
    }

    let db = state.db.lock().map_err(|e| e.to_string())?;
    if key == SETTING_GPU_VENDOR {
        return save_gpu_vendor(&db, &value);
    }
    db.set_setting(&key, &value)?;
    Ok(())
}

/// Save `gpu_vendor`; a different vendor drops the saved NVIDIA build (and its card) so the
/// next install probes the card again instead of reusing another vendor's answer. A new card
/// from the same vendor is caught at install time by comparing the saved card.
fn save_gpu_vendor(db: &Db, value: &str) -> Result<(), String> {
    let previous = db
        .get_setting(SETTING_GPU_VENDOR)?
        .as_deref()
        .and_then(GpuVendor::parse);
    if previous != GpuVendor::parse(value) {
        db.delete_setting(SETTING_NVIDIA_VARIANT)?;
        db.delete_setting(SETTING_NVIDIA_VARIANT_CARD)?;
    }
    db.set_setting(SETTING_GPU_VENDOR, value)
}

#[tauri::command]
#[specta::specta]
pub async fn set_provider_token(
    app: AppHandle,
    provider: TokenProvider,
    value: String,
) -> Result<TokenSaveCheck, String> {
    run_blocking(move || {
        // Ask the provider first, so a mistyped token fails here instead of as a late
        // 401/403 in the download queue.
        let check = save_decision(
            provider,
            crate::providers::check_token(provider_kind(provider), &value),
        )?;
        secrets::set(provider, &value)?;
        crate::providers::set_stored_token(provider_kind(provider), secrets::get(provider)?);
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

#[tauri::command]
#[specta::specta]
pub async fn clear_provider_token(app: AppHandle, provider: TokenProvider) -> Result<(), String> {
    run_blocking(move || {
        secrets::delete(provider)?;
        crate::providers::set_stored_token(provider_kind(provider), None);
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
        saved_token_state(secrets::get(TokenProvider::HuggingFace));
    let (civitai, civitai_error) = saved_token_state(secrets::get(TokenProvider::CivitAi));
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
            save_decision(TokenProvider::HuggingFace, TokenCheck::Valid),
            Ok(TokenSaveCheck::Verified)
        );
        assert_eq!(
            save_decision(TokenProvider::CivitAi, TokenCheck::Unknown),
            Ok(TokenSaveCheck::Unverified)
        );
        let hf = save_decision(TokenProvider::HuggingFace, TokenCheck::Rejected).unwrap_err();
        assert!(hf.contains("Hugging Face did not accept"), "{hf}");
        let civitai = save_decision(TokenProvider::CivitAi, TokenCheck::Rejected).unwrap_err();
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
}
