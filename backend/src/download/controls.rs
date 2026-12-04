use crate::commands::AppState;
use crate::providers::{self, ProviderKind};
use crate::secrets;
use tauri::{AppHandle, Manager};

fn migrate_db_token_to_keyring(db: &crate::db::Db, provider: ProviderKind) -> Result<(), String> {
    let key = provider.token_setting();
    let Ok(Some(db_token)) = db.get_setting(key) else {
        return Ok(());
    };
    let trimmed = db_token.trim();
    if trimmed.is_empty() {
        let _ = db.delete_setting(key);
        return Ok(());
    }
    // Don't overwrite an existing keyring entry; still drop plaintext from DB.
    if secrets::get(provider)?.is_none() {
        secrets::set(provider, trimmed)?;
    }
    db.delete_setting(key)?;
    Ok(())
}

fn load_token_into_memory(provider: ProviderKind) {
    apply_keyring_read(provider, secrets::get(provider));
}

/// Put a credential-store read into memory. A failed read keeps the token this session
/// already holds (a locked or flaky store must not silently sign downloads out) and is
/// logged; Settings shows the same error via `provider_token_status`.
fn apply_keyring_read(provider: ProviderKind, read: Result<Option<String>, String>) {
    match read {
        Ok(token) => providers::set_stored_token(provider, token),
        Err(e) => log::warn!(
            "could not read {} from the OS credential store; keeping the token already loaded: {e}",
            provider.token_setting()
        ),
    }
}

fn load_provider_token(db: &crate::db::Db, provider: ProviderKind) {
    match migrate_db_token_to_keyring(db, provider) {
        Ok(()) => load_token_into_memory(provider),
        Err(e) => {
            log::warn!("provider token migrate ({}): {e}", provider.token_setting());
            // Keep this session working from plaintext until keyring accepts the write.
            if let Ok(Some(token)) = db.get_setting(provider.token_setting()) {
                let trimmed = token.trim();
                if !trimmed.is_empty() {
                    providers::set_stored_token(provider, Some(trimmed.to_string()));
                    return;
                }
            }
            load_token_into_memory(provider);
        }
    }
}

/// Migrate plaintext settings → keyring (once), then load tokens into memory.
pub fn sync_provider_tokens(app: &AppHandle) {
    let state = app.state::<AppState>();
    let Ok(db) = state.db.lock() else {
        return;
    };
    for provider in ProviderKind::ALL {
        load_provider_token(&db, provider);
    }
}

/// Open DB and sync tokens without an AppHandle (app startup before manage).
pub fn migrate_and_load_provider_tokens(db: &crate::db::Db) {
    for provider in ProviderKind::ALL {
        load_provider_token(db, provider);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keyring_read_error_keeps_the_loaded_token() {
        // Only this test touches the process-wide Hugging Face token.
        let url = "https://huggingface.co/org/repo/resolve/main/model.safetensors";
        let header = || providers::auth_header_for(url);

        apply_keyring_read(ProviderKind::HuggingFace, Ok(Some("hf_loaded".into())));
        assert_eq!(header().as_deref(), Some("Bearer hf_loaded"));

        apply_keyring_read(ProviderKind::HuggingFace, Err("store is locked".into()));
        assert_eq!(header().as_deref(), Some("Bearer hf_loaded"));

        apply_keyring_read(ProviderKind::HuggingFace, Ok(Some("hf_replaced".into())));
        assert_eq!(header().as_deref(), Some("Bearer hf_replaced"));
    }
}
