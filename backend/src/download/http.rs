use crate::providers::{self, ProviderKind, USER_AGENT};
use std::time::Duration;

pub(crate) fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .user_agent(USER_AGENT)
        // Large weights (100MB–several GB) must not share a total request timeout —
        // that surfaces as "request or response body error" mid-stream.
        .connect_timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

/// Short-lived client for HEAD / size probes (not streaming downloads).
pub(crate) fn http_client_probe() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .user_agent(USER_AGENT)
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())
}

/// Add provider credentials to a request for `url` (a clean URL, as
/// [`resolve_download_url`] returns). CivitAI also gets its key as a `token` query
/// parameter, added here on the request so it never sits in a URL string that could end
/// up in a message, progress event or file.
pub(crate) fn apply_auth(
    mut req: reqwest::blocking::RequestBuilder,
    url: &str,
) -> reqwest::blocking::RequestBuilder {
    if let Some(auth) = providers::auth_header_for(url) {
        req = req.header(reqwest::header::AUTHORIZATION, auth);
    }
    if let Some(token) = providers::query_token_for(url) {
        req = req.query(&[("token", token)]);
    }
    req
}

pub(crate) fn http_status_error(status: reqwest::StatusCode, url: &str) -> String {
    let url = providers::redact(url);
    if let Some(hint) = providers::http_status_hint(status, &url) {
        return format!("{hint} URL: {url}");
    }
    format!("download failed: HTTP {status} ({url})")
}

/// Whether a Hugging Face URL requires auth when fetched anonymously, checking the network
/// on a cache miss. `None` while unknown (the check failed and waits to be retried). Other
/// URLs are never gated.
pub fn url_is_gated(url: &str) -> Option<bool> {
    match providers::detect(url) {
        ProviderKind::HuggingFace => providers::hf_gated(url),
        _ => Some(false),
    }
}

/// True when [`url_is_gated`] would go to the network for `url` now.
pub fn gated_check_due(url: &str) -> bool {
    matches!(providers::detect(url), ProviderKind::HuggingFace)
        && providers::hf_gated_check_due(url)
}

/// [`url_is_gated`] from what earlier checks found, never the network: unknown URLs count as
/// not gated. The blueprint size probe (`enqueue_size_probe`) fills the cache in the background.
pub fn url_is_gated_cached(url: &str) -> bool {
    matches!(providers::detect(url), ProviderKind::HuggingFace)
        && providers::hf_cached_gated(url).unwrap_or(false)
}

/// Resolve a user URL (page or direct) to the HTTP download URL. The result holds no
/// credentials: [`apply_auth`] adds them to each request.
pub fn resolve_download_url(url: &str) -> Result<String, String> {
    let resolved = providers::resolve(url)?.download_url;
    Ok(providers::sanitize_url_for_storage(&resolved))
}

/// Probe remote object size via HEAD (Content-Length), with a Range GET fallback.
/// Accepts page URLs (e.g. CivitAI model pages) - resolves first.
///
/// # Errors
/// When the URL can't be resolved to a file: probing it as-is would measure the page it
/// names (a CivitAI model page) and report, and cache, that page's size. Also on network
/// errors and HTTP 401.
pub fn remote_content_length(url: &str) -> Result<Option<u64>, String> {
    let download_url = resolve_download_url(url)?;
    remote_content_length_direct(&download_url)
}

/// True when a reply is an HTML page (a login, gate or model page), whose length is not
/// the size of any file.
fn is_html_reply(headers: &reqwest::header::HeaderMap) -> bool {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"))
}

pub(crate) fn remote_content_length_direct(url: &str) -> Result<Option<u64>, String> {
    let client = http_client_probe()?;

    let head = apply_auth(client.head(url), url)
        .send()
        .map_err(|e| e.without_url().to_string())?;
    if head.status().as_u16() == 401 {
        return Err(http_status_error(head.status(), url));
    }
    if head.status().is_success() && !is_html_reply(head.headers()) {
        if let Some(len) = head.content_length().filter(|n| *n > 0) {
            return Ok(Some(len));
        }
    }

    // Some CDNs omit Content-Length on HEAD - ask for one byte and read Content-Range.
    let ranged = apply_auth(client.get(url).header("Range", "bytes=0-0"), url)
        .send()
        .map_err(|e| e.without_url().to_string())?;
    if ranged.status().as_u16() == 401 {
        return Err(http_status_error(ranged.status(), url));
    }
    if is_html_reply(ranged.headers()) {
        return Ok(None);
    }
    if ranged.status().as_u16() == 206 {
        if let Some(total) = parse_content_range_total(
            ranged
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok()),
        ) {
            return Ok(Some(total));
        }
    }
    if ranged.status().is_success() {
        if let Some(len) = ranged.content_length().filter(|n| *n > 0) {
            return Ok(Some(len));
        }
    }

    Ok(None)
}

/// First byte of a `Content-Range: bytes <start>-<end>/<total>` reply, i.e. where the
/// server's body actually starts. `None` for unparseable or unsatisfied (`bytes */N`) ranges.
pub(crate) fn parse_content_range_start(header: Option<&str>) -> Option<u64> {
    let value = header?.trim();
    let range = value.strip_prefix("bytes")?.trim_start();
    let (start, _) = range.split_once('-')?;
    start.trim().parse().ok()
}

pub(crate) fn parse_content_range_total(header: Option<&str>) -> Option<u64> {
    // e.g. "bytes 0-0/123456789"
    let value = header?;
    let total = value.rsplit('/').next()?;
    if total == "*" {
        return None;
    }
    total.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::TEST_CIVITAI_KEY;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// A local server answering its connections in turn with `replies` (raw HTTP). Returns
    /// a URL on it.
    fn serve(replies: &[&'static str]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let replies = replies.to_vec();
        std::thread::spawn(move || {
            for reply in replies {
                let Ok((mut stream, _)) = listener.accept() else {
                    return;
                };
                // Read the whole request first: closing with unread bytes resets the
                // connection on Windows before the client sees the reply.
                let mut request = Vec::new();
                let mut buf = [0u8; 1024];
                while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => request.extend_from_slice(&buf[..n]),
                    }
                }
                let _ = stream.write_all(reply.as_bytes());
                let _ = stream.shutdown(std::net::Shutdown::Write);
                // Wait for the client to hang up.
                let _ = stream.read(&mut buf);
            }
        });
        format!("http://{addr}/model.safetensors")
    }

    #[test]
    fn size_probe_reads_a_file_size() {
        // reqwest reads a HEAD reply's length as 0, so the Range GET gives the size.
        let url = serve(&[
            "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\n\
             Content-Length: 5000\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 206 Partial Content\r\nContent-Type: application/octet-stream\r\n\
             Content-Range: bytes 0-0/5000\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx",
        ]);
        assert_eq!(remote_content_length(&url), Ok(Some(5000)));
    }

    #[test]
    fn size_probe_never_reports_an_html_page() {
        // DL-16: a login / model page must not pass for the file's size.
        let url = serve(&[
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
             Content-Length: 5000\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 206 Partial Content\r\nContent-Type: text/html\r\n\
             Content-Range: bytes 0-0/5000\r\nContent-Length: 1\r\nConnection: close\r\n\r\n<",
        ]);
        assert_eq!(remote_content_length(&url), Ok(None));
    }

    #[test]
    fn size_probe_of_an_unresolvable_url_fails_without_probing_the_page() {
        // DL-16: this used to fall back to probing the page URL itself.
        let err =
            remote_content_length("https://civitai.com/models/1?modelVersionId=abc").unwrap_err();
        assert!(err.contains("invalid modelVersionId"), "{err}");
    }

    #[test]
    fn http_status_errors_never_show_the_token() {
        let url = "https://civitai.com/api/download/models/1?type=Model&token=s3cret";
        for status in [401, 404, 500] {
            let msg = http_status_error(reqwest::StatusCode::from_u16(status).unwrap(), url);
            assert!(!msg.contains("token="), "{msg}");
            assert!(!msg.contains("s3cret"), "{msg}");
            assert!(msg.contains("models/1?type=Model"), "{msg}");
        }
    }

    #[test]
    fn civitai_key_rides_on_the_request_not_the_url() {
        providers::set_stored_token(ProviderKind::CivitAi, Some(TEST_CIVITAI_KEY.into()));
        let client = reqwest::blocking::Client::new();
        let url = "https://civitai.com/api/download/models/1?type=Model";

        let req = apply_auth(client.get(url), url).build().unwrap();
        assert_eq!(
            req.url().as_str(),
            format!("{url}&token={TEST_CIVITAI_KEY}")
        );
        assert_eq!(
            req.headers()[reqwest::header::AUTHORIZATION],
            format!("Bearer {TEST_CIVITAI_KEY}").as_str()
        );

        // Plain http or a lookalike host gets nothing.
        for url in [
            "http://civitai.com/api/download/models/1",
            "https://civitai.com.evil.example/api/download/models/1",
        ] {
            let req = apply_auth(client.get(url), url).build().unwrap();
            assert_eq!(req.url().query(), None, "{url}");
            assert!(req.headers().get(reqwest::header::AUTHORIZATION).is_none());
        }
    }

    #[test]
    fn content_range_start_and_total() {
        assert_eq!(
            parse_content_range_start(Some("bytes 100-199/200")),
            Some(100)
        );
        assert_eq!(
            parse_content_range_total(Some("bytes 100-199/200")),
            Some(200)
        );
        assert_eq!(parse_content_range_start(Some("bytes 0-0/*")), Some(0));
        assert_eq!(parse_content_range_total(Some("bytes 0-0/*")), None);
        assert_eq!(parse_content_range_start(Some("bytes */200")), None);
        assert_eq!(parse_content_range_total(Some("bytes */200")), Some(200));
        assert_eq!(parse_content_range_start(None), None);
    }
}
