use super::{ProviderKind, ResolvedModelUrl};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const SETTING_HF_TOKEN: &str = "huggingface_token";

static STORED_TOKEN: Mutex<Option<String>> = Mutex::new(None);
static GATED_CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();

/// Hosts (and their subdomains) that may receive the Hugging Face token.
const HOSTS: [&str; 2] = ["huggingface.co", "hf.co"];

/// Environment variables read for a token when none is saved, in priority order.
const ENV_VARS: [&str; 2] = ["HF_TOKEN", "HUGGING_FACE_HUB_TOKEN"];

/// True for https URLs whose parsed host is `huggingface.co` / `hf.co` or a subdomain.
/// Matching the host (not the text) keeps the token away from lookalike URLs such as
/// `https://evil.example/?src=huggingface.co`.
pub fn is_url(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    HOSTS
        .iter()
        .any(|h| host == *h || host.strip_suffix(h).is_some_and(|p| p.ends_with('.')))
}

/// The first set token environment variable and its value.
pub fn env_token() -> Option<(&'static str, String)> {
    ENV_VARS.iter().find_map(|&name| {
        let token = std::env::var(name).ok()?;
        let token = token.trim();
        (!token.is_empty()).then(|| (name, token.to_string()))
    })
}

pub fn set_stored_token(token: Option<String>) {
    let cleaned = token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    if let Ok(mut guard) = STORED_TOKEN.lock() {
        *guard = cleaned;
    }
}

pub fn auth_header() -> Option<String> {
    if let Ok(guard) = STORED_TOKEN.lock() {
        if let Some(ref token) = *guard {
            return Some(format!("Bearer {token}"));
        }
    }
    env_token().map(|(_, token)| format!("Bearer {token}"))
}

/// HF resolve URLs are already direct file links; a `/blob/` file page becomes its
/// `/resolve/` link (see [`file_link`]).
pub fn resolve(url: &str) -> Result<ResolvedModelUrl, String> {
    let download_url = file_link(url);
    Ok(ResolvedModelUrl {
        provider: ProviderKind::HuggingFace,
        source_url: url.to_string(),
        filename: super::filename_from_url_path(&download_url),
        requires_auth: url_is_gated(&download_url),
        download_url,
    })
}

/// The file link for a Hugging Face URL: `…/<repo>/blob/<rev>/<path>` (the page people
/// copy from the site, which serves HTML) becomes `…/<repo>/resolve/<rev>/<path>` (the
/// file itself). Every other URL comes back trimmed and otherwise unchanged.
pub fn file_link(url: &str) -> String {
    let url = url.trim();
    let Ok(mut parsed) = url::Url::parse(url) else {
        return url.to_string();
    };
    if !is_url(url) {
        return url.to_string();
    }
    let segments: Vec<String> = match parsed.path_segments() {
        Some(s) => s.map(str::to_string).collect(),
        None => return url.to_string(),
    };
    // `<org>/<repo>/blob/…`, or `datasets|spaces/<org>/<repo>/blob/…`.
    let at = if matches!(
        segments.first().map(String::as_str),
        Some("datasets" | "spaces")
    ) {
        3
    } else {
        2
    };
    // A blob link names a revision and a file after `blob`.
    if segments.len() < at + 3 || segments[at] != "blob" {
        return url.to_string();
    }
    let rewritten: Vec<&str> = segments
        .iter()
        .enumerate()
        .map(|(i, s)| if i == at { "resolve" } else { s.as_str() })
        .collect();
    match parsed.path_segments_mut() {
        Ok(mut path) => {
            path.clear().extend(rewritten);
        }
        Err(()) => return url.to_string(),
    }
    parsed.to_string()
}

fn gated_cache() -> &'static Mutex<HashMap<String, bool>> {
    GATED_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Whether a Hugging Face URL is gated. Probes with an anonymous HEAD (up to 30 s) the first
/// time, so call it only off the main thread; [`cached_gated`] never touches the network.
pub fn url_is_gated(url: &str) -> bool {
    let url = url.trim();
    if url.is_empty() || !is_url(url) {
        return false;
    }
    if let Some(known) = cached_gated(url) {
        return known;
    }
    let gated = probe_gated_uncached(url);
    if let Ok(mut guard) = gated_cache().lock() {
        guard.insert(url.to_string(), gated);
    }
    gated
}

/// The gated flag an earlier probe found for `url`, or `None` when it was never probed.
/// Never touches the network.
pub fn cached_gated(url: &str) -> Option<bool> {
    let url = url.trim();
    if url.is_empty() || !is_url(url) {
        return Some(false);
    }
    gated_cache().lock().ok()?.get(url).copied()
}

fn probe_gated_uncached(url: &str) -> bool {
    let Ok(client) = reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .user_agent(
            "OpenGenStudio/0.1 (local; +https://github.com/Jamie-Fairweather/open-gen-studio)",
        )
        .timeout(Duration::from_secs(30))
        .build()
    else {
        return false;
    };
    let Ok(res) = client.head(url).send() else {
        return false;
    };
    if res.status().as_u16() == 401 {
        return true;
    }
    if let Some(code) = res
        .headers()
        .get("x-error-code")
        .and_then(|v| v.to_str().ok())
    {
        if code.eq_ignore_ascii_case("GatedRepo") {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_gated_reads_the_cache_and_never_probes() {
        let url = "https://huggingface.co/never-probed/repo/resolve/main/model.safetensors";
        assert_eq!(cached_gated(url), None);
        // A probe would have stored its answer; the cache must still be empty.
        assert!(!gated_cache().lock().unwrap().contains_key(url));

        let known = "https://huggingface.co/known/repo/resolve/main/model.safetensors";
        gated_cache().lock().unwrap().insert(known.into(), true);
        assert_eq!(cached_gated(known), Some(true));
        assert!(
            url_is_gated(known),
            "a cached answer is reused without a probe"
        );
    }

    #[test]
    fn blob_pages_become_file_links() {
        let cases = [
            (
                "https://huggingface.co/org/repo/blob/main/model.safetensors",
                "https://huggingface.co/org/repo/resolve/main/model.safetensors",
            ),
            (
                " https://huggingface.co/org/repo/blob/main/split_files/vae/ae.safetensors?download=true ",
                "https://huggingface.co/org/repo/resolve/main/split_files/vae/ae.safetensors?download=true",
            ),
            (
                "https://hf.co/org/repo/blob/abc123/model.safetensors",
                "https://hf.co/org/repo/resolve/abc123/model.safetensors",
            ),
            (
                "https://huggingface.co/datasets/org/repo/blob/main/data.safetensors",
                "https://huggingface.co/datasets/org/repo/resolve/main/data.safetensors",
            ),
            // Already a file link, or not a blob link: unchanged.
            (
                "https://huggingface.co/org/repo/resolve/main/model.safetensors",
                "https://huggingface.co/org/repo/resolve/main/model.safetensors",
            ),
            (
                "https://huggingface.co/org/blob/resolve/main/model.safetensors",
                "https://huggingface.co/org/blob/resolve/main/model.safetensors",
            ),
            (
                "https://huggingface.co/org/repo/blob/main",
                "https://huggingface.co/org/repo/blob/main",
            ),
            (
                "https://huggingface.co/org/repo/resolve/main/blob/model.safetensors",
                "https://huggingface.co/org/repo/resolve/main/blob/model.safetensors",
            ),
            // Not Hugging Face.
            (
                "https://example.com/org/repo/blob/main/model.safetensors",
                "https://example.com/org/repo/blob/main/model.safetensors",
            ),
        ];
        for (input, want) in cases {
            assert_eq!(file_link(input), want, "file_link({input:?})");
        }
    }

    #[test]
    fn non_hugging_face_urls_are_never_gated() {
        assert_eq!(cached_gated("https://civitai.com/models/1"), Some(false));
        assert_eq!(cached_gated(""), Some(false));
    }
}
