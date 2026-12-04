use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use tauri::AppHandle;

use crate::download;
use crate::providers::{self, Backoff, ProviderKind};

/// Process-local cache of URL → Content-Length (from HEAD / Range probe), for showing
/// download sizes and progress totals. Persisted to app data so cold start shows sizes
/// without probing. It never decides whether a file is installed: that is the install
/// ledger (`model_assets`). A download step's fresh probe refreshes it
/// ([`remember_remote_size`]), so a file re-uploaded upstream shows its new size.
static REMOTE_SIZE_CACHE: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();

/// URLs whose size probe failed, waiting before the next try, so the catalog probe and
/// the download worker (which fills job totals every pass) don't probe them again and
/// again.
static SIZE_BACKOFF: Backoff = Backoff::new();

fn remote_size_cache() -> &'static Mutex<HashMap<String, u64>> {
    REMOTE_SIZE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn remote_size_cache_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join("remote-size-cache.json"))
}

fn gated_cache_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::app_paths::app_data_dir(app)?.join("hf-gated-cache.json"))
}

/// Load the saved URL sizes and Hugging Face gated answers before the first blueprint
/// list (call from setup), so a warm start lists the catalog without any network check.
pub fn load_probe_caches(app: &AppHandle) {
    if let Ok(path) = gated_cache_path(app) {
        providers::load_hf_gated_cache(&path);
    }
    let Ok(path) = remote_size_cache_path(app) else {
        return;
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(map) = serde_json::from_str::<HashMap<String, u64>>(&raw) else {
        return;
    };
    if let Ok(mut cache) = remote_size_cache().lock() {
        for (k, v) in map {
            cache.entry(k).or_insert(v);
        }
    }
}

/// Save the URL sizes and Hugging Face gated answers found so far (see
/// [`load_probe_caches`]).
pub(crate) fn save_probe_caches(app: &AppHandle) {
    match gated_cache_path(app).and_then(|path| providers::save_hf_gated_cache(&path)) {
        Ok(()) => {}
        Err(e) => log::warn!("could not save the gated cache: {e}"),
    }
    let Ok(path) = remote_size_cache_path(app) else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let snapshot = match remote_size_cache().lock() {
        Ok(cache) => cache.clone(),
        Err(_) => return,
    };
    if let Ok(raw) = serde_json::to_string(&snapshot) {
        let _ = fs::write(path, raw);
    }
}

/// Let `provider`'s failed size probes run again now (its token just changed, so files
/// that refused before may answer). Sizes already known stay: a token never changes them.
pub fn forget_failed_size_probes(provider: ProviderKind) {
    SIZE_BACKOFF.forget_where(|url| providers::detect(url) == Some(provider));
}

pub(crate) fn cached_remote_size(url: &str) -> Option<u64> {
    remote_size_cache()
        .lock()
        .ok()
        .and_then(|cache| cache.get(url).copied())
}

/// Store a size just measured for `url` (a fresh probe, or a finished download), replacing
/// whatever an older probe saved.
pub(crate) fn remember_remote_size(url: &str, size: u64) {
    if let Ok(mut cache) = remote_size_cache().lock() {
        cache.insert(url.to_string(), size);
    }
}

/// Whether probing the size of a file is worth it: a gated file answers only with a token,
/// so without one the probe is sure to fail.
pub(crate) fn size_probe_wanted(gated: bool, has_token: bool) -> bool {
    !gated || has_token
}

/// True when the catalog's size probe would go to the network for `url` now: its size is
/// unknown, the probe can work (see [`size_probe_wanted`]), and it is not waiting after a
/// failed probe.
pub(crate) fn remote_size_due(url: &str, gated: bool) -> bool {
    cached_remote_size(url).is_none()
        && size_probe_wanted(gated, providers::auth_header_for(url).is_some())
        && SIZE_BACKOFF.may_try(url)
}

/// Cached size of `url`, probing the network on a miss. A failed probe (offline, a URL that
/// won't resolve, an HTML page) caches nothing, and the URL is not probed again until a
/// wait that grows with each failure is over.
pub(crate) fn probe_remote_size(url: &str) -> Option<u64> {
    probe_remote_size_with(url, |url| {
        download::remote_content_length(url).ok().flatten()
    })
}

/// [`probe_remote_size`] with the network probe passed in, so tests can stand in for it.
fn probe_remote_size_with(url: &str, probe: impl FnOnce(&str) -> Option<u64>) -> Option<u64> {
    if let Some(n) = cached_remote_size(url) {
        return Some(n);
    }
    if !SIZE_BACKOFF.may_try(url) {
        return None;
    }
    let Some(size) = probe(url) else {
        SIZE_BACKOFF.failed(url);
        return None;
    };
    SIZE_BACKOFF.succeeded(url);
    remember_remote_size(url, size);
    Some(size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_resolve_caches_nothing() {
        let url = "https://civitai.com/models/2?modelVersionId=not-a-number";
        assert_eq!(probe_remote_size(url), None);
        assert_eq!(cached_remote_size(url), None);
    }

    #[test]
    fn a_fresh_size_replaces_an_old_one() {
        let url = "https://example.com/cache-test/reuploaded.safetensors";
        remember_remote_size(url, 100);
        remember_remote_size(url, 250);
        assert_eq!(cached_remote_size(url), Some(250));
        assert_eq!(probe_remote_size(url), Some(250));
    }

    #[test]
    fn a_failing_probe_backs_off_instead_of_repeating() {
        let url = "https://example.com/cache-test/keeps-failing.safetensors";
        let mut probes = 0;
        assert_eq!(
            probe_remote_size_with(url, |_| {
                probes += 1;
                None
            }),
            None
        );
        // The worker asks again every couple of seconds; none of these reach the network.
        for _ in 0..5 {
            assert_eq!(
                probe_remote_size_with(url, |_| {
                    probes += 1;
                    None
                }),
                None
            );
        }
        assert_eq!(probes, 1);
        assert!(!remote_size_due(url, false));
    }

    #[test]
    fn a_token_change_retries_only_that_providers_failed_probes() {
        let civitai = "https://civitai.com/api/download/models/46013";
        let direct = "https://example.com/cache-test/direct-46013.safetensors";
        assert_eq!(probe_remote_size_with(civitai, |_| None), None);
        assert_eq!(probe_remote_size_with(direct, |_| None), None);
        remember_remote_size("https://civitai.com/api/download/models/46014", 7);

        forget_failed_size_probes(ProviderKind::CivitAi);
        assert_eq!(probe_remote_size_with(civitai, |_| Some(42)), Some(42));
        assert_eq!(
            probe_remote_size_with(direct, |_| panic!("still waiting")),
            None
        );
        // Known sizes are kept.
        assert_eq!(
            cached_remote_size("https://civitai.com/api/download/models/46014"),
            Some(7)
        );
    }

    #[test]
    fn gated_files_are_probed_only_with_a_token() {
        assert!(size_probe_wanted(false, false));
        assert!(size_probe_wanted(false, true));
        assert!(size_probe_wanted(true, true));
        assert!(!size_probe_wanted(true, false));
    }
}
