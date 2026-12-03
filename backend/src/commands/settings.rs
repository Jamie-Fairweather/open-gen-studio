use super::state::AppState;
use super::util::run_blocking;
use crate::blueprints;
use crate::download;
use crate::gpu::{GpuVendor, NvidiaVariant, SETTING_GPU_VENDOR, SETTING_NVIDIA_PORTABLE_OVERRIDE};
use crate::providers::ProviderKind;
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

fn refresh_after_token_change(app: &AppHandle) {
    blueprints::clear_remote_size_cache();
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
    db.set_setting(&key, &value)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn set_provider_token(
    app: AppHandle,
    provider: TokenProvider,
    value: String,
) -> Result<(), String> {
    run_blocking(move || {
        secrets::set(provider, &value)?;
        crate::providers::set_stored_token(provider_kind(provider), secrets::get(provider)?);
        refresh_after_token_change(&app);
        Ok(())
    })
    .await
}

#[tauri::command]
#[specta::specta]
pub async fn clear_provider_token(app: AppHandle, provider: TokenProvider) -> Result<(), String> {
    run_blocking(move || {
        secrets::delete(provider)?;
        crate::providers::set_stored_token(provider_kind(provider), None);
        refresh_after_token_change(&app);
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
}
