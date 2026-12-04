use super::backoff::Backoff;
use super::{ProviderKind, ResolvedModelUrl};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

pub const SETTING_HF_TOKEN: &str = "huggingface_token";

/// Answers with the token's account when the token works, and 401 when it does not.
pub(super) const WHOAMI_URL: &str = "https://huggingface.co/api/whoami-v2";

static STORED_TOKEN: Mutex<Option<String>> = Mutex::new(None);
/// Answers of the gated check by URL. Saved to disk ([`save_gated_cache`]) so the catalog
/// does not check every URL again at each start.
static GATED_CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
/// URLs whose gated check failed, waiting before the next try.
static GATED_BACKOFF: Backoff = Backoff::new();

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

/// Keep `token` in memory for this session. True when that changed the stored token.
pub fn set_stored_token(token: Option<String>) -> bool {
    super::store_token(&STORED_TOKEN, token)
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
/// `/resolve/` link (see [`file_link`]). Only the gated check can touch the network, and it
/// has its own cache, so these results are not kept in the resolve cache. An unknown gated
/// answer reads as not needing a token.
pub fn resolve(url: &str) -> Result<ResolvedModelUrl, String> {
    let download_url = file_link(url);
    Ok(ResolvedModelUrl {
        provider: Some(ProviderKind::HuggingFace),
        source_url: url.to_string(),
        filename: super::filename_from_url_path(&download_url),
        requires_auth: gated(&download_url).unwrap_or(false),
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
    let at = repo_len(&segments);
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

/// True when `url` is a Hugging Face file link (`…/<repo>/resolve/<rev>/<path>`) whose
/// revision is a full commit id, so it always serves the same bytes. A branch link
/// (`resolve/main`) serves whatever was uploaded last. Official downloads must name a
/// commit (`bun scripts/pin-hashes.mjs` pins them).
#[cfg(test)]
pub(crate) fn link_names_commit(url: &str) -> bool {
    file_link_parts(url).is_some_and(|parts| is_commit_id(parts.revision()))
}

/// How many path segments name the repo: `<org>/<repo>`, or `datasets|spaces/<org>/<repo>`.
fn repo_len<S: AsRef<str>>(segments: &[S]) -> usize {
    if matches!(
        segments.first().map(AsRef::as_ref),
        Some("datasets" | "spaces")
    ) {
        3
    } else {
        2
    }
}

/// A full commit id as Hugging Face writes it: 40 lowercase hex digits.
fn is_commit_id(revision: &str) -> bool {
    revision.len() == 40
        && revision
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A Hugging Face file link (`…/<repo>/resolve/<rev>/<path>`) taken apart.
struct FileLinkParts {
    parsed: url::Url,
    /// The path segments, still percent-encoded as in the link.
    segments: Vec<String>,
    /// Index of the revision in `segments`.
    rev_at: usize,
}

impl FileLinkParts {
    fn revision(&self) -> &str {
        &self.segments[self.rev_at]
    }

    /// The repo as the Hub API names it: `models/<org>/<repo>`, `datasets/…` or `spaces/…`.
    fn api_repo(&self) -> String {
        let repo = self.segments[..self.rev_at - 1].join("/");
        if self.rev_at - 1 == 2 {
            format!("models/{repo}")
        } else {
            repo
        }
    }
}

/// `url` taken apart when it is a Hugging Face file link with a revision and a file path.
fn file_link_parts(url: &str) -> Option<FileLinkParts> {
    let url = url.trim();
    if !is_url(url) {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    let segments: Vec<String> = parsed.path_segments()?.map(str::to_string).collect();
    let at = repo_len(&segments);
    let is_file_link = segments.len() >= at + 3
        && segments[at] == "resolve"
        && segments[at + 1..].iter().all(|s| !s.is_empty());
    is_file_link.then_some(FileLinkParts {
        parsed,
        segments,
        rev_at: at + 1,
    })
}

/// A Hugging Face file link moved from a branch or tag (`resolve/main/…`) to the commit that
/// revision points at now, so it keeps serving the same file, the way Official links are
/// pinned (`bun scripts/pin-hashes.mjs`). A `/blob/` page counts as its file link.
/// `Ok(None)` for a link that already names a commit, and for any other URL, with no
/// network call.
///
/// # Errors
/// Hugging Face could not be asked (offline, no access, no such repo or revision), or did
/// not answer with a commit.
pub fn commit_link(url: &str) -> Result<Option<String>, String> {
    commit_link_with(url, fetch_commit)
}

/// [`commit_link`] with the lookup `commit_of(api_repo, revision)` passed in, so tests can
/// stand in for Hugging Face.
fn commit_link_with(
    url: &str,
    commit_of: impl FnOnce(&str, &str) -> Result<String, String>,
) -> Result<Option<String>, String> {
    let Some(mut parts) = file_link_parts(&file_link(url)) else {
        return Ok(None);
    };
    if is_commit_id(parts.revision()) {
        return Ok(None);
    }
    let commit = commit_of(&parts.api_repo(), parts.revision())?;
    let commit = commit.trim();
    if !is_commit_id(commit) {
        return Err(format!(
            "Hugging Face did not name a commit for {} (got '{commit}')",
            parts.revision()
        ));
    }
    let rev_at = parts.rev_at;
    parts.segments[rev_at] = commit.to_string();
    // `set_path` keeps the segments' percent escapes as they are.
    let path = format!("/{}", parts.segments.join("/"));
    parts.parsed.set_path(&path);
    Ok(Some(parts.parsed.to_string()))
}

/// The commit `revision` of `api_repo` points at now, from the Hub API (with the token, so
/// a private or gated repo answers too).
fn fetch_commit(api_repo: &str, revision: &str) -> Result<String, String> {
    #[derive(Deserialize)]
    struct RevisionInfo {
        sha: Option<String>,
    }
    let client = super::http::client(super::http::ClientUse::Api)?;
    let url = format!("https://huggingface.co/api/{api_repo}/revision/{revision}");
    let mut req = client.get(&url);
    if let Some(auth) = auth_header() {
        req = req.header(reqwest::header::AUTHORIZATION, auth);
    }
    let res = req
        .send()
        .map_err(|e| format!("could not reach Hugging Face: {e}"))?;
    if !res.status().is_success() {
        return Err(format!(
            "Hugging Face API error HTTP {} for {api_repo} at {revision}",
            res.status()
        ));
    }
    let info: RevisionInfo = res.json().map_err(|e| e.to_string())?;
    info.sha
        .ok_or_else(|| format!("Hugging Face named no commit for {api_repo} at {revision}"))
}

fn gated_cache() -> &'static Mutex<HashMap<String, bool>> {
    GATED_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Whether a Hugging Face URL is gated: `Some` once a check answered, `None` while it is
/// unknown (the check failed, or a failed one is still waiting to be retried). Checks with
/// an anonymous HEAD (up to 30 s) the first time, so call it only off the main thread;
/// [`cached_gated`] never touches the network. Other URLs are never gated.
pub fn gated(url: &str) -> Option<bool> {
    gated_with(url, probe_gated_uncached)
}

/// [`gated`] with the network check passed in, so tests can stand in for it.
fn gated_with(url: &str, probe: impl FnOnce(&str) -> Option<bool>) -> Option<bool> {
    let url = url.trim();
    if !is_url(url) {
        return Some(false);
    }
    if let Some(known) = cached_gated(url) {
        return Some(known);
    }
    if !GATED_BACKOFF.may_try(url) {
        return None;
    }
    let Some(gated) = probe(url) else {
        // Unknown, not "not gated": starting offline must not hide the token prompt for
        // the rest of the session. It is checked again after a wait.
        GATED_BACKOFF.failed(url);
        return None;
    };
    GATED_BACKOFF.succeeded(url);
    if let Ok(mut guard) = gated_cache().lock() {
        guard.insert(url.to_string(), gated);
    }
    Some(gated)
}

/// The gated flag an earlier check found for `url`, or `None` when it is not known yet.
/// Never touches the network.
pub fn cached_gated(url: &str) -> Option<bool> {
    let url = url.trim();
    if url.is_empty() || !is_url(url) {
        return Some(false);
    }
    gated_cache().lock().ok()?.get(url).copied()
}

/// Store a gated answer as a check would, for tests elsewhere in the crate.
#[cfg(test)]
pub(crate) fn remember_gated(url: &str, gated: bool) {
    gated_cache()
        .lock()
        .unwrap()
        .insert(url.trim().to_string(), gated);
}

/// True when [`gated`] would go to the network for `url` now: a Hugging Face URL whose
/// answer is not known and that is not waiting after a failed check.
pub fn gated_check_due(url: &str) -> bool {
    is_url(url) && cached_gated(url).is_none() && GATED_BACKOFF.may_try(url.trim())
}

/// Add the answers saved at `path` (by [`save_gated_cache`]) to the cache, so a restart
/// does not check every catalog URL again. A missing or unreadable file adds nothing.
pub fn load_gated_cache(path: &Path) {
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(saved) = serde_json::from_str::<HashMap<String, bool>>(&raw) else {
        log::warn!("ignoring unreadable gated cache {}", path.display());
        return;
    };
    if let Ok(mut cache) = gated_cache().lock() {
        for (url, gated) in saved {
            if is_url(&url) {
                cache.entry(url).or_insert(gated);
            }
        }
    }
}

/// Save every known answer to `path` (written to a temp file, then renamed into place).
/// Unknown URLs are not saved, so the next start checks them again.
///
/// # Errors
/// The folder or the file could not be written.
pub fn save_gated_cache(path: &Path) -> Result<(), String> {
    // The catalog probe, finished downloads and Creator saves can all save at once; one at a
    // time, so they never write the same temp file together.
    static SAVING: Mutex<()> = Mutex::new(());
    let _saving = SAVING.lock().map_err(|e| e.to_string())?;
    let snapshot = gated_cache().lock().map_err(|e| e.to_string())?.clone();
    let raw = serde_json::to_string(&snapshot).map_err(|e| e.to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, raw)
        .and_then(|()| fs::rename(&tmp, path))
        .map_err(|e| format!("could not save {}: {e}", path.display()))
}

/// Whether the token the app would download with can fetch a gated Hugging Face file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum HfAccess {
    /// The file can be downloaded (also for files that are not gated).
    Granted,
    /// The token works, but its account has not accepted the model's terms (or is still
    /// waiting for the repo owner to approve the request).
    TermsNotAccepted,
    /// Hugging Face refused the token: it is wrong, expired or revoked.
    TokenRejected,
    /// No token is saved or set in the environment.
    NoToken,
    /// No answer (offline, timeout, rate limit, server error, missing file, a 403 that
    /// is not Hugging Face's gated-repo refusal).
    Unknown,
}

/// Check, with the token downloads use, whether `url` can be fetched. A HEAD that does not
/// follow redirects: Hugging Face only redirects to the file once access is allowed. Blocks
/// for up to the check timeout, so call it only off the main thread.
pub fn access(url: &str) -> HfAccess {
    let url = file_link(url);
    if !is_url(&url) {
        return HfAccess::Granted;
    }
    let Some(auth) = auth_header() else {
        return HfAccess::NoToken;
    };
    let Ok(client) = super::http::client(super::http::ClientUse::CheckNoRedirect) else {
        return HfAccess::Unknown;
    };
    match client
        .head(&url)
        .header(reqwest::header::AUTHORIZATION, auth)
        .send()
    {
        Ok(res) => {
            let error_code = res
                .headers()
                .get("x-error-code")
                .and_then(|v| v.to_str().ok());
            access_from_reply(res.status(), error_code)
        }
        Err(_) => HfAccess::Unknown,
    }
}

/// Read a HEAD reply made with a token: a file or a redirect to it means access, 401 means
/// the token was refused, and a 403 with the `GatedRepo` error code means the account has
/// not been let into the gated repo. A 403 without it (a firewall or proxy in the way) is
/// no answer, so it can't keep the terms dialog coming back.
fn access_from_reply(status: reqwest::StatusCode, error_code: Option<&str>) -> HfAccess {
    let gated_code = error_code.is_some_and(|c| c.eq_ignore_ascii_case("GatedRepo"));
    if status.is_success() || status.is_redirection() {
        HfAccess::Granted
    } else if status == reqwest::StatusCode::UNAUTHORIZED {
        HfAccess::TokenRejected
    } else if status == reqwest::StatusCode::FORBIDDEN && gated_code {
        HfAccess::TermsNotAccepted
    } else {
        HfAccess::Unknown
    }
}

/// The anonymous HEAD check. `None` when it gave no answer: no connection, a timeout, a
/// server error or a rate limit.
fn probe_gated_uncached(url: &str) -> Option<bool> {
    let client = super::http::client(super::http::ClientUse::Probe).ok()?;
    let res = client.head(url).send().ok()?;
    let error_code = res
        .headers()
        .get("x-error-code")
        .and_then(|v| v.to_str().ok());
    gated_from_reply(res.status(), error_code)
}

/// Read an anonymous HEAD reply: 401 or a `GatedRepo` error code means gated, a server
/// error or a rate limit (429) is no answer, and anything else means not gated.
fn gated_from_reply(status: reqwest::StatusCode, error_code: Option<&str>) -> Option<bool> {
    let gated_code = error_code.is_some_and(|c| c.eq_ignore_ascii_case("GatedRepo"));
    if status == reqwest::StatusCode::UNAUTHORIZED || gated_code {
        return Some(true);
    }
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return None;
    }
    Some(false)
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
        assert_eq!(
            gated_with(known, |_| panic!(
                "a cached answer is reused without a probe"
            )),
            Some(true)
        );
        assert!(!gated_check_due(known));
    }

    #[test]
    fn other_hosts_are_never_gated_and_never_checked() {
        let url = "https://example.com/not-hf/model.safetensors";
        assert_eq!(
            gated_with(url, |_| panic!("only Hugging Face URLs are checked")),
            Some(false)
        );
        assert!(!gated_check_due(url));
    }

    #[test]
    fn a_failed_check_is_unknown_and_retried_later_not_cached_as_not_gated() {
        let url = "https://huggingface.co/offline-start/repo/resolve/main/model.safetensors";
        assert!(gated_check_due(url));

        assert_eq!(gated_with(url, |_| None), None);
        assert_eq!(cached_gated(url), None, "a failure is not an answer");
        assert!(
            !gated_check_due(url),
            "a failed check waits before the next try"
        );
        assert_eq!(
            gated_with(url, |_| panic!("no new check while it waits")),
            None
        );

        // Once the wait is over (forced here), the next check answers and is kept.
        GATED_BACKOFF.forget_where(|u| u == url);
        assert_eq!(gated_with(url, |_| Some(true)), Some(true));
        assert_eq!(cached_gated(url), Some(true));
    }

    #[test]
    fn resolves_follow_the_gated_answer_instead_of_freezing_it() {
        let page = "https://huggingface.co/not-frozen/repo/blob/main/model.safetensors";
        let file = "https://huggingface.co/not-frozen/repo/resolve/main/model.safetensors";
        // Failed first: unknown reads as no token needed, and nothing is cached.
        assert_eq!(gated_with(file, |_| None), None);
        let first = super::super::resolve(page).unwrap();
        assert_eq!(first.download_url, file);
        assert!(!first.requires_auth);
        assert!(!super::super::resolve_cache()
            .lock()
            .unwrap()
            .contains_key(&(page.to_string(), super::super::VersionFit::Newest)));

        // Answered later: the next resolve sees it.
        GATED_BACKOFF.forget_where(|u| u == file);
        assert_eq!(gated_with(file, |_| Some(true)), Some(true));
        assert!(super::super::resolve(page).unwrap().requires_auth);
    }

    #[test]
    fn head_replies_are_read_as_gated_not_gated_or_unknown() {
        use reqwest::StatusCode;
        let cases = [
            (StatusCode::UNAUTHORIZED, None, Some(true)),
            (StatusCode::FORBIDDEN, Some("GatedRepo"), Some(true)),
            (StatusCode::OK, None, Some(false)),
            (StatusCode::FOUND, None, Some(false)),
            (StatusCode::NOT_FOUND, Some("EntryNotFound"), Some(false)),
            (StatusCode::TOO_MANY_REQUESTS, None, None),
            (StatusCode::INTERNAL_SERVER_ERROR, None, None),
            (StatusCode::SERVICE_UNAVAILABLE, None, None),
        ];
        for (status, code, want) in cases {
            assert_eq!(gated_from_reply(status, code), want, "{status} {code:?}");
        }
    }

    #[test]
    fn access_replies_tell_terms_apart_from_a_bad_token() {
        use reqwest::StatusCode;
        let cases = [
            (StatusCode::OK, None, HfAccess::Granted),
            (StatusCode::FOUND, None, HfAccess::Granted),
            (StatusCode::TEMPORARY_REDIRECT, None, HfAccess::Granted),
            (StatusCode::UNAUTHORIZED, None, HfAccess::TokenRejected),
            (
                StatusCode::FORBIDDEN,
                Some("GatedRepo"),
                HfAccess::TermsNotAccepted,
            ),
            (
                StatusCode::FORBIDDEN,
                Some("gatedrepo"),
                HfAccess::TermsNotAccepted,
            ),
            // A 403 from a proxy or firewall says nothing about the terms.
            (StatusCode::FORBIDDEN, None, HfAccess::Unknown),
            (StatusCode::NOT_FOUND, None, HfAccess::Unknown),
            (StatusCode::TOO_MANY_REQUESTS, None, HfAccess::Unknown),
            (StatusCode::BAD_GATEWAY, None, HfAccess::Unknown),
        ];
        for (status, code, want) in cases {
            assert_eq!(access_from_reply(status, code), want, "{status} {code:?}");
        }
    }

    #[test]
    fn access_to_other_hosts_needs_no_check() {
        assert_eq!(
            access("https://example.com/m.safetensors"),
            HfAccess::Granted
        );
    }

    #[test]
    fn known_answers_survive_a_restart_and_unknown_ones_are_not_saved() {
        let dir = std::env::temp_dir().join(format!(
            "ogs-gated-cache-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("hf-gated-cache.json");
        let gated_url = "https://huggingface.co/saved-gated/repo/resolve/main/m.safetensors";
        let open_url = "https://huggingface.co/saved-open/repo/resolve/main/m.safetensors";
        let unknown_url = "https://huggingface.co/saved-unknown/repo/resolve/main/m.safetensors";
        assert_eq!(gated_with(gated_url, |_| Some(true)), Some(true));
        assert_eq!(gated_with(open_url, |_| Some(false)), Some(false));
        assert_eq!(gated_with(unknown_url, |_| None), None);

        save_gated_cache(&path).unwrap();
        let saved: HashMap<String, bool> =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(saved.get(gated_url), Some(&true));
        assert_eq!(saved.get(open_url), Some(&false));
        assert!(!saved.contains_key(unknown_url));

        // A fresh start (empty memory) reads the answers back without checking again.
        gated_cache().lock().unwrap().remove(gated_url);
        gated_cache().lock().unwrap().remove(open_url);
        load_gated_cache(&path);
        assert_eq!(cached_gated(gated_url), Some(true));
        assert_eq!(cached_gated(open_url), Some(false));
        let _ = fs::remove_dir_all(&dir);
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
    fn only_links_to_a_full_commit_name_a_commit() {
        let commit = "45d95c497444bbaebe766e1528792fc9158c0c3a";
        let pinned = [
            format!("https://huggingface.co/org/repo/resolve/{commit}/model.safetensors"),
            format!("https://huggingface.co/org/repo/resolve/{commit}/split_files/vae/ae.safetensors?download=true"),
            format!("https://hf.co/datasets/org/repo/resolve/{commit}/data.safetensors"),
        ];
        for url in &pinned {
            assert!(link_names_commit(url), "{url}");
        }
        let short = &commit[..7];
        let upper = commit.to_ascii_uppercase();
        let unpinned = [
            "https://huggingface.co/org/repo/resolve/main/model.safetensors".to_string(),
            "https://huggingface.co/org/repo/resolve/v1.0/model.safetensors".to_string(),
            format!("https://huggingface.co/org/repo/resolve/{short}/model.safetensors"),
            format!("https://huggingface.co/org/repo/resolve/{upper}/model.safetensors"),
            format!("https://huggingface.co/org/repo/blob/{commit}/model.safetensors"),
            format!("https://huggingface.co/org/repo/resolve/{commit}"),
            format!("https://example.com/org/repo/resolve/{commit}/model.safetensors"),
            format!("http://huggingface.co/org/repo/resolve/{commit}/model.safetensors"),
        ];
        for url in &unpinned {
            assert!(!link_names_commit(url), "{url}");
        }
    }

    #[test]
    fn branch_links_move_to_the_commit_their_branch_names_now() {
        let commit = "45d95c497444bbaebe766e1528792fc9158c0c3a";
        let asked = std::cell::RefCell::new(Vec::new());
        let lookup = |repo: &str, rev: &str| {
            asked.borrow_mut().push((repo.to_string(), rev.to_string()));
            Ok(commit.to_string())
        };
        let cases = [
            (
                "https://huggingface.co/org/repo/resolve/main/split_files/vae/ae.safetensors?download=true",
                format!("https://huggingface.co/org/repo/resolve/{commit}/split_files/vae/ae.safetensors?download=true"),
                ("models/org/repo", "main"),
            ),
            // A file page is pinned as its file link.
            (
                " https://huggingface.co/org/repo/blob/v1.0/model.safetensors ",
                format!("https://huggingface.co/org/repo/resolve/{commit}/model.safetensors"),
                ("models/org/repo", "v1.0"),
            ),
            (
                "https://hf.co/datasets/org/repo/resolve/refs%2Fpr%2F3/data%20set.safetensors",
                format!("https://hf.co/datasets/org/repo/resolve/{commit}/data%20set.safetensors"),
                ("datasets/org/repo", "refs%2Fpr%2F3"),
            ),
        ];
        for (url, want, (repo, rev)) in &cases {
            asked.borrow_mut().clear();
            assert_eq!(
                commit_link_with(url, lookup).as_ref(),
                Ok(&Some(want.clone())),
                "{url}"
            );
            assert!(link_names_commit(want), "{want}");
            assert_eq!(
                asked.borrow().as_slice(),
                [(repo.to_string(), rev.to_string())]
            );
        }
    }

    #[test]
    fn links_that_name_a_commit_or_no_file_are_never_looked_up() {
        let never = |_: &str, _: &str| -> Result<String, String> { panic!("no lookup expected") };
        for url in [
            "https://huggingface.co/org/repo/resolve/45d95c497444bbaebe766e1528792fc9158c0c3a/m.safetensors",
            "https://huggingface.co/org/repo",
            "https://huggingface.co/org/repo/resolve/main",
            "https://civitai.com/api/download/models/1",
            "https://example.com/org/repo/resolve/main/m.safetensors",
            "",
        ] {
            assert_eq!(commit_link_with(url, never), Ok(None), "{url}");
        }
    }

    #[test]
    fn a_failed_or_odd_commit_lookup_is_an_error() {
        let url = "https://huggingface.co/org/repo/resolve/main/m.safetensors";
        assert_eq!(
            commit_link_with(url, |_, _| Err("offline".into())),
            Err("offline".into())
        );
        let err = commit_link_with(url, |_, _| Ok("main".into())).unwrap_err();
        assert!(err.contains("did not name a commit"), "{err}");
    }

    #[test]
    fn non_hugging_face_urls_are_never_gated() {
        assert_eq!(cached_gated("https://civitai.com/models/1"), Some(false));
        assert_eq!(cached_gated(""), Some(false));
    }
}
