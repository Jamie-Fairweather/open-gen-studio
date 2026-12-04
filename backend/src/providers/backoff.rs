//! Wait-before-retry bookkeeping for network checks that failed (size probes, the Hugging
//! Face "is it gated?" check), so a check that keeps failing is not sent again on every
//! catalog listing or download-worker pass.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Wait after the first failure; each further failure doubles it.
const FIRST_WAIT: Duration = Duration::from_secs(30);
/// The longest wait between tries.
const MAX_WAIT: Duration = Duration::from_secs(30 * 60);

/// How long to wait after `failures` failures in a row (at least one).
fn wait_after(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    FIRST_WAIT.saturating_mul(1u32 << doublings).min(MAX_WAIT)
}

#[derive(Debug, Clone, Copy)]
struct Failure {
    count: u32,
    retry_at: Instant,
}

/// Failed checks by URL. Kept in memory only, so every app start tries once more.
pub(crate) struct Backoff {
    failures: Mutex<BTreeMap<String, Failure>>,
}

impl Backoff {
    /// An empty list (usable in a `static`).
    pub(crate) const fn new() -> Self {
        Self {
            failures: Mutex::new(BTreeMap::new()),
        }
    }

    /// True when `url` may be checked now: it never failed, or its wait is over.
    pub(crate) fn may_try(&self, url: &str) -> bool {
        self.may_try_at(url, Instant::now())
    }

    fn may_try_at(&self, url: &str, now: Instant) -> bool {
        let Ok(failures) = self.failures.lock() else {
            return true;
        };
        failures.get(url).is_none_or(|f| now >= f.retry_at)
    }

    /// Record a failed check of `url`: the next try waits longer than the last.
    pub(crate) fn failed(&self, url: &str) {
        self.failed_at(url, Instant::now());
    }

    fn failed_at(&self, url: &str, now: Instant) {
        if let Ok(mut failures) = self.failures.lock() {
            let count = failures.get(url).map_or(1, |f| f.count.saturating_add(1));
            failures.insert(
                url.to_string(),
                Failure {
                    count,
                    retry_at: now + wait_after(count),
                },
            );
        }
    }

    /// Record a check of `url` that worked: its failures are forgotten.
    pub(crate) fn succeeded(&self, url: &str) {
        if let Ok(mut failures) = self.failures.lock() {
            failures.remove(url);
        }
    }

    /// Forget the failures of every URL `matches` picks, so they may be tried again now
    /// (for example that provider's token just changed).
    pub(crate) fn forget_where(&self, matches: impl Fn(&str) -> bool) {
        if let Ok(mut failures) = self.failures.lock() {
            failures.retain(|url, _| !matches(url));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waits_double_up_to_a_limit() {
        assert_eq!(wait_after(1), Duration::from_secs(30));
        assert_eq!(wait_after(2), Duration::from_secs(60));
        assert_eq!(wait_after(3), Duration::from_secs(120));
        assert_eq!(wait_after(7), MAX_WAIT);
        assert_eq!(wait_after(u32::MAX), MAX_WAIT);
    }

    #[test]
    fn a_failed_url_waits_before_the_next_try() {
        let backoff = Backoff::new();
        let start = Instant::now();
        let url = "https://example.com/a.safetensors";
        assert!(backoff.may_try_at(url, start));

        backoff.failed_at(url, start);
        assert!(!backoff.may_try_at(url, start));
        assert!(!backoff.may_try_at(url, start + Duration::from_secs(29)));
        assert!(backoff.may_try_at(url, start + Duration::from_secs(30)));

        // Failing again waits twice as long.
        let later = start + Duration::from_secs(30);
        backoff.failed_at(url, later);
        assert!(!backoff.may_try_at(url, later + Duration::from_secs(59)));
        assert!(backoff.may_try_at(url, later + Duration::from_secs(60)));

        // Other URLs are not held back.
        assert!(backoff.may_try_at("https://example.com/b.safetensors", start));

        backoff.succeeded(url);
        assert!(backoff.may_try_at(url, later));
    }

    #[test]
    fn forgetting_frees_only_the_matching_urls() {
        let backoff = Backoff::new();
        let now = Instant::now();
        backoff.failed_at("https://civitai.com/api/download/models/1", now);
        backoff.failed_at("https://huggingface.co/o/r/resolve/main/m.safetensors", now);

        backoff.forget_where(|url| url.contains("civitai"));
        assert!(backoff.may_try_at("https://civitai.com/api/download/models/1", now));
        assert!(!backoff.may_try_at("https://huggingface.co/o/r/resolve/main/m.safetensors", now));
    }
}
