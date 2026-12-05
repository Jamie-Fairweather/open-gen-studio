//! Keep a panicking command from taking the whole app down.
//!
//! The webview's calls arrive on the main thread inside a WebView2 callback, and Rust can't
//! unwind through that callback: a panic in a command run there aborts the process at once
//! (`panic in a function that cannot unwind`, exit `0xc0000409`), with no message and nothing
//! saved. [`catch_command_panics`] wraps the invoke handler so that panic is logged and the
//! call's promise is rejected with an error the screen can show instead.
//!
//! Async commands run on Tokio, where a panic only ends that task, and
//! `run_blocking` already reports one as an error.

use std::any::Any;
use std::panic::{catch_unwind, AssertUnwindSafe};
use tauri::ipc::Invoke;
use tauri::Runtime;

/// What the screen is told when a command panicked; the log has the details.
const PANIC_ERROR: &str =
    "Something went wrong inside Open Gen Studio. Try again; if it keeps happening, \
     the log file has the details (Settings > About > Open logs folder).";

/// Wrap `handler` (the app's invoke handler) so a command that panics rejects its call with
/// [`PANIC_ERROR`] instead of aborting the app.
pub(crate) fn catch_command_panics<R: Runtime>(
    handler: impl Fn(Invoke<R>) -> bool + Send + Sync + 'static,
) -> impl Fn(Invoke<R>) -> bool + Send + Sync + 'static {
    move |invoke| {
        let resolver = invoke.resolver.clone();
        let command = invoke.message.command().to_string();
        guarded(
            || handler(invoke),
            |detail| {
                log::error!("command `{command}` panicked: {detail}");
                // The command may have answered before it panicked, and Tauri panics when a
                // call is answered twice: that one is caught too, and the call stays answered.
                let _ = catch_unwind(AssertUnwindSafe(|| resolver.reject(PANIC_ERROR)));
                // The command exists (it ran), so don't let Tauri report it as unknown.
                true
            },
        )
    }
}

/// Run `work`; when it panics, run `on_panic` with the panic message instead.
fn guarded<T>(work: impl FnOnce() -> T, on_panic: impl FnOnce(String) -> T) -> T {
    match catch_unwind(AssertUnwindSafe(work)) {
        Ok(value) => value,
        Err(payload) => on_panic(panic_detail(payload.as_ref())),
    }
}

/// The message a panic was raised with (`panic!("…")` gives a `&str` or a `String`).
fn panic_detail(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|s| s.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "unknown panic".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_becomes_the_fallback_with_its_message() {
        let got = guarded(
            || -> bool { panic!("state() called before manage() for AppState") },
            |detail| {
                assert!(detail.contains("before manage()"), "{detail}");
                true
            },
        );
        assert!(got);

        let formatted = guarded(|| -> String { panic!("job {} failed", 7) }, |detail| detail);
        assert_eq!(formatted, "job 7 failed");
    }

    #[test]
    fn work_that_returns_is_passed_through() {
        assert!(!guarded(|| false, |_| unreachable!("no panic")));
    }

    #[test]
    fn unknown_payloads_still_get_a_message() {
        let detail = guarded(
            || -> String { std::panic::panic_any(42_u8) },
            |detail| detail,
        );
        assert_eq!(detail, "unknown panic");
    }
}
