use super::job_control::{JobControl, StepError};
use super::local::{
    checksum_mismatch, file_complete_as, file_usable_as, local_file_len, sha256_file_as,
};
use super::probe::{parse_content_range_start, parse_content_range_total};
use crate::providers;
use crate::providers::http::{self, apply_auth, http_status_error, ClientUse};
use reqwest::header::{
    HeaderMap, CONTENT_RANGE, CONTENT_TYPE, ETAG, IF_RANGE, LAST_MODIFIED, RANGE, RETRY_AFTER,
};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tauri::AppHandle;
use tauri_specta::Event;

/// `downloads://progress` event: progress of one file transfer.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
#[serde(rename_all = "camelCase")]
#[tauri_specta(event_name = "downloads://progress")]
pub struct DownloadProgress {
    pub url: String,
    pub dest: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    /// How the transfer stands; anything but `downloading` is the last event for this file.
    pub status: DownloadProgressStatus,
    /// Why it failed; set only when `status` is `failed`.
    pub error: Option<String>,
}

/// Where one file transfer stands, so a pause or cancel never reads as "complete".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum DownloadProgressStatus {
    /// Bytes are still arriving.
    Downloading,
    /// Finished, checked and moved into place.
    Done,
    /// Stopped by Pause; the `.part` is kept so the next attempt resumes.
    Paused,
    /// Stopped by Cancel; the `.part` is deleted.
    Cancelled,
    /// Ended with an error (network, HTTP or a failed check).
    Failed,
}

/// Suffix of the file a download is written to until it passes its checks.
const PART_SUFFIX: &str = ".part";
/// Suffix of the sidecar recording which remote file version a `.part` holds.
const PART_META_SUFFIX: &str = ".part.json";

/// Where an in-flight download of `dest` is written: `<name>.part` next to it.
/// Only the final name ever counts as installed.
pub fn part_path(dest: &Path) -> PathBuf {
    with_name_suffix(dest, PART_SUFFIX)
}

fn part_meta_path(dest: &Path) -> PathBuf {
    with_name_suffix(dest, PART_META_SUFFIX)
}

fn with_name_suffix(dest: &Path, suffix: &str) -> PathBuf {
    let mut name = dest.file_name().map(OsString::from).unwrap_or_default();
    name.push(suffix);
    dest.with_file_name(name)
}

/// What a `.part` holds: the source it came from and the validators to resume it with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PartMeta {
    /// Source URL with provider secrets stripped.
    source: String,
    etag: Option<String>,
    last_modified: Option<String>,
}

impl PartMeta {
    fn from_headers(source: &str, headers: &HeaderMap) -> Self {
        let header = |name| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Self {
            source: source.to_string(),
            etag: header(ETAG),
            last_modified: header(LAST_MODIFIED),
        }
    }

    /// `If-Range` value: a strong ETag, else Last-Modified. `None` means the
    /// partial can't be resumed safely (the server gave no way to tell versions apart).
    fn if_range(&self) -> Option<&str> {
        match self.etag.as_deref() {
            Some(tag) if !tag.starts_with("W/") => Some(tag),
            _ => self.last_modified.as_deref(),
        }
    }
}

fn read_part_meta(dest: &Path) -> Option<PartMeta> {
    let raw = fs::read(part_meta_path(dest)).ok()?;
    serde_json::from_slice(&raw).ok()
}

fn write_part_meta(dest: &Path, meta: &PartMeta) -> io::Result<()> {
    let raw = serde_json::to_vec(meta).map_err(io::Error::other)?;
    fs::write(part_meta_path(dest), raw)
}

/// True when a write failed because the drive (or the user's quota on it) is full.
fn is_disk_full(err: &io::Error) -> bool {
    // Windows' ERROR_DISK_FULL (os error 112) and Unix's ENOSPC both read as StorageFull.
    matches!(
        err.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}

/// What to say when writing the download of `dest` failed. A full drive gets a plain message,
/// and its `.part` is deleted to give the space back (call with the file closed).
fn write_failed(dest: &Path, err: &io::Error) -> String {
    if !is_disk_full(err) {
        return err.to_string();
    }
    discard_part(dest);
    let name = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    format!(
        "Your disk is full, so the download of {name} stopped and its partial file was \
         removed. Free up some space (or move your data folder to a bigger drive in \
         Settings), then press Retry."
    )
}

/// Delete a `.part` and its sidecar so the next attempt starts from zero.
fn discard_part(dest: &Path) {
    let _ = fs::remove_file(part_path(dest));
    let _ = fs::remove_file(part_meta_path(dest));
}

/// The `.part` for `dest` and its length, when it may be resumed: it came from the same
/// source, recorded a validator for `If-Range`, and doesn't already look like an error page.
fn resumable_part(dest: &Path, source: &str) -> Option<(u64, PartMeta)> {
    let part = part_path(dest);
    let len = local_file_len(&part).filter(|n| *n > 0)?;
    let meta = read_part_meta(dest)?;
    if meta.source != source || meta.if_range().is_none() {
        return None;
    }
    // Don't Range-resume over an HTML / corrupt partial - that yields size-correct junk.
    if !file_usable_as(&part, dest) {
        return None;
    }
    Some((len, meta))
}

/// Why one transfer attempt failed.
#[derive(Debug)]
pub(crate) enum TransferError {
    /// The `.part` can't be continued: the server answered 416, started its body at a
    /// different byte, or served a different version of the file. Discard it and start over.
    StalePartial(String),
    /// The network let the transfer down: the connection failed or dropped, a read stalled,
    /// or the server was busy (HTTP 408, 429 or 5xx). The `.part` is kept, so trying again
    /// resumes it.
    Network {
        message: String,
        /// How long the server asked us to wait (`Retry-After`), when it said.
        retry_after: Option<Duration>,
    },
    /// Paused, cancelled, or any other failure: HTTP status, the disk, or failed checks.
    Step(StepError),
}

impl From<TransferError> for StepError {
    fn from(err: TransferError) -> Self {
        match err {
            TransferError::StalePartial(msg) => StepError::Failed(msg),
            TransferError::Network { message, .. } => StepError::Failed(message),
            TransferError::Step(err) => err,
        }
    }
}

/// How a transfer the network broke is tried again. Each try resumes from the `.part`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RetryPolicy {
    /// Tries after the first one. The count starts over whenever a try got further than any
    /// before it, so a long download survives many separate blips.
    pub retries: u32,
    /// Wait before the first retry; it doubles each time, up to `max_delay`.
    pub first_delay: Duration,
    /// Longest wait between tries, also the cap on a server's `Retry-After`.
    pub max_delay: Duration,
}

impl RetryPolicy {
    /// For model and runtime downloads: about two minutes of retries before giving up.
    pub(crate) const DOWNLOADS: Self = Self {
        retries: 6,
        first_delay: Duration::from_secs(2),
        max_delay: Duration::from_secs(60),
    };

    /// No retries: the first network failure is final.
    #[cfg(test)]
    pub(crate) const NEVER: Self = Self {
        retries: 0,
        first_delay: Duration::ZERO,
        max_delay: Duration::ZERO,
    };

    /// Wait before retry number `attempt` (1-based).
    fn delay(&self, attempt: u32) -> Duration {
        let factor = 2u32.saturating_pow(attempt.saturating_sub(1));
        self.first_delay.saturating_mul(factor).min(self.max_delay)
    }
}

/// HTTP statuses that mean "try again later" rather than "no".
fn is_retryable_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::REQUEST_TIMEOUT
            | StatusCode::TOO_MANY_REQUESTS
            | StatusCode::INTERNAL_SERVER_ERROR
            | StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT
    )
}

/// A `Retry-After` given in seconds (the date form is rare and ignored).
fn retry_after(headers: &HeaderMap) -> Option<Duration> {
    header_str(headers, RETRY_AFTER)?
        .trim()
        .parse::<u64>()
        .ok()
        .map(Duration::from_secs)
}

fn network(message: impl Into<String>, retry_after: Option<Duration>) -> TransferError {
    TransferError::Network {
        message: message.into(),
        retry_after,
    }
}

/// Cancel / pause signals and progress reporting for one transfer.
pub(crate) trait TransferHooks {
    /// `Err(Paused)` or `Err(Cancelled)` when the transfer should stop now.
    fn check(&self) -> Result<(), StepError>;
    /// Report byte progress, then the final outcome (any status but `Downloading`).
    fn progress(&mut self, progress: DownloadProgress);
}

/// Hooks backed by the calling job's control and the app's event bus.
struct AppHooks<'a> {
    app: &'a AppHandle,
    control: JobControl,
}

impl TransferHooks for AppHooks<'_> {
    fn check(&self) -> Result<(), StepError> {
        self.control.check()
    }

    fn progress(&mut self, progress: DownloadProgress) {
        let _ = progress.emit(self.app);
    }
}

/// Download `url` to `dest` via `<dest>.part`, with optional SHA-256 verify.
///
/// The final name only appears once the size (and hash, when given) checks pass. A paused
/// or dropped transfer keeps its `.part` and resumes with `Range` + `If-Range`; a cancelled
/// one deletes it. `url` may be a provider page URL (CivitAI model page, etc.).
///
/// Pause and cancel come from the calling thread's job control (see
/// [`super::current_control`]).
///
/// A model file (one inside the models folder) is then recorded in the install ledger,
/// which is the only way it comes to count as installed.
///
/// # Errors
/// [`StepError::Paused`] / [`StepError::Cancelled`] when the job is stopped, and
/// [`StepError::Failed`] for network / HTTP failures, failed size, content or checksum
/// checks, and a ledger write that failed.
pub fn download_file(
    app: &AppHandle,
    url: &str,
    dest: &Path,
    expected_sha256: Option<&str>,
) -> Result<(), StepError> {
    let control = super::current_control();
    control.check()?;
    super::controls::sync_provider_tokens(app);
    let download_url = super::probe::resolve_download_url(url)?;
    let client = http::client(ClientUse::Transfer)?;
    fetch_to(
        &client,
        url,
        &download_url,
        dest,
        expected_sha256,
        &mut AppHooks { app, control },
        RetryPolicy::DOWNLOADS,
    )?;
    // Only reached after the `.part` passed its checks and was renamed into place.
    crate::model_assets::record_download(app, url, dest, expected_sha256)?;
    Ok(())
}

/// True when `dest` already holds the finished download of `url`, so it can be skipped:
/// complete on disk, the remote size is known and equal, and the hash (when given) matches.
/// Probes the network only when the file exists. A file that fails its hash is deleted.
pub fn already_downloaded(url: &str, dest: &Path, expected_sha256: Option<&str>) -> bool {
    if !dest.is_file() {
        return false;
    }
    let remote = super::probe::remote_content_length(url).ok().flatten();
    super::local::finished_file_matches(dest, remote, expected_sha256)
}

/// [`download_file`] without the app: `source_url` identifies the file for resume,
/// `url` is the resolved HTTP URL. A stale partial is discarded and fetched again once. A
/// network failure is tried again per `retry`, resuming from the `.part`; pause and cancel
/// still work while it waits.
pub(crate) fn fetch_to(
    client: &reqwest::blocking::Client,
    source_url: &str,
    url: &str,
    dest: &Path,
    expected_sha256: Option<&str>,
    hooks: &mut dyn TransferHooks,
    retry: RetryPolicy,
) -> Result<(), StepError> {
    let mut allow_resume = true;
    let mut restarted = false;
    let mut failures = 0u32;
    let mut furthest = local_file_len(&part_path(dest)).unwrap_or(0);
    loop {
        match fetch_once(
            client,
            source_url,
            url,
            dest,
            expected_sha256,
            hooks,
            allow_resume,
        ) {
            Err(TransferError::StalePartial(reason)) if !restarted => {
                log::info!(
                    "download: restarting {} from zero ({reason})",
                    dest.display()
                );
                discard_part(dest);
                restarted = true;
                allow_resume = false;
            }
            Err(TransferError::Network {
                message,
                retry_after,
            }) => {
                let reached = local_file_len(&part_path(dest)).unwrap_or(0);
                if reached > furthest {
                    furthest = reached;
                    failures = 0;
                }
                failures += 1;
                let shown = providers::redact(&message);
                if failures > retry.retries {
                    hooks.progress(DownloadProgress {
                        url: providers::redact(url),
                        dest: dest.display().to_string(),
                        downloaded: reached,
                        total: None,
                        status: DownloadProgressStatus::Failed,
                        error: Some(shown),
                    });
                    return Err(StepError::Failed(message));
                }
                let wait = retry_after
                    .unwrap_or_else(|| retry.delay(failures))
                    .min(retry.max_delay);
                log::warn!(
                    "download: {shown}; trying again in {}s ({failures}/{})",
                    wait.as_secs(),
                    retry.retries
                );
                wait_before_retry(hooks, dest, url, reached, wait)?;
                allow_resume = true;
            }
            other => return other.map_err(StepError::from),
        }
    }
}

/// Sleep `wait` before trying again, checking for pause and cancel as a transfer does. A
/// cancel deletes the `.part`; a pause keeps it.
fn wait_before_retry(
    hooks: &mut dyn TransferHooks,
    dest: &Path,
    url: &str,
    downloaded: u64,
    wait: Duration,
) -> Result<(), StepError> {
    let until = Instant::now() + wait;
    loop {
        if let Err(stop) = hooks.check() {
            let status = if stop == StepError::Cancelled {
                discard_part(dest);
                DownloadProgressStatus::Cancelled
            } else {
                DownloadProgressStatus::Paused
            };
            hooks.progress(DownloadProgress {
                url: providers::redact(url),
                dest: dest.display().to_string(),
                downloaded,
                total: None,
                status,
                error: None,
            });
            return Err(stop);
        }
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        std::thread::sleep(left.min(Duration::from_millis(200)));
    }
}

fn failed(msg: impl Into<String>) -> TransferError {
    TransferError::Step(StepError::Failed(msg.into()))
}

fn fetch_once(
    client: &reqwest::blocking::Client,
    source_url: &str,
    url: &str,
    dest: &Path,
    expected_sha256: Option<&str>,
    hooks: &mut dyn TransferHooks,
    allow_resume: bool,
) -> Result<(), TransferError> {
    use TransferError::StalePartial;

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| failed(write_failed(dest, &e)))?;
    }
    let part = part_path(dest);
    let source = providers::sanitize_url_for_storage(source_url);

    let resume = if allow_resume {
        resumable_part(dest, &source)
    } else {
        None
    };
    if resume.is_none() {
        discard_part(dest);
    }
    let existing = resume.as_ref().map_or(0, |(len, _)| *len);

    let mut request = apply_auth(client.get(url), url);
    if let Some((len, meta)) = &resume {
        request = request.header(RANGE, format!("bytes={len}-"));
        if let Some(validator) = meta.if_range() {
            request = request.header(IF_RANGE, validator);
        }
    }
    let mut response = request.send().map_err(|e| {
        if e.is_builder() {
            failed(e.to_string())
        } else {
            // Couldn't connect, or the connection dropped / timed out before a reply.
            network(e.to_string(), None)
        }
    })?;
    let status = response.status();

    let mut transfer = Transfer {
        hooks,
        url,
        dest,
        downloaded: existing,
        total: None,
        streamed_hash: None,
    };

    if status == StatusCode::RANGE_NOT_SATISFIABLE {
        if resume.is_none() {
            return Err(failed(http_status_error(status, url)));
        }
        let total = parse_content_range_total(header_str(response.headers(), CONTENT_RANGE));
        if total == Some(existing) {
            // The part already holds every byte (e.g. the app closed before the rename).
            transfer.total = total;
            return transfer.finish(expected_sha256);
        }
        return Err(StalePartial(format!(
            "server rejected resume: HTTP {status}"
        )));
    }

    if !status.is_success() {
        let message = http_status_error(status, url);
        return Err(if is_retryable_status(status) {
            network(message, retry_after(response.headers()))
        } else {
            failed(message)
        });
    }

    // HF (and others) often return 200 text/html for login / gate pages.
    if status == StatusCode::OK {
        if let Some(ct) = header_str(response.headers(), CONTENT_TYPE) {
            if ct.to_ascii_lowercase().contains("text/html") {
                return Err(failed(format!(
                    "download returned HTML instead of model weights (auth/gate page?). URL: {url}"
                )));
            }
        }
    }

    let mut file = if status == StatusCode::PARTIAL_CONTENT {
        let Some((_, meta)) = &resume else {
            return Err(failed(format!(
                "server sent a partial response to a full request. URL: {url}"
            )));
        };
        let range = header_str(response.headers(), CONTENT_RANGE);
        let start = parse_content_range_start(range);
        if start != Some(existing) {
            return Err(StalePartial(format!(
                "server resumed at byte {start:?}, expected {existing}"
            )));
        }
        // Servers that ignore If-Range still reveal a changed file through its ETag.
        let served = PartMeta::from_headers(&source, response.headers());
        if served.etag.is_some() && meta.etag.is_some() && served.etag != meta.etag {
            return Err(StalePartial("file changed upstream (ETag differs)".into()));
        }
        transfer.total = parse_content_range_total(range)
            .or_else(|| response.content_length().map(|n| existing + n));
        OpenOptions::new()
            .append(true)
            .open(&part)
            .map_err(|e| failed(write_failed(dest, &e)))?
    } else {
        // Fresh download, or the server sent the whole file because it changed
        // (If-Range mismatch) or ignores ranges: start from zero.
        transfer.downloaded = 0;
        transfer.total = response.content_length();
        // Every byte passes through here, so hash it on the way instead of reading the
        // whole file again once it is done.
        transfer.streamed_hash = expected_sha256.map(|_| Sha256::new());
        let file = File::create(&part).map_err(|e| failed(write_failed(dest, &e)))?;
        if let Err(e) = write_part_meta(dest, &PartMeta::from_headers(&source, response.headers()))
        {
            drop(file);
            return Err(failed(write_failed(dest, &e)));
        }
        file
    };

    let mut buf = [0u8; 64 * 1024];
    let mut last_emit = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);
    loop {
        if let Err(stop) = transfer.hooks.check() {
            drop(file);
            // Pause keeps the part for resume; cancel means the user gave up on it.
            let status = if stop == StepError::Cancelled {
                discard_part(dest);
                DownloadProgressStatus::Cancelled
            } else {
                DownloadProgressStatus::Paused
            };
            transfer.emit(status, None);
            return Err(TransferError::Step(stop));
        }
        // A dropped or stalled connection keeps the part, so the retry resumes it.
        let n = match response.read(&mut buf) {
            Ok(n) => n,
            Err(e) => return Err(network(e.to_string(), None)),
        };
        if n == 0 {
            break;
        }
        if let Err(e) = file.write_all(&buf[..n]) {
            // Closed first: Windows can't delete a file that is still open.
            drop(file);
            return Err(transfer.fail(write_failed(dest, &e)));
        }
        if let Some(hasher) = transfer.streamed_hash.as_mut() {
            hasher.update(&buf[..n]);
        }
        transfer.downloaded += n as u64;

        if last_emit.elapsed() >= Duration::from_millis(300) {
            transfer.emit(DownloadProgressStatus::Downloading, None);
            last_emit = Instant::now();
        }
    }
    let synced = file.sync_all();
    drop(file);
    if let Err(e) = synced {
        return Err(transfer.fail(write_failed(dest, &e)));
    }
    transfer.finish(expected_sha256)
}

fn header_str(headers: &HeaderMap, name: reqwest::header::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// One file's transfer state, for progress events and the final checks.
struct Transfer<'a> {
    hooks: &'a mut dyn TransferHooks,
    url: &'a str,
    dest: &'a Path,
    downloaded: u64,
    total: Option<u64>,
    /// SHA-256 of every byte written, while a checked download runs from byte 0. `None` for
    /// a resumed one: its earlier bytes were never seen, so the finished file is read again.
    streamed_hash: Option<Sha256>,
}

impl Transfer<'_> {
    fn emit(&mut self, status: DownloadProgressStatus, error: Option<String>) {
        self.hooks.progress(DownloadProgress {
            url: self.url.into(),
            dest: self.dest.display().to_string(),
            downloaded: self.downloaded,
            total: self.total,
            status,
            error,
        });
    }

    /// Report a terminal error and return it.
    fn fail(&mut self, err: String) -> TransferError {
        self.emit(DownloadProgressStatus::Failed, Some(err.clone()));
        failed(err)
    }

    /// Check the finished `.part` (size, content, hash) and rename it into place.
    fn finish(mut self, expected_sha256: Option<&str>) -> Result<(), TransferError> {
        let url = self.url;
        let dest = self.dest;
        let part = part_path(dest);
        let on_disk = local_file_len(&part).unwrap_or(0);

        // Interrupted transfers leave a valid header with a short payload.
        if let Some(expected) = self.total {
            if on_disk != expected {
                if on_disk > expected {
                    discard_part(dest);
                }
                return Err(self.fail(format!(
                    "download incomplete: got {on_disk} bytes, expected {expected}. URL: {url}"
                )));
            }
        }

        if !file_usable_as(&part, dest) {
            discard_part(dest);
            return Err(self.fail(format!(
                "downloaded file is not valid model weights (got HTML or corrupt data). URL: {url}"
            )));
        }

        if self.total.is_none() && !file_complete_as(&part, dest) {
            return Err(self.fail(format!(
                "download incomplete (truncated weights). URL: {url}"
            )));
        }

        if let Some(expected) = expected_sha256 {
            let actual = match self.streamed_hash.take() {
                // Trusted only while the file holds exactly the bytes that were hashed.
                Some(hasher) if on_disk == self.downloaded => format!("{:x}", hasher.finalize()),
                // Reports to the step as it reads, so it shows "Checking…", not a frozen 100%.
                _ => sha256_file_as(&part, dest).map_err(|e| self.fail(e))?,
            };
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                // Never keep (or later trust) a file that failed its hash.
                discard_part(dest);
                let name = dest
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                return Err(self.fail(checksum_mismatch(&name, expected, &actual)));
            }
        }

        fs::rename(&part, dest).map_err(|e| {
            self.fail(format!(
                "could not move finished download into place ({}): {e}",
                dest.display()
            ))
        })?;
        let _ = fs::remove_file(part_meta_path(dest));
        self.downloaded = on_disk;
        self.emit(DownloadProgressStatus::Done, None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::{BufRead, BufReader};
    use std::net::{TcpListener, TcpStream};
    use std::sync::{Arc, Mutex};

    /// What the fake server serves, and how it treats ranged requests.
    struct ServerState {
        body: Vec<u8>,
        etag: String,
        /// When false, act like a server that ignores `If-Range`.
        honor_if_range: bool,
        /// Answer every ranged request with 416.
        always_416: bool,
        /// Claim a different first byte in `Content-Range` than was asked for.
        wrong_range_start: bool,
        /// Answer this many more requests with 503 + `Retry-After: 0`.
        busy_left: u32,
        /// Cut this many more replies off after `drop_after` body bytes.
        drops_left: u32,
        drop_after: usize,
        /// `(Range, If-Range)` headers of each request received.
        requests: Vec<(Option<String>, Option<String>)>,
    }

    struct TestServer {
        base: String,
        state: Arc<Mutex<ServerState>>,
    }

    impl TestServer {
        fn start(body: Vec<u8>, etag: &str) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let state = Arc::new(Mutex::new(ServerState {
                body,
                etag: format!("\"{etag}\""),
                honor_if_range: true,
                always_416: false,
                wrong_range_start: false,
                busy_left: 0,
                drops_left: 0,
                drop_after: 0,
                requests: Vec::new(),
            }));
            let shared = state.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let _ = serve(stream, &shared);
                }
            });
            Self { base, state }
        }

        fn url(&self, path: &str) -> String {
            format!("{}/{path}", self.base)
        }

        fn requests(&self) -> Vec<(Option<String>, Option<String>)> {
            self.state.lock().unwrap().requests.clone()
        }
    }

    fn serve(stream: TcpStream, state: &Mutex<ServerState>) -> std::io::Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut request_line = String::new();
        reader.read_line(&mut request_line)?;
        let mut range = None;
        let mut if_range = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                let value = Some(value.trim().to_string());
                match name.trim().to_ascii_lowercase().as_str() {
                    "range" => range = value,
                    "if-range" => if_range = value,
                    _ => {}
                }
            }
        }

        let (head, mut body) = {
            let mut s = state.lock().unwrap();
            s.requests.push((range.clone(), if_range.clone()));
            if s.busy_left > 0 {
                s.busy_left -= 1;
                (
                    "HTTP/1.1 503 Service Unavailable\r\nRetry-After: 0\r\nContent-Length: 0\r\n"
                        .to_string(),
                    Vec::new(),
                )
            } else if request_line.contains("/missing") {
                (
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n".to_string(),
                    Vec::new(),
                )
            } else {
                let len = s.body.len() as u64;
                let start = range
                    .as_deref()
                    .and_then(|r| r.strip_prefix("bytes="))
                    .and_then(|r| r.trim_end_matches('-').parse::<u64>().ok());
                let validator_ok =
                    !s.honor_if_range || if_range.as_deref().is_none_or(|v| v == s.etag);
                match start {
                    Some(start) if validator_ok && (s.always_416 || start >= len) => (
                        format!(
                            "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\n"
                        ),
                        Vec::new(),
                    ),
                    Some(start) if validator_ok => {
                        let claimed = if s.wrong_range_start { 0 } else { start };
                        (
                            format!(
                                "HTTP/1.1 206 Partial Content\r\nETag: {}\r\nContent-Range: bytes {claimed}-{}/{len}\r\nContent-Length: {}\r\n",
                                s.etag,
                                len - 1,
                                len - start
                            ),
                            s.body[start as usize..].to_vec(),
                        )
                    }
                    _ => (
                        format!(
                            "HTTP/1.1 200 OK\r\nETag: {}\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\n",
                            s.etag
                        ),
                        s.body.clone(),
                    ),
                }
            }
        };
        {
            let mut s = state.lock().unwrap();
            if s.drops_left > 0 && body.len() > s.drop_after {
                // The headers promise the whole body; the connection then drops mid-way.
                s.drops_left -= 1;
                body.truncate(s.drop_after);
            }
        }
        let mut stream = stream;
        stream.write_all(head.as_bytes())?;
        stream.write_all(b"Connection: close\r\n\r\n")?;
        stream.write_all(&body)?;
        stream.flush()
    }

    /// Records progress; stops with `reason` once `check` has been asked `stop_after` times.
    struct TestHooks {
        stop_after: Option<usize>,
        reason: StepError,
        asked: Cell<usize>,
        events: Vec<DownloadProgress>,
    }

    impl TestHooks {
        fn new() -> Self {
            Self {
                stop_after: None,
                reason: StepError::Paused,
                asked: Cell::new(0),
                events: Vec::new(),
            }
        }

        fn stopping(reason: StepError, after: usize) -> Self {
            Self {
                stop_after: Some(after),
                reason,
                ..Self::new()
            }
        }
    }

    impl TransferHooks for TestHooks {
        fn check(&self) -> Result<(), StepError> {
            let asked = self.asked.get() + 1;
            self.asked.set(asked);
            match self.stop_after {
                Some(limit) if asked > limit => Err(self.reason.clone()),
                _ => Ok(()),
            }
        }

        fn progress(&mut self, progress: DownloadProgress) {
            self.events.push(progress);
        }
    }

    /// Non-text bytes so the error-page sniff never mistakes the body for a page.
    fn body(len: usize, seed: u8) -> Vec<u8> {
        (0..len)
            .map(|i| (i % 251) as u8 ^ seed)
            .map(|b| {
                if b == b'<' || b == b'{' || b == b'[' {
                    0
                } else {
                    b
                }
            })
            .collect()
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ogs-transfer-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn client() -> reqwest::blocking::Client {
        http::client(ClientUse::Transfer).unwrap()
    }

    fn fetch(
        url: &str,
        dest: &Path,
        sha: Option<&str>,
        hooks: &mut TestHooks,
    ) -> Result<(), StepError> {
        fetch_to(&client(), url, url, dest, sha, hooks, RetryPolicy::NEVER)
    }

    /// Retries without real waits.
    const QUICK_RETRY: RetryPolicy = RetryPolicy {
        retries: 3,
        first_delay: Duration::from_millis(1),
        max_delay: Duration::from_millis(5),
    };

    /// Leave a paused `.part` holding the first chunks of `url`.
    fn pause_partway(url: &str, dest: &Path) -> u64 {
        let mut hooks = TestHooks::stopping(StepError::Paused, 2);
        let err = fetch(url, dest, None, &mut hooks).unwrap_err();
        assert_eq!(err, StepError::Paused);
        let last = hooks.events.last().unwrap();
        assert_eq!(
            last.status,
            DownloadProgressStatus::Paused,
            "a pause is not done"
        );
        assert_eq!(last.error, None);
        let len = local_file_len(&part_path(dest)).unwrap();
        assert!(len > 0, "pause should leave a partial");
        len
    }

    const SIZE: usize = 4 * 1024 * 1024;

    #[test]
    fn downloads_through_part_file_and_renames() {
        let server = TestServer::start(body(SIZE, 1), "v1");
        let dir = temp_dir("plain");
        let dest = dir.join("model.bin");
        let mut hooks = TestHooks::new();
        fetch(&server.url("model.bin"), &dest, None, &mut hooks).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body(SIZE, 1));
        let (last, earlier) = hooks.events.split_last().unwrap();
        assert_eq!(last.status, DownloadProgressStatus::Done);
        assert_eq!(last.downloaded, SIZE as u64);
        assert!(earlier
            .iter()
            .all(|e| e.status == DownloadProgressStatus::Downloading));
        assert!(!part_path(&dest).exists());
        assert!(!part_meta_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancel_mid_download_never_creates_final_file() {
        let server = TestServer::start(body(SIZE, 2), "v1");
        let dir = temp_dir("cancel");
        let dest = dir.join("model.bin");
        let mut hooks = TestHooks::stopping(StepError::Cancelled, 2);
        let err = fetch(&server.url("model.bin"), &dest, None, &mut hooks).unwrap_err();
        assert_eq!(err, StepError::Cancelled);
        assert!(
            !dest.exists(),
            "a cancelled download must not count as installed"
        );
        assert!(!part_path(&dest).exists(), "cancel discards the partial");
        assert!(!part_meta_path(&dest).exists());
        let last = hooks.events.last().unwrap();
        assert_eq!(last.status, DownloadProgressStatus::Cancelled);
        assert_eq!(last.error, None, "a cancel is not an error");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pause_keeps_part_and_resumes_with_if_range() {
        let server = TestServer::start(body(SIZE, 3), "v1");
        let dir = temp_dir("resume");
        let dest = dir.join("model.bin");
        let url = server.url("model.bin");
        let partial = pause_partway(&url, &dest);
        assert!(
            !dest.exists(),
            "a paused download must not count as installed"
        );

        fetch(&url, &dest, None, &mut TestHooks::new()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body(SIZE, 3));
        let requests = server.requests();
        let (range, if_range) = requests.last().unwrap();
        assert_eq!(range.as_deref(), Some(format!("bytes={partial}-").as_str()));
        assert_eq!(if_range.as_deref(), Some("\"v1\""));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_with_changed_etag_restarts_from_zero() {
        let server = TestServer::start(body(SIZE, 4), "v1");
        let dir = temp_dir("etag");
        let dest = dir.join("model.bin");
        let url = server.url("model.bin");
        pause_partway(&url, &dest);

        // Upstream re-upload: bigger file, new ETag. If-Range makes the server send all of it.
        let new_body = body(SIZE + 1234, 5);
        {
            let mut s = server.state.lock().unwrap();
            s.body = new_body.clone();
            s.etag = "\"v2\"".into();
        }
        fetch(&url, &dest, None, &mut TestHooks::new()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), new_body, "no old head + new tail");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_against_server_ignoring_if_range_detects_changed_etag() {
        let server = TestServer::start(body(SIZE, 6), "v1");
        let dir = temp_dir("etag-ignored");
        let dest = dir.join("model.bin");
        let url = server.url("model.bin");
        pause_partway(&url, &dest);

        let new_body = body(SIZE + 99, 7);
        {
            let mut s = server.state.lock().unwrap();
            s.body = new_body.clone();
            s.etag = "\"v2\"".into();
            s.honor_if_range = false;
        }
        fetch(&url, &dest, None, &mut TestHooks::new()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), new_body);
        // The 206 for the stale partial was rejected, then a full request followed.
        let requests = server.requests();
        assert!(requests[requests.len() - 2].0.is_some());
        assert_eq!(requests.last().unwrap().0, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn resume_with_wrong_content_range_start_restarts() {
        let server = TestServer::start(body(SIZE, 8), "v1");
        let dir = temp_dir("range-start");
        let dest = dir.join("model.bin");
        let url = server.url("model.bin");
        pause_partway(&url, &dest);
        server.state.lock().unwrap().wrong_range_start = true;
        fetch(&url, &dest, None, &mut TestHooks::new()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body(SIZE, 8));
        assert_eq!(server.requests().last().unwrap().0, None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_from_another_source_is_not_resumed() {
        let server = TestServer::start(body(SIZE, 9), "v1");
        let dir = temp_dir("other-source");
        let dest = dir.join("model.bin");
        pause_partway(&server.url("a/model.bin"), &dest);
        fetch(
            &server.url("b/model.bin"),
            &dest,
            None,
            &mut TestHooks::new(),
        )
        .unwrap();
        assert_eq!(server.requests().last().unwrap().0, None);
        assert_eq!(fs::read(&dest).unwrap(), body(SIZE, 9));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_416_discards_partial_and_restarts() {
        let server = TestServer::start(body(SIZE, 10), "v1");
        let dir = temp_dir("416");
        let dest = dir.join("model.bin");
        let url = server.url("model.bin");
        pause_partway(&url, &dest);
        server.state.lock().unwrap().always_416 = true;
        fetch(&url, &dest, None, &mut TestHooks::new()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body(SIZE, 10));
        let requests = server.requests();
        assert!(requests[requests.len() - 2].0.is_some(), "resume was tried");
        assert_eq!(requests.last().unwrap().0, None, "then a full download");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn http_416_on_complete_part_finishes_without_refetch() {
        let full = body(SIZE, 11);
        let server = TestServer::start(full.clone(), "v1");
        let dir = temp_dir("416-complete");
        let dest = dir.join("model.bin");
        let url = server.url("model.bin");
        // A part that already holds every byte (app closed before the rename).
        fs::write(part_path(&dest), &full).unwrap();
        write_part_meta(
            &dest,
            &PartMeta {
                source: url.clone(),
                etag: Some("\"v1\"".into()),
                last_modified: None,
            },
        )
        .unwrap();
        fetch(&url, &dest, None, &mut TestHooks::new()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), full);
        assert_eq!(server.requests().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn error_text_containing_416_is_not_treated_as_range_error() {
        let server = TestServer::start(body(64, 12), "v1");
        let dir = temp_dir("not-416");
        let dest = dir.join("model.bin");
        let err = fetch(
            &server.url("missing/416.bin"),
            &dest,
            None,
            &mut TestHooks::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("404"), "{err}");
        assert_eq!(server.requests().len(), 1, "no retry for a plain 404");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn checksum_mismatch_deletes_the_download() {
        let server = TestServer::start(body(SIZE, 13), "v1");
        let dir = temp_dir("sha");
        let dest = dir.join("model.bin");
        let wrong = "0".repeat(64);
        let err = fetch(
            &server.url("model.bin"),
            &dest,
            Some(&wrong),
            &mut TestHooks::new(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.starts_with("model.bin doesn't match"), "{err}");
        assert!(err.contains("checksum mismatch"), "{err}");
        assert!(err.contains("so the download was deleted"), "{err}");
        assert!(err.contains("changed at its source"), "{err}");
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
        assert!(!part_meta_path(&dest).exists(), "nothing left to resume");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn checksum_match_installs_the_file() {
        let full = body(SIZE, 14);
        let server = TestServer::start(full.clone(), "v1");
        let dir = temp_dir("sha-ok");
        let dest = dir.join("model.bin");
        let src = dir.join("expected.bin");
        fs::write(&src, &full).unwrap();
        let sha = super::super::local::sha256_file(&src).unwrap();
        fetch(
            &server.url("model.bin"),
            &dest,
            Some(&sha),
            &mut TestHooks::new(),
        )
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), full);
        let _ = fs::remove_dir_all(&dir);
    }

    /// Every hash-check report heard while `f` runs on this thread.
    fn check_reports(f: impl FnOnce()) -> Vec<Option<crate::download::FileCheckProgress>> {
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let sink = heard.clone();
        crate::download::with_check_reporter(move |p| sink.borrow_mut().push(p.cloned()), f);
        let heard = heard.borrow().clone();
        heard
    }

    #[test]
    fn a_fresh_download_is_hashed_as_it_arrives_not_read_again() {
        let full = body(SIZE, 15);
        let server = TestServer::start(full.clone(), "v1");
        let dir = temp_dir("sha-streamed");
        let dest = dir.join("model.bin");
        let sha = format!("{:x}", Sha256::digest(&full));
        let heard = check_reports(|| {
            fetch(
                &server.url("model.bin"),
                &dest,
                Some(&sha),
                &mut TestHooks::new(),
            )
            .unwrap();
        });
        assert_eq!(fs::read(&dest).unwrap(), full);
        assert!(heard.is_empty(), "no second read: {heard:?}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_resumed_download_shows_its_check_until_it_ends() {
        let full = body(SIZE, 16);
        let server = TestServer::start(full.clone(), "v1");
        let dir = temp_dir("sha-resumed");
        let dest = dir.join("model.bin");
        let url = server.url("model.bin");
        let sha = format!("{:x}", Sha256::digest(&full));
        pause_partway(&url, &dest);
        let heard = check_reports(|| {
            fetch(&url, &dest, Some(&sha), &mut TestHooks::new()).unwrap();
        });
        assert_eq!(fs::read(&dest).unwrap(), full);
        // The bytes from before the pause were never seen, so the whole file is read again,
        // counting up to its size, and then the check says it ended.
        let (last, checks) = heard.split_last().unwrap();
        assert_eq!(*last, None);
        let checked: Vec<u64> = checks.iter().map(|p| p.as_ref().unwrap().checked).collect();
        assert_eq!(checked.first(), Some(&0));
        assert_eq!(checked.last(), Some(&(SIZE as u64)));
        assert!(checked.windows(2).all(|w| w[0] < w[1]), "{checked:?}");
        let p = checks[0].as_ref().unwrap();
        // Named as the file the user knows, not its `.part`.
        assert_eq!((p.file.as_str(), p.size), ("model.bin", SIZE as u64));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn error_page_body_is_rejected() {
        let server = TestServer::start(b"{\"error\":\"Access denied\"}".to_vec(), "v1");
        let dir = temp_dir("error-body");
        let dest = dir.join("model.pth");
        let mut hooks = TestHooks::new();
        let err = fetch(&server.url("model.pth"), &dest, None, &mut hooks)
            .unwrap_err()
            .to_string();
        assert!(err.contains("not valid model weights"), "{err}");
        let last = hooks.events.last().unwrap();
        assert_eq!(last.status, DownloadProgressStatus::Failed);
        assert_eq!(last.error.as_deref(), Some(err.as_str()));
        assert!(!dest.exists());
        assert!(!part_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn part_paths_sit_next_to_dest() {
        let dest = Path::new("models").join("loras").join("x.safetensors");
        assert_eq!(
            part_path(&dest),
            Path::new("models").join("loras").join("x.safetensors.part")
        );
        assert_eq!(
            part_meta_path(&dest),
            Path::new("models")
                .join("loras")
                .join("x.safetensors.part.json")
        );
    }

    fn retry_fetch(url: &str, dest: &Path, hooks: &mut TestHooks) -> Result<(), StepError> {
        fetch_to(&client(), url, url, dest, None, hooks, QUICK_RETRY)
    }

    #[test]
    fn a_dropped_connection_is_retried_and_resumes() {
        let server = TestServer::start(body(SIZE, 20), "v1");
        {
            let mut s = server.state.lock().unwrap();
            s.drops_left = 2;
            s.drop_after = 256 * 1024;
        }
        let dir = temp_dir("drop");
        let dest = dir.join("model.bin");
        let mut hooks = TestHooks::new();
        retry_fetch(&server.url("model.bin"), &dest, &mut hooks).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body(SIZE, 20));
        let requests = server.requests();
        assert_eq!(requests.len(), 3, "two drops, then the rest");
        assert_eq!(requests[0].0, None);
        assert_eq!(requests[1].0.as_deref(), Some("bytes=262144-"), "resumed");
        assert_eq!(requests[2].0.as_deref(), Some("bytes=524288-"), "resumed");
        assert!(
            hooks
                .events
                .iter()
                .all(|e| e.status != DownloadProgressStatus::Failed),
            "a retried blip never reads as failed"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_busy_server_is_retried_then_the_download_fails() {
        let server = TestServer::start(body(1024, 21), "v1");
        server.state.lock().unwrap().busy_left = 2;
        let dir = temp_dir("busy-ok");
        let dest = dir.join("model.bin");
        retry_fetch(&server.url("model.bin"), &dest, &mut TestHooks::new()).unwrap();
        assert_eq!(fs::read(&dest).unwrap(), body(1024, 21));
        assert_eq!(server.requests().len(), 3);

        server.state.lock().unwrap().busy_left = 100;
        let dest = dir.join("other.bin");
        let mut hooks = TestHooks::new();
        let err = retry_fetch(&server.url("other.bin"), &dest, &mut hooks).unwrap_err();
        assert!(
            matches!(&err, StepError::Failed(m) if m.contains("503")),
            "{err:?}"
        );
        assert_eq!(server.requests().len(), 3 + 4, "one try and three retries");
        let last = hooks.events.last().unwrap();
        assert_eq!(last.status, DownloadProgressStatus::Failed);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_file_is_not_retried() {
        let server = TestServer::start(body(1024, 22), "v1");
        let dir = temp_dir("missing");
        let dest = dir.join("model.bin");
        let err = retry_fetch(&server.url("missing"), &dest, &mut TestHooks::new()).unwrap_err();
        assert!(matches!(err, StepError::Failed(_)));
        assert_eq!(server.requests().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pause_or_cancel_while_waiting_to_retry_stops_at_once() {
        let dir = temp_dir("retry-wait");
        let dest = dir.join("model.bin");
        for (stop, kept, status) in [
            (StepError::Paused, true, DownloadProgressStatus::Paused),
            (
                StepError::Cancelled,
                false,
                DownloadProgressStatus::Cancelled,
            ),
        ] {
            fs::write(part_path(&dest), b"partial").unwrap();
            let mut hooks = TestHooks::stopping(stop.clone(), 0);
            let started = Instant::now();
            let err = wait_before_retry(
                &mut hooks,
                &dest,
                "http://x/model.bin",
                7,
                Duration::from_secs(30),
            )
            .unwrap_err();
            assert_eq!(err, stop);
            assert!(
                started.elapsed() < Duration::from_secs(5),
                "didn't sit out the wait"
            );
            assert_eq!(part_path(&dest).exists(), kept);
            let last = hooks.events.last().unwrap();
            assert_eq!((last.status, last.downloaded), (status, 7));
        }
        // Nothing asked: it waits the time out and carries on.
        let mut hooks = TestHooks::new();
        wait_before_retry(&mut hooks, &dest, "u", 0, Duration::from_millis(5)).unwrap();
        assert!(hooks.events.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retry_waits_double_up_to_the_cap() {
        let p = RetryPolicy {
            retries: 6,
            first_delay: Duration::from_secs(2),
            max_delay: Duration::from_secs(10),
        };
        let waits: Vec<u64> = (1..=5).map(|n| p.delay(n).as_secs()).collect();
        assert_eq!(waits, [2, 4, 8, 10, 10]);
        assert!(is_retryable_status(StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(StatusCode::BAD_GATEWAY));
        assert!(!is_retryable_status(StatusCode::NOT_FOUND));
        assert!(!is_retryable_status(StatusCode::UNAUTHORIZED));
    }

    #[test]
    fn a_full_disk_gives_a_plain_message_and_frees_the_part() {
        let dir = temp_dir("disk-full");
        let dest = dir.join("flux.safetensors");
        fs::write(part_path(&dest), b"partial").unwrap();
        fs::write(part_meta_path(&dest), b"{}").unwrap();

        let full = io::Error::from(io::ErrorKind::StorageFull);
        let msg = write_failed(&dest, &full);
        assert!(msg.contains("disk is full"), "{msg}");
        assert!(msg.contains("flux.safetensors"), "{msg}");
        assert!(!msg.contains("os error"), "{msg}");
        assert!(!part_path(&dest).exists());
        assert!(!part_meta_path(&dest).exists());

        // Any other write error is passed on, and the partial stays for a resume.
        fs::write(part_path(&dest), b"partial").unwrap();
        let other = io::Error::from(io::ErrorKind::PermissionDenied);
        assert_eq!(write_failed(&dest, &other), other.to_string());
        assert!(part_path(&dest).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn windows_disk_full_errors_count_as_full() {
        // ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL.
        assert!(is_disk_full(&io::Error::from_raw_os_error(112)));
        assert!(is_disk_full(&io::Error::from_raw_os_error(39)));
        assert!(!is_disk_full(&io::Error::from_raw_os_error(5)));
    }
}
