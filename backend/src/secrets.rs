//! OS credential store for provider API tokens (Windows Credential Manager, etc.).

use crate::providers::ProviderKind;
use keyring::Entry;

/// Service name release builds save tokens under.
const RELEASE_SERVICE: &str = "Open Gen Studio";

/// Service name this build saves tokens under. Debug builds use their own, like their data
/// folder and bundle id, so a dev build never reads a release build's tokens and its
/// "Remove all app data" never clears them.
const SERVICE: &str = if cfg!(debug_assertions) {
    "Open Gen Studio Dev"
} else {
    RELEASE_SERVICE
};

fn entry(provider: ProviderKind) -> Result<Entry, String> {
    Entry::new(SERVICE, provider.token_setting()).map_err(|e| e.to_string())
}

/// The saved token for `provider`, or `None` when none is saved (or it is blank).
///
/// # Errors
/// When the credential store can't be read.
pub fn get(provider: ProviderKind) -> Result<Option<String>, String> {
    match entry(provider)?.get_password() {
        Ok(password) => {
            let trimmed = password.trim().to_string();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed))
            }
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Store a token; empty/whitespace clears the entry.
///
/// # Errors
/// When the credential store can't be written.
pub fn set(provider: ProviderKind, value: &str) -> Result<(), String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return delete(provider);
    }
    entry(provider)?
        .set_password(trimmed)
        .map_err(|e| e.to_string())
}

/// Remove the saved token for `provider`; nothing saved is not an error.
///
/// # Errors
/// When the credential store can't be written.
pub fn delete(provider: ProviderKind) -> Result<(), String> {
    match entry(provider)?.delete_credential() {
        Ok(()) => Ok(()),
        Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debug_builds_keep_their_tokens_apart_from_release() {
        // Tests are debug builds: they save, read and clear tokens under their own name.
        assert_ne!(SERVICE, RELEASE_SERVICE);
        // Renaming the release service would lose every release user's saved tokens.
        assert_eq!(RELEASE_SERVICE, "Open Gen Studio");
    }
}
