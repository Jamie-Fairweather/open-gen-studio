use super::http::{self, ClientUse};
use super::{ProviderKind, ResolvedModelUrl, VersionFit};
use crate::recipe::{loras_compatible, RecipeArch};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashMap;
use std::sync::Mutex;

pub const SETTING_CIVITAI_TOKEN: &str = "civitai_api_key";

/// Answers with the key's account when the key works, and 401 when it does not.
pub(super) const WHOAMI_URL: &str = "https://civitai.com/api/v1/me";

static STORED_TOKEN: Mutex<Option<String>> = Mutex::new(None);

pub fn is_url(url: &str) -> bool {
    let url = url.trim();
    if let Ok(parsed) = url::Url::parse(url) {
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        return host == "civitai.com"
            || host == "civitai.red"
            || host.ends_with(".civitai.com")
            || host.ends_with(".civitai.red");
    }
    let lower = url.to_ascii_lowercase();
    lower.contains("civitai.com") || lower.contains("civitai.red")
}

/// Prefer the same front door (.com / .red) as the source URL for download links.
fn download_origin(source_url: &str) -> &'static str {
    if let Ok(parsed) = url::Url::parse(source_url.trim()) {
        let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
        if host == "civitai.red" || host.ends_with(".civitai.red") {
            return "https://civitai.red";
        }
    }
    "https://civitai.com"
}

/// Keep `token` in memory for this session. True when that changed the stored key.
pub fn set_stored_token(token: Option<String>) -> bool {
    super::store_token(&STORED_TOKEN, token)
}

pub fn auth_header() -> Option<String> {
    raw_token().map(|token| format!("Bearer {token}"))
}

/// The API key to send: the saved one, else the `CIVITAI_API_KEY` environment variable.
pub(super) fn raw_token() -> Option<String> {
    if let Ok(guard) = STORED_TOKEN.lock() {
        if let Some(ref token) = *guard {
            if !token.is_empty() {
                return Some(token.clone());
            }
        }
    }
    env_token().map(|(_, token)| token)
}

/// `CIVITAI_API_KEY` and its value, when it is set.
pub(super) fn env_token() -> Option<(&'static str, String)> {
    const ENV_VAR: &str = "CIVITAI_API_KEY";
    let token = std::env::var(ENV_VAR).ok()?;
    let token = token.trim();
    (!token.is_empty()).then(|| (ENV_VAR, token.to_string()))
}

/// Remove `token` query params (any case, as [`super::redact`] does) so API keys never land
/// in manifests / UI fields.
pub fn strip_token(url: &str) -> String {
    let Ok(mut parsed) = url::Url::parse(url.trim()) else {
        return url.to_string();
    };
    let is_token = |key: &str| key.eq_ignore_ascii_case("token");
    if !parsed.query_pairs().any(|(k, _)| is_token(&k)) {
        return parsed.to_string();
    }
    let pairs: Vec<(String, String)> = parsed
        .query_pairs()
        .filter(|(k, _)| !is_token(k))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if pairs.is_empty() {
        parsed.set_query(None);
    } else {
        parsed.query_pairs_mut().clear().extend_pairs(pairs);
    }
    parsed.to_string()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionResponse {
    id: u64,
    download_url: Option<String>,
    files: Option<Vec<VersionFile>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct VersionFile {
    name: Option<String>,
    primary: Option<bool>,
    #[serde(rename = "type")]
    file_type: Option<String>,
    metadata: Option<FileMetadata>,
}

/// The file choices a CivitAI download link can ask for (`?format=SafeTensor&fp=fp16`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileMetadata {
    format: Option<String>,
    size: Option<String>,
    fp: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelResponse {
    id: Option<u64>,
    name: Option<String>,
    #[serde(rename = "type")]
    model_type: Option<String>,
    model_versions: Option<Vec<ModelVersionEntry>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModelVersionEntry {
    id: u64,
    name: Option<String>,
    base_model: Option<String>,
    published_at: Option<String>,
    download_url: Option<String>,
    files: Option<Vec<VersionFile>>,
    /// The version's trigger words, as its author listed them.
    trained_words: Option<Vec<String>>,
}

/// One downloadable file suggested for a RecipeArch (latest published version).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CivitaiExpandedVariant {
    pub arch: RecipeArch,
    /// CivitAI download URL (no API token — auth is applied at download time).
    pub url: String,
    pub filename: Option<String>,
    pub base_model: String,
    pub version_name: String,
    pub version_id: u64,
    pub published_at: Option<String>,
    /// The trigger words CivitAI lists for this version (its `trainedWords`): trimmed, with
    /// blanks and repeats dropped. Empty when it lists none.
    pub trigger_words: Vec<String>,
}

/// Expand a CivitAI model page into latest-per-architecture download rows.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CivitaiLoraExpand {
    pub model_id: u64,
    pub name: String,
    pub model_type: Option<String>,
    pub variants: Vec<CivitaiExpandedVariant>,
    /// CivitAI `baseModel` values we could not map to a RecipeArch.
    pub skipped_base_models: Vec<String>,
}

/// Resolve a CivitAI model page or download URL to a version-pinned download URL +
/// filename.
///
/// A link that names a version (`?modelVersionId=` or `/api/download/models/<id>`) is used
/// as it is. A bare model page means "the newest version that `fit` allows", so a page
/// never resolves to a file for a base model it can't run on.
///
/// # Errors
/// The URL is not a model page or version link, CivitAI answers with an error (its HTTP
/// status and what to do about it are passed through), or no version fits.
pub fn resolve(url: &str, fit: VersionFit) -> Result<ResolvedModelUrl, String> {
    let version_id = match parse_version_id(url)? {
        Some(id) => id,
        None => {
            let model_id = parse_model_id(url).ok_or_else(|| {
                "CivitAI link must be a model page (/models/…) or a version link \
(?modelVersionId=… or /api/download/models/…)"
                    .to_string()
            })?;
            let model = fetch_model(model_id)?;
            pick_version(
                model_id,
                model.model_versions.as_deref().unwrap_or(&[]),
                fit,
            )?
        }
    };

    let meta = fetch_version(version_id)?;
    let download_url = download_url_for(url, version_id, meta.download_url.as_deref());
    let files = meta.files.as_deref().unwrap_or(&[]);
    let filename = pick_file(files, &FileQuery::from_url(url)).and_then(|f| f.name.clone());

    Ok(ResolvedModelUrl {
        provider: Some(ProviderKind::CivitAi),
        source_url: strip_token(url),
        download_url,
        filename,
        requires_auth: true,
    })
}

/// True for a CivitAI link that does not name one version (a bare model page), so
/// resolving it depends on what is newest on the site at the time.
pub fn needs_version_pin(url: &str) -> bool {
    is_url(url) && matches!(parse_version_id(url.trim()), Ok(None))
}

/// The download URL to store for `version_id`, without any token. A direct download link
/// keeps its own query (`type`, `format`, `size`, `fp`), since that picks which file of the
/// version downloads; anything else becomes the version's own download URL.
fn download_url_for(source_url: &str, version_id: u64, api_download_url: Option<&str>) -> String {
    if is_direct_download(source_url) {
        return strip_token(source_url);
    }
    let origin = download_origin(source_url);
    let url = api_download_url
        .filter(|u| !u.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{origin}/api/download/models/{version_id}"));
    strip_token(&url)
}

/// `https://civitai.com/api/download/models/<id>…`
fn is_direct_download(url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(url.trim()) else {
        return false;
    };
    let segments: Vec<_> = parsed
        .path_segments()
        .map(|s| s.collect())
        .unwrap_or_default();
    segments.len() >= 4
        && segments[0].eq_ignore_ascii_case("api")
        && segments[1].eq_ignore_ascii_case("download")
        && segments[2].eq_ignore_ascii_case("models")
}

/// The file a CivitAI download link asks for through its query. `None` means "any".
#[derive(Debug, Default, PartialEq)]
struct FileQuery {
    file_type: Option<String>,
    format: Option<String>,
    size: Option<String>,
    fp: Option<String>,
}

impl FileQuery {
    fn from_url(url: &str) -> Self {
        let mut query = Self::default();
        if !is_direct_download(url) {
            return query;
        }
        let Ok(parsed) = url::Url::parse(url.trim()) else {
            return query;
        };
        for (key, value) in parsed.query_pairs() {
            let value = Some(value.into_owned()).filter(|v| !v.is_empty());
            match key.as_ref() {
                "type" => query.file_type = value,
                "format" => query.format = value,
                "size" => query.size = value,
                "fp" => query.fp = value,
                _ => {}
            }
        }
        query
    }

    fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn matches(&self, file: &VersionFile) -> bool {
        let meta = file.metadata.as_ref();
        let same = |wanted: &Option<String>, have: Option<&str>| match wanted {
            None => true,
            Some(w) => have.is_some_and(|h| h.eq_ignore_ascii_case(w)),
        };
        same(&self.file_type, file.file_type.as_deref())
            && same(&self.format, meta.and_then(|m| m.format.as_deref()))
            && same(&self.size, meta.and_then(|m| m.size.as_deref()))
            && same(&self.fp, meta.and_then(|m| m.fp.as_deref()))
    }
}

/// The file a download link gets: the one its query asks for, else the primary file, else
/// the first `Model` file, else the first file.
fn pick_file<'a>(files: &'a [VersionFile], query: &FileQuery) -> Option<&'a VersionFile> {
    let asked = if query.is_empty() {
        None
    } else {
        files.iter().find(|f| query.matches(f))
    };
    asked
        .or_else(|| files.iter().find(|f| f.primary.unwrap_or(false)))
        .or_else(|| {
            files.iter().find(|f| {
                f.file_type
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case("Model"))
            })
        })
        .or_else(|| files.first())
}

/// The version a bare model page means: the first listed (CivitAI lists newest first) that
/// `fit` allows. For a LoRA, a version built for its own arch wins over a newer one built
/// for another arch of its family, as a pack's own variant does at generate time.
fn pick_version(
    model_id: u64,
    versions: &[ModelVersionEntry],
    fit: VersionFit,
) -> Result<u64, String> {
    let Some(first) = versions.first() else {
        return Err(format!("CivitAI model {model_id} has no versions"));
    };
    let (arch, family) = match fit {
        VersionFit::Newest => return Ok(first.id),
        VersionFit::Model(arch) => (arch, false),
        VersionFit::Lora(arch) => (arch, true),
    };
    let own = versions.iter().find(|v| version_arch(v) == Some(arch));
    let kin = || {
        if !family {
            return None;
        }
        versions
            .iter()
            .find(|v| version_arch(v).is_some_and(|lora| loras_compatible(lora, arch)))
    };
    if let Some(v) = own.or_else(kin) {
        return Ok(v.id);
    }
    let mut seen: Vec<&str> = versions
        .iter()
        .filter_map(|v| v.base_model.as_deref().map(str::trim))
        .filter(|b| !b.is_empty())
        .collect();
    seen.sort_unstable();
    seen.dedup();
    let seen = if seen.is_empty() {
        String::new()
    } else {
        format!(" (it has: {})", seen.join(", "))
    };
    Err(format!(
        "CivitAI model {model_id} has no version for {arch}{seen}. Pick the version you want \
on the site and paste that link (it has ?modelVersionId=…)."
    ))
}

fn version_arch(v: &ModelVersionEntry) -> Option<RecipeArch> {
    map_base_model_to_arch(
        v.base_model.as_deref().unwrap_or(""),
        v.name.as_deref().unwrap_or(""),
    )
}

fn parse_version_id(url: &str) -> Result<Option<u64>, String> {
    let parsed = url::Url::parse(url).map_err(|e| format!("invalid CivitAI url: {e}"))?;
    if let Some((_, v)) = parsed.query_pairs().find(|(k, _)| k == "modelVersionId") {
        let id = v
            .parse::<u64>()
            .map_err(|_| format!("invalid modelVersionId '{v}'"))?;
        return Ok(Some(id));
    }
    // https://civitai.com/api/download/models/3081104
    let segments: Vec<_> = parsed
        .path_segments()
        .map(|s| s.collect())
        .unwrap_or_default();
    if segments.len() >= 3
        && segments[0].eq_ignore_ascii_case("api")
        && segments[1].eq_ignore_ascii_case("download")
        && segments[2].eq_ignore_ascii_case("models")
    {
        if let Some(id) = segments.get(3).and_then(|s| s.parse().ok()) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn parse_model_id(url: &str) -> Option<u64> {
    let parsed = url::Url::parse(url).ok()?;
    let mut segs = parsed.path_segments()?;
    if segs.next()? != "models" {
        return None;
    }
    segs.next()?.parse().ok()
}

fn apply_auth(mut req: reqwest::blocking::RequestBuilder) -> reqwest::blocking::RequestBuilder {
    if let Some(auth) = auth_header() {
        req = req.header(reqwest::header::AUTHORIZATION, auth);
    }
    req
}

/// A CivitAI API failure in words: the HTTP status, what was asked for, and what to do.
fn api_error(status: reqwest::StatusCode, what: &str) -> String {
    let hint = match status.as_u16() {
        401 | 403 => {
            " - CivitAI needs an API key for this. Create one at civitai.com/user/account \
(API Keys section) and add it in Settings."
        }
        404 => " - CivitAI has no such model or version. Check the link.",
        429 => " - CivitAI is limiting requests right now. Wait a minute and try again.",
        500..=599 => " - CivitAI is having trouble. Try again later.",
        _ => "",
    };
    format!("CivitAI API error HTTP {status} for {what}{hint}")
}

fn fetch_version(version_id: u64) -> Result<VersionResponse, String> {
    let client = http::client(ClientUse::Api)?;
    let url = format!("https://civitai.com/api/v1/model-versions/{version_id}");
    let res = apply_auth(client.get(&url))
        .send()
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(api_error(
            res.status(),
            &format!("model version {version_id}"),
        ));
    }
    let mut meta: VersionResponse = res.json().map_err(|e| e.to_string())?;
    if meta.id == 0 {
        meta.id = version_id;
    }
    Ok(meta)
}

fn fetch_model(model_id: u64) -> Result<ModelResponse, String> {
    let client = http::client(ClientUse::Api)?;
    let url = format!("https://civitai.com/api/v1/models/{model_id}");
    let res = apply_auth(client.get(&url))
        .send()
        .map_err(|e| e.to_string())?;
    if !res.status().is_success() {
        return Err(api_error(res.status(), &format!("model {model_id}")));
    }
    let mut model: ModelResponse = res.json().map_err(|e| e.to_string())?;
    if model.id.is_none() {
        model.id = Some(model_id);
    }
    Ok(model)
}

/// Map CivitAI `baseModel` (+ optional version name) onto our RecipeArch allowlist.
fn map_base_model_to_arch(base_model: &str, version_name: &str) -> Option<RecipeArch> {
    let bm = base_model.trim().to_ascii_lowercase();
    let vn = version_name.trim().to_ascii_lowercase();
    if bm.is_empty() {
        return None;
    }

    // Exact / prefix matches first (CivitAI strings vary by spacing/punctuation).
    // Flux first: "Flux.1 Krea" is a FLUX.1 finetune, not the separate Krea 2 model.
    if bm.contains("flux.3") || bm.contains("flux3") || bm.starts_with("flux 3") {
        return Some(RecipeArch::Flux3);
    }
    if bm.contains("flux.2") || bm.contains("flux2") || bm.starts_with("flux 2") {
        return Some(RecipeArch::Flux2);
    }
    if bm.contains("flux") {
        return Some(RecipeArch::Flux);
    }
    if bm.contains("krea") {
        return Some(RecipeArch::Krea2);
    }
    if bm.contains("zimage") || bm.contains("z-image") || bm.contains("z image") {
        return Some(RecipeArch::ZImage);
    }
    if bm.contains("pony") {
        // Pony V7 is built on AuraFlow, so its LoRAs don't fit the SDXL-based Pony arch.
        return (!bm.contains("v7")).then_some(RecipeArch::Pony);
    }
    // NoobAI is an Illustrious finetune: its LoRAs run on Illustrious checkpoints.
    if bm.contains("illustrious") || bm.contains("noobai") {
        return Some(RecipeArch::Illustrious);
    }
    if bm.contains("chroma") {
        return Some(RecipeArch::Chroma);
    }
    // Ideogram 4.6 is its own family (one model, no CFG), not Ideogram 4's.
    if bm.contains("ideogram") && (bm.contains("4.6") || bm.contains("46")) {
        return Some(RecipeArch::Ideogram46);
    }
    if bm.contains("ideogram") {
        return Some(RecipeArch::Ideogram4);
    }
    // Qwen-Image 2.1 is its own family (another text encoder and VAE), not Qwen Image's.
    if bm.contains("qwen") && (bm.contains("2.1") || bm.contains("21")) {
        return Some(RecipeArch::QwenImage21);
    }
    if bm.contains("qwen") {
        return Some(RecipeArch::QwenImage);
    }
    if bm.contains("ernie") {
        return Some(RecipeArch::ErnieImage);
    }
    if bm.contains("moss") {
        return Some(RecipeArch::MossImage);
    }
    if bm.contains("sd 3.5") || bm.contains("sd3.5") || bm == "sd3" || bm.starts_with("sd 3") {
        return Some(RecipeArch::Sd35);
    }
    if bm.contains("sdxl") {
        return Some(RecipeArch::Sdxl);
    }
    if bm.contains("sd 1.5")
        || bm.contains("sd1.5")
        || bm == "sd1"
        || bm.starts_with("sd 1")
        || bm.contains("stable diffusion 1")
    {
        return Some(RecipeArch::Sd15);
    }

    // Fallback: version title sometimes encodes the family when baseModel is vague.
    if vn.contains("krea") && !vn.contains("flux") {
        return Some(RecipeArch::Krea2);
    }
    if vn.contains("pony") {
        return Some(RecipeArch::Pony);
    }

    None
}

/// Fetch a CivitAI model and return the newest published file per supported arch.
///
/// Only a bare model page is expanded: a link to one version (`?modelVersionId=` or a
/// download link) already says which file to use, so it is refused rather than swapped
/// for "latest".
///
/// # Errors
/// The URL is not a CivitAI model page, CivitAI answers with an error, or no version maps
/// to a supported architecture.
pub fn expand_lora_url(url: &str) -> Result<CivitaiLoraExpand, String> {
    let source = url.trim();
    if source.is_empty() {
        return Err("empty model url".into());
    }
    if !is_url(source) {
        return Err("not a CivitAI url".into());
    }
    if parse_version_id(source)?.is_some() {
        return Err(
            "this link points at one version of the model, so it was kept as it is. \
To fill every architecture, paste the model page link (without ?modelVersionId=…)."
                .into(),
        );
    }
    let model_id = parse_model_id(source)
        .ok_or_else(|| "CivitAI link must be a model page (/models/…)".to_string())?;
    let model = fetch_model(model_id)?;
    let origin = download_origin(source);
    let versions = model.model_versions.unwrap_or_default();
    if versions.is_empty() {
        return Err(format!("CivitAI model {model_id} has no versions"));
    }

    let (variants, skipped) = latest_per_arch(versions, origin);
    if variants.is_empty() {
        return Err(format!(
            "no supported architectures found on CivitAI model {model_id}{}",
            if skipped.is_empty() {
                String::new()
            } else {
                format!(" (saw: {})", skipped.join(", "))
            }
        ));
    }

    Ok(CivitaiLoraExpand {
        model_id: model.id.unwrap_or(model_id),
        name: model.name.unwrap_or_default(),
        model_type: model.model_type,
        variants,
        skipped_base_models: skipped,
    })
}

/// The newest published version for each supported arch, sorted by arch, with its download
/// link (on `origin`), file name and trigger words; and the base models no arch fits,
/// sorted.
fn latest_per_arch(
    versions: Vec<ModelVersionEntry>,
    origin: &str,
) -> (Vec<CivitaiExpandedVariant>, Vec<String>) {
    let mut best: HashMap<RecipeArch, CivitaiExpandedVariant> = HashMap::new();
    let mut skipped: Vec<String> = Vec::new();

    for v in versions {
        let base_model = v.base_model.as_deref().unwrap_or("").trim().to_string();
        let version_name = v.name.as_deref().unwrap_or("").trim().to_string();
        let Some(arch) = map_base_model_to_arch(&base_model, &version_name) else {
            if !base_model.is_empty() && !skipped.iter().any(|s| s == &base_model) {
                skipped.push(base_model);
            }
            continue;
        };

        let published_at = v.published_at.clone();
        let replace = match best.get(&arch) {
            None => true,
            Some(prev) => {
                let prev_at = prev.published_at.as_deref().unwrap_or("");
                let next_at = published_at.as_deref().unwrap_or("");
                next_at > prev_at
            }
        };
        if !replace {
            continue;
        }

        let download_url = v
            .download_url
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| format!("{origin}/api/download/models/{}", v.id));
        let download_url = strip_token(&download_url);
        let filename = pick_file(v.files.as_deref().unwrap_or(&[]), &FileQuery::default())
            .and_then(|f| f.name.clone());

        best.insert(
            arch,
            CivitaiExpandedVariant {
                arch,
                url: download_url,
                filename,
                base_model,
                version_name,
                version_id: v.id,
                published_at,
                trigger_words: clean_words(v.trained_words.unwrap_or_default()),
            },
        );
    }

    let mut variants: Vec<_> = best.into_values().collect();
    variants.sort_by(|a, b| a.arch.as_str().cmp(b.arch.as_str()));
    skipped.sort();
    (variants, skipped)
}

/// Trigger words as CivitAI lists them, trimmed, without blanks or repeats.
fn clean_words(words: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::with_capacity(words.len());
    for word in words {
        let word = word.trim();
        if !word.is_empty() && !out.iter().any(|w| w == word) {
            out.push(word.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_civitai_base_models_map_to_the_right_arch() {
        use RecipeArch::*;
        // `baseModel` strings as CivitAI's API returns them.
        let cases: &[(&str, Option<RecipeArch>)] = &[
            ("Flux.1 D", Some(Flux)),
            ("Flux.1 S", Some(Flux)),
            ("Flux.1 Krea", Some(Flux)),
            ("Flux.1 Kontext", Some(Flux)),
            ("Flux.2 D", Some(Flux2)),
            ("Flux.2 Klein", Some(Flux2)),
            // FLUX 3 is its own family, not a Flux.1 one.
            ("Flux.3 Klein", Some(Flux3)),
            ("FLUX 3", Some(Flux3)),
            ("Krea 2", Some(Krea2)),
            ("SDXL 1.0", Some(Sdxl)),
            ("SDXL Lightning", Some(Sdxl)),
            ("SDXL Turbo", Some(Sdxl)),
            ("SDXL Hyper", Some(Sdxl)),
            ("SD 1.5", Some(Sd15)),
            ("SD 1.5 LCM", Some(Sd15)),
            ("SD 1.4", Some(Sd15)),
            ("SD 3.5", Some(Sd35)),
            ("SD 3.5 Large", Some(Sd35)),
            ("SD 3.5 Medium", Some(Sd35)),
            ("Pony", Some(Pony)),
            ("Pony V7", None),
            ("Illustrious", Some(Illustrious)),
            ("NoobAI", Some(Illustrious)),
            ("Chroma", Some(Chroma)),
            ("Ideogram 4", Some(Ideogram4)),
            // Ideogram 4.6 loads other files than Ideogram 4, and samples without CFG.
            ("Ideogram 4.6", Some(Ideogram46)),
            ("Ideogram 46", Some(Ideogram46)),
            ("Qwen", Some(QwenImage)),
            ("Qwen 2512", Some(QwenImage)),
            // Qwen-Image 2.1 loads other files than Qwen Image (2512).
            ("Qwen Image 2.1", Some(QwenImage21)),
            ("Qwen 21", Some(QwenImage21)),
            ("ERNIE-Image", Some(ErnieImage)),
            ("MOSS-Image", Some(MossImage)),
            ("ZImageTurbo", Some(ZImage)),
            ("Z-Image", Some(ZImage)),
            ("SD 2.1", None),
            ("Hunyuan 1", None),
            ("HiDream", None),
            ("AuraFlow", None),
            ("Wan Video", None),
            ("Other", None),
            ("", None),
        ];
        for (base_model, want) in cases {
            assert_eq!(
                map_base_model_to_arch(base_model, ""),
                *want,
                "map_base_model_to_arch({base_model:?})"
            );
        }
    }

    #[test]
    fn version_name_fallback_does_not_file_flux_krea_as_krea2() {
        assert_eq!(map_base_model_to_arch("Other", "Flux Krea v1"), None);
        assert_eq!(
            map_base_model_to_arch("Other", "Krea 2 v1"),
            Some(RecipeArch::Krea2)
        );
        assert_eq!(
            map_base_model_to_arch("Other", "pony v2"),
            Some(RecipeArch::Pony)
        );
    }

    fn version(id: u64, base_model: &str) -> ModelVersionEntry {
        ModelVersionEntry {
            id,
            base_model: Some(base_model.into()),
            ..Default::default()
        }
    }

    #[test]
    fn a_model_page_resolves_to_the_newest_version_for_the_arch() {
        // CivitAI lists newest first.
        let versions = [
            version(30, "Flux.1 D"),
            version(20, "SDXL 1.0"),
            version(10, "SDXL 1.0"),
        ];
        let model = |arch| VersionFit::Model(arch);
        assert_eq!(pick_version(1, &versions, model(RecipeArch::Sdxl)), Ok(20));
        assert_eq!(pick_version(1, &versions, model(RecipeArch::Flux)), Ok(30));
        // Without an arch, the newest version of any base model.
        assert_eq!(pick_version(1, &versions, VersionFit::Newest), Ok(30));

        let err = pick_version(1, &versions, model(RecipeArch::Sd15)).unwrap_err();
        assert!(err.contains("no version for sd15"), "{err}");
        assert!(err.contains("Flux.1 D, SDXL 1.0"), "{err}");
        assert!(err.contains("modelVersionId"), "{err}");

        assert!(pick_version(1, &[], VersionFit::Newest).is_err());
    }

    #[test]
    fn a_lora_page_pins_to_its_family_when_its_own_arch_has_no_version() {
        let sdxl_only = [version(30, "Flux.1 D"), version(20, "SDXL 1.0")];
        // A Pony or Illustrious LoRA loads SDXL LoRAs (the shared family table).
        for arch in [RecipeArch::Pony, RecipeArch::Illustrious] {
            assert_eq!(
                pick_version(1, &sdxl_only, VersionFit::Lora(arch)),
                Ok(20),
                "{arch}"
            );
            // A model file (a checkpoint) still needs its own arch.
            assert!(pick_version(1, &sdxl_only, VersionFit::Model(arch)).is_err());
        }

        // Its own arch wins over a newer family version.
        let both = [version(40, "SDXL 1.0"), version(35, "Pony")];
        assert_eq!(
            pick_version(1, &both, VersionFit::Lora(RecipeArch::Pony)),
            Ok(35)
        );
        assert_eq!(
            pick_version(1, &both, VersionFit::Lora(RecipeArch::Illustrious)),
            Ok(40)
        );

        // Another family never fits.
        let err = pick_version(1, &sdxl_only, VersionFit::Lora(RecipeArch::Sd15)).unwrap_err();
        assert!(err.contains("no version for sd15"), "{err}");
    }

    #[test]
    fn fill_brings_each_versions_own_trigger_words() {
        let entry = |id: u64, base: &str, at: &str, words: &[&str]| ModelVersionEntry {
            id,
            base_model: Some(base.into()),
            published_at: Some(at.into()),
            trained_words: Some(words.iter().map(|w| w.to_string()).collect()),
            ..Default::default()
        };
        let versions = vec![
            entry(
                3,
                "Flux.1 D",
                "2025-03-01",
                &["flx_style", " ", "flx_style"],
            ),
            entry(2, "SDXL 1.0", "2025-02-01", &[" xl_style ", "detailed"]),
            entry(1, "SDXL 1.0", "2025-01-01", &["old_xl_word"]),
            ModelVersionEntry {
                id: 4,
                base_model: Some("SD 1.5".into()),
                ..Default::default()
            },
        ];
        let (variants, skipped) = latest_per_arch(versions, "https://civitai.com");
        assert!(skipped.is_empty());
        let words: Vec<_> = variants
            .iter()
            .map(|v| (v.arch, v.version_id, v.trigger_words.clone()))
            .collect();
        assert_eq!(
            words,
            [
                (RecipeArch::Flux, 3, vec!["flx_style".to_string()]),
                (RecipeArch::Sd15, 4, vec![]),
                (
                    RecipeArch::Sdxl,
                    2,
                    vec!["xl_style".to_string(), "detailed".to_string()]
                ),
            ]
        );
        assert_eq!(variants[0].url, "https://civitai.com/api/download/models/3");

        // The words come from CivitAI's `trainedWords` field.
        let wire: ModelVersionEntry =
            serde_json::from_str(r#"{"id": 5, "trainedWords": ["a_word"]}"#).unwrap();
        assert_eq!(wire.trained_words, Some(vec!["a_word".to_string()]));
    }

    #[test]
    fn only_bare_model_pages_need_pinning() {
        assert!(needs_version_pin(
            "https://civitai.com/models/123/some-lora"
        ));
        assert!(needs_version_pin(" https://civitai.red/models/123 "));
        assert!(!needs_version_pin(
            "https://civitai.com/models/123/some-lora?modelVersionId=456"
        ));
        assert!(!needs_version_pin(
            "https://civitai.com/api/download/models/456?type=Model"
        ));
        assert!(!needs_version_pin(
            "https://huggingface.co/org/repo/resolve/main/x.safetensors"
        ));
    }

    #[test]
    fn a_token_is_stripped_whatever_its_case() {
        for key in ["token", "Token", "TOKEN"] {
            let url =
                format!("https://civitai.com/api/download/models/456?{key}=s3cret&type=Model");
            let stripped = strip_token(&url);
            assert_eq!(
                stripped,
                "https://civitai.com/api/download/models/456?type=Model"
            );
            assert_eq!(stripped, super::super::redact(&url), "{key}");
        }
    }

    #[test]
    fn direct_download_links_keep_their_file_choice() {
        let direct = "https://civitai.com/api/download/models/456\
?type=Model&format=SafeTensor&size=pruned&fp=fp16&token=s3cret";
        assert_eq!(
            download_url_for(
                direct,
                456,
                Some("https://civitai.com/api/download/models/456")
            ),
            "https://civitai.com/api/download/models/456\
?type=Model&format=SafeTensor&size=pruned&fp=fp16"
        );
        // A page link becomes the version's own download link.
        assert_eq!(
            download_url_for(
                "https://civitai.com/models/1?modelVersionId=456",
                456,
                Some("https://civitai.com/api/download/models/456")
            ),
            "https://civitai.com/api/download/models/456"
        );
        assert_eq!(
            download_url_for("https://civitai.red/models/1?modelVersionId=456", 456, None),
            "https://civitai.red/api/download/models/456"
        );
    }

    fn file(name: &str, primary: bool, format: &str, fp: &str) -> VersionFile {
        VersionFile {
            name: Some(name.into()),
            primary: Some(primary),
            file_type: Some("Model".into()),
            metadata: Some(FileMetadata {
                format: Some(format.into()),
                size: Some("full".into()),
                fp: Some(fp.into()),
            }),
        }
    }

    #[test]
    fn filename_follows_the_file_the_link_asks_for() {
        let files = [
            file("model-fp32.safetensors", true, "SafeTensor", "fp32"),
            file("model-fp16.safetensors", false, "SafeTensor", "fp16"),
            file("model.ckpt", false, "PickleTensor", "fp16"),
        ];
        let name =
            |url: &str| pick_file(&files, &FileQuery::from_url(url)).and_then(|f| f.name.clone());
        assert_eq!(
            name("https://civitai.com/api/download/models/1?type=Model&format=SafeTensor&fp=fp16")
                .as_deref(),
            Some("model-fp16.safetensors")
        );
        assert_eq!(
            name("https://civitai.com/api/download/models/1?format=PickleTensor").as_deref(),
            Some("model.ckpt")
        );
        // No choice, or one no file matches: the primary file.
        assert_eq!(
            name("https://civitai.com/api/download/models/1").as_deref(),
            Some("model-fp32.safetensors")
        );
        assert_eq!(
            name("https://civitai.com/api/download/models/1?fp=bf16").as_deref(),
            Some("model-fp32.safetensors")
        );
        // A page link's query never picks a file.
        assert_eq!(
            name("https://civitai.com/models/1?modelVersionId=1&fp=fp16").as_deref(),
            Some("model-fp32.safetensors")
        );
    }

    #[test]
    fn api_errors_say_what_happened() {
        let err = api_error(reqwest::StatusCode::TOO_MANY_REQUESTS, "model 1");
        assert!(err.contains("HTTP 429"), "{err}");
        assert!(err.contains("Wait a minute"), "{err}");
        let err = api_error(reqwest::StatusCode::UNAUTHORIZED, "model version 2");
        assert!(err.contains("HTTP 401"), "{err}");
        assert!(err.contains("API key"), "{err}");
    }

    #[test]
    fn version_links_are_never_expanded() {
        for url in [
            "https://civitai.com/models/1/x?modelVersionId=2",
            "https://civitai.com/api/download/models/2",
        ] {
            let err = expand_lora_url(url).unwrap_err();
            assert!(err.contains("kept as it is"), "{url}: {err}");
        }
    }
}
