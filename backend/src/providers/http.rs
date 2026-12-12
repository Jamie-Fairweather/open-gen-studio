//! The one place HTTP clients for model hosts are built, and where a request picks up the
//! credentials its host takes. Every client sends [`USER_AGENT`]; each [`ClientUse`] sets its
//! own time limits and redirect rule.

use super::{auth_header_for, http_status_hint, query_token_for, redact};
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::redirect::Policy;
use std::time::Duration;

/// The User-Agent sent with every request to a model host, with this build's version.
pub(crate) const USER_AGENT: &str = concat!(
    "OpenGenStudio/",
    env!("CARGO_PKG_VERSION"),
    " (local; +https://github.com/Jamie-Fairweather/open-gen-studio)"
);

/// Redirects a client follows (a Hugging Face file goes through its CDN, CivitAI through
/// its storage host).
const MAX_REDIRECTS: usize = 10;

/// What a client is for. Each use has its own time limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClientUse {
    /// Streaming a model file. Only connecting has a limit: weights of several GB must not
    /// share a total request timeout, which surfaces as "request or response body error"
    /// part way through.
    Transfer,
    /// A size probe or an anonymous gated check (HEAD, or a one-byte GET).
    Probe,
    /// A provider API call (CivitAI model and version lookups, the commit a Hugging Face
    /// branch names).
    Api,
    /// A token check before the token is saved.
    Check,
    /// An access check that must see the first reply itself: Hugging Face only redirects to
    /// the file once access is allowed.
    CheckNoRedirect,
}

impl ClientUse {
    /// `(connect timeout, total timeout)`; `None` is no limit.
    fn timeouts(self) -> (Option<Duration>, Option<Duration>) {
        let secs = Duration::from_secs;
        match self {
            Self::Transfer => (Some(secs(30)), None),
            Self::Probe => (Some(secs(15)), Some(secs(30))),
            Self::Api => (None, Some(secs(45))),
            Self::Check | Self::CheckNoRedirect => (None, Some(secs(15))),
        }
    }

    fn redirects(self) -> Policy {
        match self {
            Self::CheckNoRedirect => Policy::none(),
            _ => Policy::limited(MAX_REDIRECTS),
        }
    }
}

/// A client for `purpose`.
///
/// # Errors
/// When the TLS backend can't be set up.
pub(crate) fn client(purpose: ClientUse) -> Result<Client, String> {
    let (connect, total) = purpose.timeouts();
    // No `Referer` on redirects: it would carry the previous URL, CivitAI `token=` included,
    // to the host redirected to. reqwest itself drops `Authorization` on a redirect to
    // another host.
    let mut builder = crate::http_client::blocking_builder()
        .redirect(purpose.redirects())
        .referer(false)
        .user_agent(USER_AGENT);
    if let Some(connect) = connect {
        builder = builder.connect_timeout(connect);
    }
    if let Some(total) = total {
        builder = builder.timeout(total);
    }
    builder.build().map_err(|e| e.to_string())
}

/// Add provider credentials to a request for `url` (a clean URL, as a resolved download URL
/// is). CivitAI also gets its key as a `token` query parameter, added here on the request so
/// it never sits in a URL string that could end up in a message, progress event or file.
pub(crate) fn apply_auth(mut req: RequestBuilder, url: &str) -> RequestBuilder {
    if let Some(auth) = auth_header_for(url) {
        req = req.header(reqwest::header::AUTHORIZATION, auth);
    }
    if let Some(token) = query_token_for(url) {
        req = req.query(&[("token", token)]);
    }
    req
}

/// A failed download's HTTP `status` in words, with what to do about it when the host is
/// one that takes a token. The URL is shown without secrets.
pub(crate) fn http_status_error(status: reqwest::StatusCode, url: &str) -> String {
    let url = redact(url);
    if let Some(hint) = http_status_hint(status, &url) {
        return format!("{hint} URL: {url}");
    }
    format!("download failed: HTTP {status} ({url})")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::{set_stored_token, ProviderKind, TEST_CIVITAI_KEY};

    #[test]
    fn user_agent_reports_the_app_version() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let app_version = conf["version"].as_str().unwrap();
        assert_eq!(app_version, env!("CARGO_PKG_VERSION"));
        assert!(
            USER_AGENT.starts_with(&format!("OpenGenStudio/{app_version} ")),
            "{USER_AGENT}"
        );
    }

    #[test]
    fn only_a_transfer_may_run_without_a_total_time_limit() {
        for purpose in [
            ClientUse::Probe,
            ClientUse::Api,
            ClientUse::Check,
            ClientUse::CheckNoRedirect,
        ] {
            assert!(purpose.timeouts().1.is_some(), "{purpose:?}");
            assert!(client(purpose).is_ok(), "{purpose:?}");
        }
        let (connect, total) = ClientUse::Transfer.timeouts();
        assert!(connect.is_some() && total.is_none());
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
        set_stored_token(ProviderKind::CivitAi, Some(TEST_CIVITAI_KEY.into()));
        let client = client(ClientUse::Api).unwrap();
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
            "https://evil.example/api/download/models/1?src=civitai.com",
            "https://notcivitai.com/api/download/models/1",
            "https://huggingface.co.evil.example/org/repo/resolve/main/x",
            "https://evil.example/?src=hf.co",
            "civitai.com/api/download/models/1",
        ] {
            let req = apply_auth(client.get("https://example.com/"), url)
                .build()
                .unwrap();
            assert_eq!(req.url().query(), None, "{url}");
            assert!(
                req.headers().get(reqwest::header::AUTHORIZATION).is_none(),
                "{url}"
            );
        }
    }

    /// Answer one request on `listener` with `reply`, and hand back the request's head.
    fn serve_once(
        listener: std::net::TcpListener,
        reply: String,
    ) -> std::thread::JoinHandle<String> {
        use std::io::{BufRead, BufReader, Write};
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
            head
        })
    }

    #[test]
    fn credentials_never_follow_a_redirect_to_another_host() {
        use std::net::TcpListener;
        let secret = "redirect-test-secret";
        for purpose in [
            ClientUse::Transfer,
            ClientUse::Probe,
            ClientUse::Api,
            ClientUse::Check,
        ] {
            // `first` is the provider; it sends the client on to `other`, another origin.
            let first = TcpListener::bind("127.0.0.1:0").unwrap();
            let other = TcpListener::bind("127.0.0.1:0").unwrap();
            let first_url = format!(
                "http://127.0.0.1:{}/api/download/models/1?token={secret}",
                first.local_addr().unwrap().port()
            );
            let other_url = format!(
                "http://localhost:{}/file.safetensors",
                other.local_addr().unwrap().port()
            );
            let first = serve_once(
                first,
                format!(
                    "HTTP/1.1 302 Found\r\nLocation: {other_url}\r\n\
Content-Length: 0\r\nConnection: close\r\n\r\n"
                ),
            );
            let other = serve_once(
                other,
                "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".into(),
            );

            // The headers `apply_auth` adds for a provider URL (it adds none for http).
            let res = client(purpose)
                .unwrap()
                .get(&first_url)
                .header(reqwest::header::AUTHORIZATION, format!("Bearer {secret}"))
                .send()
                .unwrap();
            assert!(res.status().is_success(), "{purpose:?}");

            let first = first.join().unwrap().to_ascii_lowercase();
            let other = other.join().unwrap().to_ascii_lowercase();
            assert!(first.contains("authorization: bearer"), "{purpose:?}");
            assert!(!other.contains("authorization"), "{purpose:?}: {other}");
            assert!(!other.contains("referer"), "{purpose:?}: {other}");
            assert!(!other.contains(secret), "{purpose:?}: {other}");
        }
    }
}
