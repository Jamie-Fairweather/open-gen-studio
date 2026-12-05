use super::check_progress::{self, FileCheckProgress};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::time::{Duration, Instant};

/// How often a running hash check reports how far it is: as often as download progress.
pub(crate) const CHECK_PROGRESS_INTERVAL: Duration = Duration::from_millis(300);

/// How many leading bytes the error-page sniff reads. Enough to get past a BOM,
/// leading whitespace and an XML prolog, and to see that a body is plain text.
const SNIFF_LEN: usize = 512;

/// Extensions whose real contents are text, so a JSON / XML body is not an error page there.
const TEXT_EXTENSIONS: &[&str] = &[
    "json", "txt", "py", "xml", "yaml", "yml", "md", "csv", "toml", "jinja", "cfg", "ini",
];

/// Size of a local file, or `None` when it does not exist.
pub fn local_file_len(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|m| m.len())
}

/// True when `path` looks like real weights (not an HTML / XML / JSON error page), judging
/// its contents by `name`'s extension, e.g. `model.safetensors.part` checked as
/// `model.safetensors`. Size-only skip is unsafe: a resumed HF HTML gate + Range can match
/// remote length. Truncated safetensors still pass - use [`local_file_complete`] before
/// skipping downloads.
pub(crate) fn file_usable_as(path: &Path, name: &Path) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    let mut head = Vec::with_capacity(SNIFF_LEN);
    if file.take(SNIFF_LEN as u64).read_to_end(&mut head).is_err() || head.is_empty() {
        return false;
    }
    let ext = name
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    // Configs, tokenizers and scripts are legitimately JSON / XML; only an HTML page is wrong.
    if TEXT_EXTENSIONS.contains(&ext.as_str()) {
        return !looks_like_html(&head);
    }
    if looks_like_error_body(&head) {
        return false;
    }
    if ext != "safetensors" {
        return true;
    }
    if head.len() < 9 {
        return false;
    }
    let header_len = u64::from_le_bytes(head[0..8].try_into().unwrap());
    // Real safetensors JSON headers are small; HTML-as-u64 is huge garbage.
    if !(2..=16 * 1024 * 1024).contains(&header_len) {
        return false;
    }
    // The JSON header starts at byte 8.
    head[8] == b'{'
}

/// Usable **and** fully present. Truncated safetensors keep a valid header but miss tensor bytes.
pub fn local_file_complete(path: &Path) -> bool {
    file_complete_as(path, path)
}

/// [`local_file_complete`] for a file judged by another name's extension (see [`file_usable_as`]).
pub(crate) fn file_complete_as(path: &Path, name: &Path) -> bool {
    if !file_usable_as(path, name) {
        return false;
    }
    let is_st = name
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("safetensors"));
    if !is_st {
        return true;
    }
    safetensors_payload_complete(path)
}

/// True when `dest` is a finished copy of a remote file: complete on disk, the remote size
/// is known and equal, and (when given) the SHA-256 matches. A file that fails its hash
/// is deleted so the next attempt downloads it again instead of trusting it.
///
/// An unknown remote size (offline, HEAD blocked) never counts as a match.
pub(crate) fn finished_file_matches(
    dest: &Path,
    remote_len: Option<u64>,
    expected_sha256: Option<&str>,
) -> bool {
    if !local_file_complete(dest) {
        return false;
    }
    let Some(remote_len) = remote_len else {
        return false;
    };
    if local_file_len(dest) != Some(remote_len) {
        return false;
    }
    if let Some(expected) = expected_sha256 {
        let matches = sha256_file(dest)
            .map(|actual| actual.eq_ignore_ascii_case(expected.trim()))
            .unwrap_or(false);
        if !matches {
            let _ = fs::remove_file(dest);
            return false;
        }
    }
    true
}

/// True when `s` is a SHA-256 written as 64 hex digits (either case).
pub fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// A manifest's pinned `sha256` in lowercase, or `None` when it has none or it is not 64
/// hex digits (a hand-edited manifest may hold anything).
pub fn pinned_sha256(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| is_sha256_hex(s))
        .map(str::to_ascii_lowercase)
}

/// What a failed hash check says, naming the file the user knows (`name`). Plain words
/// first: the file at the source has most likely changed since this app version pinned it
/// (a download damaged on the way is the other cause, which a retry fixes). The hashes go
/// last, in brackets, for bug reports; the frontend's `explainError` keys on the
/// "checksum mismatch" words.
pub(crate) fn checksum_mismatch(name: &str, expected: &str, actual: &str) -> String {
    format!(
        "{name} doesn't match the file this app expects, so the download was deleted. The \
         file has most likely changed at its source since this version of the app was made. \
         Try again; if it fails the same way, update the app or report the problem. \
         (checksum mismatch: expected SHA-256 {}, got {actual})",
        expected.trim().to_ascii_lowercase()
    )
}

/// Check that the file at `path` has the SHA-256 `expected`, before it is unpacked or run.
/// A file that doesn't match is deleted, so the next attempt downloads it again instead of
/// failing on the same bad copy forever.
///
/// # Errors
/// The file is missing or unreadable, or its hash differs (the message says it was deleted).
pub fn check_sha256(path: &Path, expected: &str) -> Result<(), String> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string());
    let actual =
        sha256_file(path).map_err(|e| format!("could not read {name} to check it: {e}"))?;
    if actual.eq_ignore_ascii_case(expected.trim()) {
        return Ok(());
    }
    let _ = fs::remove_file(path);
    Err(checksum_mismatch(&name, expected, &actual))
}

/// Tells the check reporter the check is over when dropped, however it ended.
struct CheckEnded;

impl Drop for CheckEnded {
    fn drop(&mut self) {
        check_progress::report(None);
    }
}

/// Hex SHA-256 of a file's contents. Reading a big file again takes a while, so it tells
/// this thread's check reporter how far it has got as it goes (see [`check_progress`]).
pub(crate) fn sha256_file(path: &Path) -> Result<String, String> {
    sha256_file_as(path, path)
}

/// [`sha256_file`] for a file reported under another name, e.g. `model.safetensors.part`
/// shown as `model.safetensors`.
pub(crate) fn sha256_file_as(path: &Path, name: &Path) -> Result<String, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let name = name
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let _ended = CheckEnded;
    sha256_reporting(file, CHECK_PROGRESS_INTERVAL, &mut |checked| {
        check_progress::report(Some(&FileCheckProgress {
            file: name.clone(),
            checked,
            size,
        }));
    })
    .map_err(|e| e.to_string())
}

/// Hex SHA-256 of everything `reader` holds. `on_progress` hears the bytes hashed so far:
/// 0 at the start, then at most once every `interval`, and last with every byte counted.
fn sha256_reporting(
    mut reader: impl Read,
    interval: Duration,
    on_progress: &mut dyn FnMut(u64),
) -> io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut hashed = 0u64;
    let mut reported = 0u64;
    let mut last_report = Instant::now();
    on_progress(0);
    loop {
        let n = match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        hasher.update(&buf[..n]);
        hashed += n as u64;
        if last_report.elapsed() >= interval {
            on_progress(hashed);
            reported = hashed;
            last_report = Instant::now();
        }
    }
    if hashed != reported {
        on_progress(hashed);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Verify file length covers every tensor listed in the safetensors JSON header.
pub(crate) fn safetensors_payload_complete(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let Ok(meta) = file.metadata() else {
        return false;
    };
    let file_len = meta.len();
    let mut len_buf = [0u8; 8];
    if file.read_exact(&mut len_buf).is_err() {
        return false;
    }
    let header_len = u64::from_le_bytes(len_buf);
    if !(2..=16 * 1024 * 1024).contains(&header_len) {
        return false;
    }
    if file_len < 8 + header_len {
        return false;
    }
    let mut header = vec![0u8; header_len as usize];
    if file.read_exact(&mut header).is_err() {
        return false;
    }
    let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(&header)
    else {
        return false;
    };
    let mut max_end = 0u64;
    for (key, val) in &map {
        if key == "__metadata__" {
            continue;
        }
        let Some(offsets) = val.get("data_offsets").and_then(|o| o.as_array()) else {
            continue;
        };
        if offsets.len() != 2 {
            return false;
        }
        let Some(end) = offsets[1].as_u64() else {
            return false;
        };
        max_end = max_end.max(end);
    }
    file_len >= 8 + header_len + max_end
}

/// Drop a UTF-8 BOM and leading ASCII whitespace so the sniffers see the first real byte.
fn strip_text_preamble(bytes: &[u8]) -> &[u8] {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    &bytes[start..]
}

/// UTF-16 text behind a BOM, re-read as the single-byte characters it carries,
/// so `<html` in a UTF-16 page still matches. `None` without a UTF-16 BOM.
fn utf16_as_ascii(bytes: &[u8]) -> Option<Vec<u8>> {
    let (body, little_endian) = match bytes.strip_prefix(&[0xFF, 0xFE]) {
        Some(rest) => (rest, true),
        None => (bytes.strip_prefix(&[0xFE, 0xFF])?, false),
    };
    Some(
        body.as_chunks::<2>()
            .0
            .iter()
            .map(|&[first, second]| if little_endian { first } else { second })
            .collect(),
    )
}

/// True when the bytes are plausibly text: no NULs or control characters other than whitespace.
fn is_plain_text(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .all(|&b| b >= 0x20 || matches!(b, b'\t' | b'\n' | b'\r'))
}

/// True when the bytes start like an HTML page (after any BOM or leading whitespace).
pub(crate) fn looks_like_html(bytes: &[u8]) -> bool {
    if let Some(ascii) = utf16_as_ascii(bytes) {
        return looks_like_html(&ascii);
    }
    let lower: Vec<u8> = strip_text_preamble(bytes)
        .iter()
        .map(|b| b.to_ascii_lowercase())
        .take(64)
        .collect();
    lower.starts_with(b"<!doctype")
        || lower.starts_with(b"<html")
        || lower.windows(6).any(|w| w == b"<html ")
}

/// True when the bytes look like an HTML, XML or JSON error body rather than binary weights.
/// Catches BOM-prefixed pages, S3/R2 `<?xml …><Error>` bodies and `{"error": …}` API replies.
pub(crate) fn looks_like_error_body(bytes: &[u8]) -> bool {
    if let Some(ascii) = utf16_as_ascii(bytes) {
        return looks_like_error_body(&ascii);
    }
    if looks_like_html(bytes) {
        return true;
    }
    let text = strip_text_preamble(bytes);
    let markup_or_json = matches!(text.first(), Some(b'<' | b'{' | b'['));
    // Binary weights / archives may start with one of these bytes, but never stay
    // plain text for the whole sniffed window.
    markup_or_json && is_plain_text(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    /// [`file_usable_as`] for a file judged by its own name.
    fn local_file_usable(path: &Path) -> bool {
        file_usable_as(path, path)
    }

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oga-dl-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn minimal_safetensors() -> Vec<u8> {
        let header = br#"{"a":{"dtype":"F32","shape":[1],"data_offsets":[0,4]}}"#;
        let mut out = (header.len() as u64).to_le_bytes().to_vec();
        out.extend_from_slice(header);
        out.extend_from_slice(&[0u8; 4]);
        out
    }

    #[test]
    fn rejects_html_prefix_as_unusable() {
        let dir = temp_dir("html");
        let path = dir.join("fake.safetensors");
        let mut f = File::create(&path).unwrap();
        f.write_all(b"<!doctype html><html><body>login</body></html>")
            .unwrap();
        drop(f);
        assert!(!local_file_usable(&path));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn accepts_minimal_safetensors_header() {
        let dir = temp_dir("ok");
        let path = dir.join("ok.safetensors");
        fs::write(&path, minimal_safetensors()).unwrap();
        assert!(local_file_usable(&path));
        assert!(local_file_complete(&path));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_truncated_safetensors_payload() {
        let dir = temp_dir("trunc");
        let path = dir.join("trunc.safetensors");
        let mut bytes = minimal_safetensors();
        // Missing the 4 payload bytes.
        bytes.truncate(bytes.len() - 4);
        fs::write(&path, bytes).unwrap();
        assert!(local_file_usable(&path));
        assert!(!local_file_complete(&path));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn judges_part_file_by_final_name() {
        let dir = temp_dir("part-as");
        let part = dir.join("ok.safetensors.part");
        fs::write(&part, minimal_safetensors()).unwrap();
        assert!(file_complete_as(&part, &dir.join("ok.safetensors")));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sniff_catches_bom_xml_and_json_error_bodies() {
        let mut bom_html = vec![0xEF, 0xBB, 0xBF];
        bom_html.extend_from_slice(b"\r\n  <!DOCTYPE html><html><body>gate</body></html>");
        assert!(looks_like_error_body(&bom_html));

        let xml =
            b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<Error><Code>AccessDenied</Code></Error>";
        assert!(looks_like_error_body(xml));

        let json = b"{\"error\":\"Repository not found\"}";
        assert!(looks_like_error_body(json));
        assert!(looks_like_error_body(b"  [{\"message\":\"rate limited\"}]"));

        let utf16: Vec<u8> = [0xFF, 0xFE]
            .into_iter()
            .chain("<html><body>x</body></html>".bytes().flat_map(|b| [b, 0]))
            .collect();
        assert!(looks_like_error_body(&utf16));

        let utf16_big_endian: Vec<u8> = [0xFE, 0xFF]
            .into_iter()
            .chain("<html><body>x</body></html>".bytes().flat_map(|b| [0, b]))
            .collect();
        assert!(looks_like_error_body(&utf16_big_endian));
    }

    #[test]
    fn sniff_accepts_binary_formats() {
        assert!(!looks_like_error_body(&minimal_safetensors()));
        assert!(!looks_like_error_body(b"PK\x03\x04\x14\x00\x00\x00archive"));
        assert!(!looks_like_error_body(b"GGUF\x03\x00\x00\x00\x00\x00"));
        // A binary file that happens to start with `{` still has non-text bytes.
        assert!(!looks_like_error_body(b"{\x00\x01\x02\x7f\xff"));
    }

    #[test]
    fn non_safetensors_error_bodies_are_unusable() {
        let dir = temp_dir("json-body");
        let pth = dir.join("model.pth");
        fs::write(&pth, b"{\"error\":\"Unauthorized\"}").unwrap();
        assert!(!local_file_usable(&pth));
        let gguf = dir.join("model.gguf");
        fs::write(&gguf, b"\xEF\xBB\xBF<?xml version=\"1.0\"?><Error/>").unwrap();
        assert!(!local_file_usable(&gguf));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_files_may_be_json_but_not_html() {
        let dir = temp_dir("text-ext");
        let config = dir.join("config.json");
        fs::write(&config, b"{\"model_type\":\"qwen\"}").unwrap();
        assert!(local_file_complete(&config));
        fs::write(&config, b"<!doctype html><html></html>").unwrap();
        assert!(!local_file_usable(&config));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn finished_file_needs_known_matching_remote_size() {
        let dir = temp_dir("finished");
        let path = dir.join("m.safetensors");
        let bytes = minimal_safetensors();
        fs::write(&path, &bytes).unwrap();
        let len = bytes.len() as u64;
        assert!(finished_file_matches(&path, Some(len), None));
        assert!(!finished_file_matches(&path, None, None));
        assert!(!finished_file_matches(&path, Some(len + 1), None));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn finished_file_with_wrong_hash_is_deleted() {
        let dir = temp_dir("finished-hash");
        let path = dir.join("m.safetensors");
        let bytes = minimal_safetensors();
        fs::write(&path, &bytes).unwrap();
        let len = bytes.len() as u64;
        let good = sha256_file(&path).unwrap();
        assert!(finished_file_matches(&path, Some(len), Some(&good)));
        assert!(!finished_file_matches(
            &path,
            Some(len),
            Some(&"0".repeat(64))
        ));
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_sha256_keeps_a_matching_file_and_deletes_a_mismatch() {
        let dir = temp_dir("check-sha");
        let path = dir.join("ComfyUI_windows_portable_nvidia.7z");
        fs::write(&path, b"archive bytes").unwrap();
        let good = sha256_file(&path).unwrap();

        // Case and stray whitespace in a pinned value don't matter.
        check_sha256(&path, &format!(" {} ", good.to_ascii_uppercase())).unwrap();
        assert!(path.exists());

        let err = check_sha256(&path, &"0".repeat(64)).unwrap_err();
        assert!(
            !path.exists(),
            "a file that failed its hash must not be kept"
        );
        // Plain words first: what happened, the likely cause (the upstream file changed),
        // and what to do; the hashes come last.
        assert!(
            err.starts_with("ComfyUI_windows_portable_nvidia.7z doesn't match"),
            "{err}"
        );
        assert!(err.contains("so the download was deleted"), "{err}");
        assert!(
            err.contains("has most likely changed at its source"),
            "{err}"
        );
        assert!(err.contains("Try again"), "{err}");
        assert!(
            err.find("changed at its source") < err.find("checksum mismatch"),
            "{err}"
        );
        assert!(
            err.contains(&format!("expected SHA-256 {}", "0".repeat(64))),
            "{err}"
        );
        assert!(err.contains(&format!("got {good}")), "{err}");

        let err = check_sha256(&path, &good).unwrap_err();
        assert!(err.contains("could not read"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hash_progress_counts_up_in_order_and_ends_at_every_byte() {
        let bytes: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let mut heard = Vec::new();
        let hash =
            sha256_reporting(bytes.as_slice(), Duration::ZERO, &mut |n| heard.push(n)).unwrap();
        assert_eq!(hash, format!("{:x}", Sha256::digest(&bytes)));
        assert_eq!(heard.first(), Some(&0), "{heard:?}");
        assert_eq!(heard.last(), Some(&(bytes.len() as u64)), "{heard:?}");
        assert!(heard.windows(2).all(|w| w[0] < w[1]), "{heard:?}");
        assert!(
            heard.len() > 2,
            "reports as it goes, not just at the ends: {heard:?}"
        );
    }

    #[test]
    fn hash_progress_is_throttled() {
        let bytes = vec![7u8; 1_000_000];
        let mut heard = Vec::new();
        sha256_reporting(bytes.as_slice(), Duration::from_secs(3600), &mut |n| {
            heard.push(n)
        })
        .unwrap();
        // Only the start and the finish: nothing in between within one interval.
        assert_eq!(heard, vec![0, bytes.len() as u64]);
    }

    #[test]
    fn checking_a_file_tells_the_reporter_then_says_it_ended() {
        use std::cell::RefCell;
        use std::rc::Rc;

        let dir = temp_dir("check-report");
        let path = dir.join("model.safetensors");
        fs::write(&path, vec![1u8; 200_000]).unwrap();
        let heard = Rc::new(RefCell::new(Vec::new()));
        let sink = heard.clone();
        let hash = check_progress::with_check_reporter(
            move |p| sink.borrow_mut().push(p.cloned()),
            || sha256_file(&path).unwrap(),
        );
        assert_eq!(hash, format!("{:x}", Sha256::digest(vec![1u8; 200_000])));
        let heard = heard.borrow();
        let first = heard[0].clone().unwrap();
        assert_eq!(first.file, "model.safetensors");
        assert_eq!((first.checked, first.size), (0, 200_000));
        let finished = heard[heard.len() - 2].clone().unwrap();
        assert_eq!((finished.checked, finished.size), (200_000, 200_000));
        assert_eq!(heard.last(), Some(&None), "the check must say it ended");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sha256_hex_is_64_hex_digits() {
        assert!(is_sha256_hex(&"a".repeat(64)));
        assert!(is_sha256_hex(&"A".repeat(64)));
        assert!(!is_sha256_hex(&"a".repeat(63)));
        assert!(!is_sha256_hex(&"g".repeat(64)));
        assert!(!is_sha256_hex(""));
    }

    #[test]
    fn a_pinned_sha256_is_lowercased_and_checked() {
        let upper = format!(" {} ", "AB".repeat(32));
        assert_eq!(pinned_sha256(Some(&upper)), Some("ab".repeat(32)));
        assert_eq!(pinned_sha256(Some("not a hash")), None);
        assert_eq!(pinned_sha256(Some("")), None);
        assert_eq!(pinned_sha256(None), None);
    }
}
