//! Model download providers (Hugging Face, CivitAI, …).
//! Add a new provider by implementing parsing/auth here and registering in `detect`.

mod backoff;
mod civitai;
pub(crate) mod http;
mod huggingface;

use crate::recipe::RecipeArch;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

pub(crate) use backoff::Backoff;
pub use civitai::{expand_lora_url, CivitaiLoraExpand, SETTING_CIVITAI_TOKEN};
#[cfg(test)]
pub(crate) use huggingface::link_names_commit as hf_link_names_commit;
#[cfg(test)]
pub(crate) use huggingface::remember_gated as remember_hf_gated;
pub use huggingface::{
    access as hf_access, cached_gated as hf_cached_gated, commit_link as hf_commit_link,
    gated as hf_gated, gated_check_due as hf_gated_check_due,
    load_gated_cache as load_hf_gated_cache, save_gated_cache as save_hf_gated_cache, HfAccess,
    SETTING_HF_TOKEN,
};

/// What a provider said about a token when asked who owns it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenCheck {
    /// The provider accepted the token.
    Valid,
    /// The provider refused the token (401): it is wrong, expired or revoked.
    Rejected,
    /// No answer (offline, timeout, rate limit, server error, a 403 from something in
    /// front of the site), so it is not known.
    Unknown,
}

/// Read a provider's reply to a "who am I" request made with a token. Only 401 refuses it:
/// a 403 can also come from a firewall, a regional block or a bot check in front of the
/// site, and a working token must never be turned away.
fn token_check_from_status(status: reqwest::StatusCode) -> TokenCheck {
    if status.is_success() {
        TokenCheck::Valid
    } else if status == reqwest::StatusCode::UNAUTHORIZED {
        TokenCheck::Rejected
    } else {
        TokenCheck::Unknown
    }
}

/// Ask `provider` whether `token` works, before it is saved. Never fails: a check that
/// could not be made is [`TokenCheck::Unknown`]. Blocks for up to [`CHECK_TIMEOUT`], so
/// call it only off the main thread.
pub fn check_token(provider: ProviderKind, token: &str) -> TokenCheck {
    let token = token.trim();
    if token.is_empty() {
        return TokenCheck::Unknown;
    }
    let url = match provider {
        ProviderKind::HuggingFace => huggingface::WHOAMI_URL,
        ProviderKind::CivitAi => civitai::WHOAMI_URL,
    };
    let Ok(client) = http::client(http::ClientUse::Check) else {
        return TokenCheck::Unknown;
    };
    match client
        .get(url)
        .header(reqwest::header::AUTHORIZATION, format!("Bearer {token}"))
        .send()
    {
        Ok(res) => token_check_from_status(res.status()),
        Err(_) => TokenCheck::Unknown,
    }
}

/// Resolved URLs by (pasted URL, which versions of a model page fit).
type ResolveCache = HashMap<(String, VersionFit), ResolvedModelUrl>;

/// Which versions of a CivitAI model page a link may resolve to. Every other link names
/// its file, so this does not change what it resolves to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VersionFit {
    /// The newest version, whatever base model it is built for.
    Newest,
    /// A model file used by this arch (a Blueprint's checkpoint, say): only versions built
    /// for that arch.
    Model(RecipeArch),
    /// A LoRA loaded on this arch: a version built for that arch first, else one built for
    /// another arch of its LoRA family (an SDXL LoRA for Pony, see
    /// [`crate::recipe::loras_compatible`]).
    Lora(RecipeArch),
}

static RESOLVE_CACHE: OnceLock<Mutex<ResolveCache>> = OnceLock::new();

/// A model host that takes an API token: the one list of providers. Any other URL is a
/// plain file link with no provider, fetched with no credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ProviderKind {
    /// huggingface.co / hf.co.
    HuggingFace,
    /// civitai.com / civitai.red.
    CivitAi,
}

impl ProviderKind {
    /// Every provider, in the order Settings lists them.
    pub const ALL: [Self; 2] = [Self::HuggingFace, Self::CivitAi];

    /// Name of the provider's token in the OS credential store, and of the plaintext
    /// setting older versions kept it in.
    pub fn token_setting(self) -> &'static str {
        match self {
            Self::HuggingFace => SETTING_HF_TOKEN,
            Self::CivitAi => SETTING_CIVITAI_TOKEN,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedModelUrl {
    /// The host that takes a token, or `None` for a plain file link.
    pub provider: Option<ProviderKind>,
    /// Original URL the user pasted / stored in the manifest.
    pub source_url: String,
    /// URL to pass to the HTTP downloader.
    pub download_url: String,
    /// Suggested filename when the provider can resolve one.
    pub filename: Option<String>,
    /// True if downloads need a stored API token for this provider.
    pub requires_auth: bool,
}

/// True when `url`'s host is one of `domains` or a subdomain of one (`cdn.civitai.com` for
/// `civitai.com`). Only the parsed host counts, never text elsewhere in the URL, so
/// `https://civitai.com.evil.example/` and `https://evil.example/?x=civitai.com` are not on
/// `civitai.com`. `domains` are lowercase; the parser lowercases the host.
fn host_on(url: &url::Url, domains: &[&str]) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    domains.iter().any(|domain| {
        host == *domain
            || host
                .strip_suffix(domain)
                .is_some_and(|rest| rest.ends_with('.'))
    })
}

/// The provider whose URL this is, or `None` for any other link.
pub fn detect(url: &str) -> Option<ProviderKind> {
    let url = url.trim();
    if huggingface::is_url(url) {
        Some(ProviderKind::HuggingFace)
    } else if civitai::is_url(url) {
        Some(ProviderKind::CivitAi)
    } else {
        None
    }
}

/// Resolve a user-facing model URL (page or direct) into a downloadable URL + filename.
pub fn resolve(url: &str) -> Result<ResolvedModelUrl, String> {
    resolve_for_arch(url, None)
}

/// [`resolve`] for a model used by `arch`: a CivitAI model page then resolves to its newest
/// version built for that arch, never to a file for another base model.
///
/// # Errors
/// The URL is empty, or the provider could not resolve it (CivitAI API errors are passed
/// through with their HTTP status).
pub fn resolve_for_arch(url: &str, arch: Option<RecipeArch>) -> Result<ResolvedModelUrl, String> {
    resolve_fitting(url, arch.map_or(VersionFit::Newest, VersionFit::Model))
}

/// [`resolve`] for a LoRA loaded on `arch`: a CivitAI model page resolves to its newest
/// version built for that arch, else to its newest one for another arch of the same LoRA
/// family, so a Pony LoRA can pin to a page that only lists SDXL versions.
///
/// # Errors
/// As [`resolve_for_arch`].
pub fn resolve_lora_for_arch(
    url: &str,
    arch: Option<RecipeArch>,
) -> Result<ResolvedModelUrl, String> {
    resolve_fitting(url, arch.map_or(VersionFit::Newest, VersionFit::Lora))
}

/// [`resolve`], with a CivitAI model page resolved to its newest version that `fit` allows.
fn resolve_fitting(url: &str, fit: VersionFit) -> Result<ResolvedModelUrl, String> {
    let source_url = url.trim().to_string();
    if source_url.is_empty() {
        return Err("empty model url".into());
    }
    let key = (source_url.clone(), fit);
    if let Some(cached) = resolve_cache()
        .lock()
        .ok()
        .and_then(|c| c.get(&key).cloned())
    {
        return Ok(cached);
    }
    let resolved = match detect(&source_url) {
        // Local apart from the gated check, which has its own cache (and must be retried
        // when it failed, so its answer is not frozen here).
        Some(ProviderKind::HuggingFace) => return huggingface::resolve(&source_url),
        Some(ProviderKind::CivitAi) => civitai::resolve(&source_url, fit)?,
        None => ResolvedModelUrl {
            provider: None,
            download_url: source_url.clone(),
            filename: filename_from_url_path(&source_url),
            source_url: source_url.clone(),
            requires_auth: false,
        },
    };
    if let Ok(mut cache) = resolve_cache().lock() {
        cache.insert(key, resolved.clone());
    }
    Ok(resolved)
}

fn resolve_cache() -> &'static Mutex<ResolveCache> {
    RESOLVE_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// True for a link whose file depends on what is newest on the site when it is resolved
/// (a CivitAI model page without a version). Store the resolved download URL instead.
pub fn needs_version_pin(url: &str) -> bool {
    detect(url) == Some(ProviderKind::CivitAi) && civitai::needs_version_pin(url)
}

/// Whose credentials may be sent to `url`: a provider's own hosts, and only over https.
/// `None` for every other URL, so a token never reaches a lookalike host or travels in
/// plain text.
pub(crate) fn credential_provider(url: &str) -> Option<ProviderKind> {
    let parsed = url::Url::parse(url.trim()).ok()?;
    if parsed.scheme() != "https" {
        return None;
    }
    detect(url)
}

/// `Authorization` header value for `url`, when it is a provider URL with a token available.
pub fn auth_header_for(url: &str) -> Option<String> {
    match credential_provider(url)? {
        ProviderKind::HuggingFace => huggingface::auth_header(),
        ProviderKind::CivitAi => civitai::auth_header(),
    }
}

/// `token` query value to add to a request for `url` (CivitAI only: its CDN redirects
/// drop the `Authorization` header). It is added to the outgoing request, never to a URL
/// string that could end up in a message, event or file.
pub(crate) fn query_token_for(url: &str) -> Option<String> {
    match credential_provider(url)? {
        ProviderKind::CivitAi => civitai::raw_token(),
        _ => None,
    }
}

/// Name of the environment variable currently supplying `provider`'s token, if any.
/// Downloads fall back to it whenever no token is saved, so clearing the saved token
/// does not stop it.
pub fn env_token_var(provider: ProviderKind) -> Option<&'static str> {
    match provider {
        ProviderKind::HuggingFace => huggingface::env_token().map(|(name, _)| name),
        ProviderKind::CivitAi => civitai::env_token().map(|(name, _)| name),
    }
}

/// The one CivitAI key tests store. The stored key is process-wide, so every test that
/// sets it uses this same value.
#[cfg(test)]
pub(crate) const TEST_CIVITAI_KEY: &str = "civitai-test-key-0123456789abcdef";

/// Query parameter (with its `=`) that carries a provider secret in a URL.
const SECRET_PARAM: &str = "token=";

/// Remove secret query parameters (CivitAI `token=`) from every URL inside `text`.
///
/// Use this wherever a message that may hold a request URL leaves the download code:
/// HTTP error formatting, and the errors the download worker stores or emits. All other
/// text is left as it was.
pub fn redact(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    // Set after dropping the first parameter of a query, so the next `&` becomes `?`.
    let mut dropped_first_param = false;
    while let Some(ch) = text[i..].chars().next() {
        let b = bytes[i];
        if matches!(b, b'?' | b'&') && is_secret_param(&bytes[i + 1..]) {
            let value_start = i + 1 + SECRET_PARAM.len();
            i = text[value_start..]
                .find(ends_query_value)
                .map_or(text.len(), |n| value_start + n);
            dropped_first_param |= b == b'?';
            continue;
        }
        if b == b'&' && dropped_first_param {
            out.push('?');
        } else {
            out.push(ch);
        }
        dropped_first_param = false;
        i += ch.len_utf8();
    }
    out
}

fn is_secret_param(rest: &[u8]) -> bool {
    rest.get(..SECRET_PARAM.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(SECRET_PARAM.as_bytes()))
}

/// Where a query value stops: the next parameter, the fragment, or the end of a URL
/// quoted inside other text (whitespace, quotes, brackets).
fn ends_query_value(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '&' | '#' | '(' | ')' | '"' | '\'' | '<' | '>' | '[' | ']'
        )
}

/// The shared URL cleaner for anything stored or downloaded: strips secrets (CivitAI
/// `?token=`) and turns a Hugging Face file page (`/blob/`) into its file link
/// (`/resolve/`), so a link copied from the site downloads the file, not an HTML page.
pub fn sanitize_url_for_storage(url: &str) -> String {
    match detect(url) {
        Some(ProviderKind::CivitAi) => civitai::strip_token(url),
        Some(ProviderKind::HuggingFace) => huggingface::file_link(url),
        None => url.trim().to_string(),
    }
}

/// Drop the cached resolves of `provider`'s URLs, keeping every other provider's.
fn forget_resolved(provider: ProviderKind) {
    if let Ok(mut cache) = resolve_cache().lock() {
        cache.retain(|_, resolved| resolved.provider != Some(provider));
    }
}

/// Keep `token` (trimmed; blank means none) in `slot`. True when that changed it.
fn store_token(slot: &Mutex<Option<String>>, token: Option<String>) -> bool {
    let cleaned = token
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty());
    let Ok(mut guard) = slot.lock() else {
        return false;
    };
    if *guard == cleaned {
        return false;
    }
    *guard = cleaned;
    true
}

/// Keep `provider`'s token in memory for this session. Only a real change drops that
/// provider's cached resolves: tokens are synced before every download, and clearing the
/// whole cache each time made every CivitAI file resolve again and again.
pub fn set_stored_token(provider: ProviderKind, token: Option<String>) {
    let changed = match provider {
        ProviderKind::HuggingFace => huggingface::set_stored_token(token),
        ProviderKind::CivitAi => civitai::set_stored_token(token),
    };
    if changed {
        forget_resolved(provider);
    }
}

pub fn http_status_hint(status: reqwest::StatusCode, url: &str) -> Option<String> {
    let code = status.as_u16();
    if code != 401 && code != 403 {
        return None;
    }
    match detect(url)? {
        ProviderKind::HuggingFace => Some(format!(
            "download failed: HTTP {code} - gated Hugging Face model. \
Accept the license on the model page, then add your Hugging Face token in Settings and retry."
        )),
        ProviderKind::CivitAi => Some(format!(
            "download failed: HTTP {code} - CivitAI API key required or invalid. \
Create an API key at civitai.com/user/account (API Keys section), add it in Settings, and retry."
        )),
    }
}

fn filename_from_url_path(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let segment = parsed.path_segments()?.next_back()?;
    let name = urlencoding_decode(segment);
    if name.is_empty() || !name.contains('.') {
        return None;
    }
    Some(name)
}

fn urlencoding_decode(s: &str) -> String {
    percent_encoding_decode(s).unwrap_or_else(|| s.to_string())
}

/// Decode `%XX` escapes in a URL path segment. `+` stays a literal plus: only
/// form-encoded query strings use it for a space, never paths.
fn percent_encoding_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let h = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let b = u8::from_str_radix(h, 16).ok()?;
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_checks_read_refusals_as_rejected_and_failures_as_unknown() {
        use reqwest::StatusCode;
        let cases = [
            (StatusCode::OK, TokenCheck::Valid),
            (StatusCode::UNAUTHORIZED, TokenCheck::Rejected),
            (StatusCode::FORBIDDEN, TokenCheck::Unknown),
            (StatusCode::NOT_FOUND, TokenCheck::Unknown),
            (StatusCode::TOO_MANY_REQUESTS, TokenCheck::Unknown),
            (StatusCode::INTERNAL_SERVER_ERROR, TokenCheck::Unknown),
        ];
        for (status, want) in cases {
            assert_eq!(token_check_from_status(status), want, "{status}");
        }
    }

    #[test]
    fn blank_tokens_are_never_sent_anywhere() {
        // Returns before any request is built.
        for provider in ProviderKind::ALL {
            assert_eq!(check_token(provider, "  "), TokenCheck::Unknown);
        }
    }

    #[test]
    fn plain_file_links_belong_to_no_provider() {
        let plain = "https://example.com/files/m.safetensors";
        assert_eq!(detect(plain), None);
        assert_eq!(resolve(plain).unwrap().provider, None);
        assert_eq!(
            http_status_hint(reqwest::StatusCode::FORBIDDEN, plain),
            None
        );
        assert_eq!(
            detect(" https://huggingface.co/org/repo/resolve/main/m.safetensors"),
            Some(ProviderKind::HuggingFace)
        );
        assert_eq!(
            detect("https://civitai.com/api/download/models/1"),
            Some(ProviderKind::CivitAi)
        );
    }

    #[test]
    fn each_provider_keeps_its_token_under_its_own_name() {
        assert_eq!(
            ProviderKind::HuggingFace.token_setting(),
            "huggingface_token"
        );
        assert_eq!(ProviderKind::CivitAi.token_setting(), "civitai_api_key");
    }

    #[test]
    fn redact_strips_token_wherever_it_sits_in_the_query() {
        let cases = [
            (
                "https://civitai.com/api/download/models/1?token=abc",
                "https://civitai.com/api/download/models/1",
            ),
            (
                "https://civitai.com/api/download/models/1?token=abc&type=Model",
                "https://civitai.com/api/download/models/1?type=Model",
            ),
            (
                "https://civitai.com/api/download/models/1?type=Model&token=abc",
                "https://civitai.com/api/download/models/1?type=Model",
            ),
            (
                "https://civitai.com/x?type=Model&token=abc&format=SafeTensor",
                "https://civitai.com/x?type=Model&format=SafeTensor",
            ),
            (
                "https://civitai.com/x?token=a&TOKEN=b&format=SafeTensor",
                "https://civitai.com/x?format=SafeTensor",
            ),
            (
                "https://civitai.com/x?token=abc#top",
                "https://civitai.com/x#top",
            ),
            // Not a query parameter, so not a secret.
            ("my_token=abc and ?mytoken=1", "my_token=abc and ?mytoken=1"),
            ("no urls here", "no urls here"),
            ("", ""),
        ];
        for (input, want) in cases {
            assert_eq!(redact(input), want, "redact({input:?})");
        }
    }

    #[test]
    fn redact_cleans_urls_inside_error_messages() {
        let reqwest_style = "error sending request for url \
(https://civitai.com/api/download/models/9?token=s3cret): connection refused";
        assert_eq!(
            redact(reqwest_style),
            "error sending request for url \
(https://civitai.com/api/download/models/9): connection refused"
        );
        let two = "first https://a.example/?token=1 then \"https://b.example/?x=1&token=2\" — ok";
        assert_eq!(
            redact(two),
            "first https://a.example/ then \"https://b.example/?x=1\" — ok"
        );
        // Running it again changes nothing.
        assert_eq!(redact(&redact(two)), redact(two));
    }

    #[test]
    fn credentials_only_go_to_provider_hosts_over_https() {
        use ProviderKind::{CivitAi, HuggingFace};
        let cases: &[(&str, Option<ProviderKind>)] = &[
            (
                "https://huggingface.co/org/repo/resolve/main/model.safetensors",
                Some(HuggingFace),
            ),
            (
                "https://hf.co/org/repo/resolve/main/model.safetensors",
                Some(HuggingFace),
            ),
            (
                "https://cdn-lfs.huggingface.co/repos/ab/cd/file",
                Some(HuggingFace),
            ),
            (
                "https://cas-bridge.xethub.hf.co/xet-bridge/file",
                Some(HuggingFace),
            ),
            ("HTTPS://HuggingFace.CO/org/repo", Some(HuggingFace)),
            ("  https://huggingface.co:443/org/repo  ", Some(HuggingFace)),
            ("http://huggingface.co/org/repo", None),
            ("ftp://huggingface.co/org/repo", None),
            ("huggingface.co/org/repo", None),
            ("https://evil.example/x?src=huggingface.co", None),
            (
                "https://evil.example/huggingface.co/model.safetensors",
                None,
            ),
            ("https://evil.example/#hf.co", None),
            ("https://huggingface.co.evil.example/org/repo", None),
            ("https://hf.co.evil.example/org/repo", None),
            ("https://evilhuggingface.co/org/repo", None),
            ("https://notahf.co/org/repo", None),
            ("https://hf.com/org/repo", None),
            ("https://myhf.com/org/repo", None),
            ("https://huggingface.co@evil.example/org/repo", None),
            ("https://user:pass@evil.example/huggingface.co", None),
            ("https://civitai.com/api/download/models/1", Some(CivitAi)),
            ("https://civitai.red/api/download/models/1", Some(CivitAi)),
            ("https://image.civitai.com/x/file.png", Some(CivitAi)),
            ("HTTPS://CivitAI.COM/api/download/models/1", Some(CivitAi)),
            ("http://civitai.com/api/download/models/1", None),
            (
                "https://civitai.com.evil.example/api/download/models/1",
                None,
            ),
            ("https://civitai.red.evil.example/models/1", None),
            ("https://evil.example/?civitai.com", None),
            (
                "https://evil.example/civitai.com/api/download/models/1",
                None,
            ),
            ("https://notcivitai.com/models/1", None),
            ("https://civitai.com@evil.example/models/1", None),
            ("civitai.com/api/download/models/1", None),
            ("https://example.com/model.safetensors", None),
            ("", None),
        ];
        for (url, want) in cases {
            assert_eq!(
                credential_provider(url),
                *want,
                "credential_provider({url:?})"
            );
        }
    }

    #[test]
    fn providers_are_told_apart_by_their_parsed_host_only() {
        use ProviderKind::{CivitAi, HuggingFace};
        let cases: &[(&str, Option<ProviderKind>)] = &[
            ("https://civitai.com/models/1", Some(CivitAi)),
            ("https://civitai.red/models/1", Some(CivitAi)),
            ("https://www.civitai.com/models/1", Some(CivitAi)),
            ("https://image.civitai.red/x.png", Some(CivitAi)),
            ("https://huggingface.co/org/repo", Some(HuggingFace)),
            ("https://hf.co/org/repo", Some(HuggingFace)),
            ("https://cdn-lfs.huggingface.co/x", Some(HuggingFace)),
            // Look-alikes: the name is in the URL but not the host.
            ("https://civitai.com.evil.example/file", None),
            ("https://evil.example/?x=civitai.com", None),
            ("https://evil.example/civitai.red/models/1", None),
            ("https://notcivitai.com/models/1", None),
            ("https://civitai.community/models/1", None),
            ("https://huggingface.co.evil.example/org/repo", None),
            ("https://evil.example/?x=huggingface.co", None),
            ("https://nothuggingface.co/org/repo", None),
            ("https://hf.co.evil.example/org/repo", None),
            ("https://evil.example/#hf.co", None),
            ("https://nothf.co/org/repo", None),
            // Not a URL at all, even with the name in it.
            ("civitai.com/models/1", None),
            ("not a url civitai.com", None),
            ("https://", None),
            ("", None),
        ];
        for (url, want) in cases {
            assert_eq!(detect(url), *want, "detect({url:?})");
        }
    }

    #[test]
    fn stored_urls_never_keep_the_civitai_token() {
        assert_eq!(
            sanitize_url_for_storage(
                " https://civitai.com/api/download/models/1?token=s3cret&type=Model "
            ),
            "https://civitai.com/api/download/models/1?type=Model"
        );
        assert_eq!(
            sanitize_url_for_storage("https://civitai.red/api/download/models/1?token=s3cret"),
            "https://civitai.red/api/download/models/1"
        );
        // Other hosts are only trimmed.
        assert_eq!(
            sanitize_url_for_storage(" https://example.com/m.safetensors?x=1 "),
            "https://example.com/m.safetensors?x=1"
        );
        assert_eq!(
            sanitize_url_for_storage("https://example.com/org/repo/blob/main/m.safetensors"),
            "https://example.com/org/repo/blob/main/m.safetensors"
        );
    }

    #[test]
    fn stored_hugging_face_links_point_at_the_file_not_its_page() {
        assert_eq!(
            sanitize_url_for_storage(
                " https://huggingface.co/org/repo/blob/main/split/model.safetensors "
            ),
            "https://huggingface.co/org/repo/resolve/main/split/model.safetensors"
        );
        assert!(!needs_version_pin(
            "https://huggingface.co/org/repo/blob/main/model.safetensors"
        ));
        assert!(needs_version_pin("https://civitai.com/models/1/x"));
        assert!(!needs_version_pin(
            "https://civitai.com/api/download/models/2"
        ));
    }

    #[test]
    fn filename_keeps_plus_in_path() {
        assert_eq!(
            filename_from_url_path("https://example.com/files/model+v2.safetensors").as_deref(),
            Some("model+v2.safetensors")
        );
    }

    #[test]
    fn filename_decodes_percent_escapes() {
        assert_eq!(
            filename_from_url_path("https://example.com/files/my%20model%2Bv2.safetensors")
                .as_deref(),
            Some("my model+v2.safetensors")
        );
    }

    #[test]
    fn storing_the_same_token_again_is_not_a_change() {
        let slot = Mutex::new(None);
        assert!(!store_token(&slot, None));
        assert!(!store_token(&slot, Some("   ".into())));
        assert!(store_token(&slot, Some(" key-1 ".into())));
        assert_eq!(slot.lock().unwrap().as_deref(), Some("key-1"));
        assert!(!store_token(&slot, Some("key-1".into())));
        assert!(store_token(&slot, Some("key-2".into())));
        assert!(store_token(&slot, None));
    }

    fn cache_resolved(source: &str, provider: Option<ProviderKind>) {
        let resolved = ResolvedModelUrl {
            provider,
            source_url: source.into(),
            download_url: source.into(),
            filename: None,
            requires_auth: false,
        };
        resolve_cache()
            .lock()
            .unwrap()
            .insert((source.into(), VersionFit::Newest), resolved);
    }

    fn is_cached(source: &str) -> bool {
        resolve_cache()
            .lock()
            .unwrap()
            .contains_key(&(source.to_string(), VersionFit::Newest))
    }

    #[test]
    fn a_token_sync_keeps_resolves_unless_that_providers_token_changed() {
        let civitai = "https://civitai.com/api/download/models/46001";
        let direct = "https://example.com/token-sync/model.safetensors";
        // Every test stores this same key, so this sync changes nothing.
        set_stored_token(ProviderKind::CivitAi, Some(TEST_CIVITAI_KEY.into()));
        cache_resolved(civitai, Some(ProviderKind::CivitAi));
        cache_resolved(direct, None);

        set_stored_token(ProviderKind::CivitAi, Some(TEST_CIVITAI_KEY.into()));
        assert!(
            is_cached(civitai),
            "an unchanged key keeps CivitAI resolves"
        );

        // A changed Hugging Face token drops only Hugging Face resolves.
        forget_resolved(ProviderKind::HuggingFace);
        assert!(is_cached(civitai));
        assert!(is_cached(direct));

        forget_resolved(ProviderKind::CivitAi);
        assert!(!is_cached(civitai));
        assert!(is_cached(direct), "direct links never depend on a token");
    }
}
