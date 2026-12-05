//! OS spell suggestions for the custom editable context menu.
//!
//! On Windows the system spell checker runs on one thread of its own, in the user's language.
//! Requests reach it through a short queue; when that is full the menu simply gets no
//! suggestions, so a burst of right-clicks never makes a command wait on the queue.

// Elsewhere there is no spell thread; the queue and language helpers only run in tests.
#![cfg_attr(not(windows), allow(dead_code))]

use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::time::Duration;

/// Longest the context menu waits for suggestions.
const REPLY_TIMEOUT: Duration = Duration::from_millis(800);

/// Requests that may wait for the spell thread. More than this are answered with no
/// suggestions at once.
const QUEUE_DEPTH: usize = 8;

/// Most suggestions the menu shows.
const MAX_SUGGESTIONS: usize = 5;

/// One word for the spell thread, and where to send its suggestions.
struct Job {
    word: String,
    reply: SyncSender<Result<Vec<String>, String>>,
}

/// Hand `word` to the spell thread behind `queue` and wait up to `timeout` for its answer.
/// Never waits on the queue itself: when it is full the answer is no suggestions.
fn ask(queue: &SyncSender<Job>, word: &str, timeout: Duration) -> Result<Vec<String>, String> {
    // Room for the one answer, so a late answer after the timeout never blocks the thread.
    let (reply, answer) = mpsc::sync_channel(1);
    let job = Job {
        word: word.to_string(),
        reply,
    };
    match queue.try_send(job) {
        Ok(()) => {}
        Err(TrySendError::Full(_)) => {
            log::debug!("spellcheck busy; no suggestions this time");
            return Ok(Vec::new());
        }
        Err(TrySendError::Disconnected(_)) => return Err("spellcheck worker stopped".into()),
    }
    answer
        .recv_timeout(timeout)
        .map_err(|_| "spellcheck timed out".to_string())?
}

/// Spell-check languages to try, best first: each of the user's `preferred` languages
/// (BCP-47 tags such as `de-CH`) followed by its base language (`de`), then English as a last
/// resort. Repeats are dropped, ignoring case.
fn language_candidates(preferred: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut push = |tag: &str| {
        let tag = tag.trim();
        if !tag.is_empty() && !out.iter().any(|t| t.eq_ignore_ascii_case(tag)) {
            out.push(tag.to_string());
        }
    };
    for tag in preferred {
        push(tag);
        if let Some((base, _)) = tag.split_once('-') {
            push(base);
        }
    }
    for tag in ["en-US", "en-GB", "en"] {
        push(tag);
    }
    out
}

/// Keep the suggestions worth showing for `word`: not empty, not the word itself (any case),
/// at most [`MAX_SUGGESTIONS`].
fn keep_suggestions(word: &str, suggestions: impl IntoIterator<Item = String>) -> Vec<String> {
    let word = word.to_lowercase();
    suggestions
        .into_iter()
        .filter(|s| !s.is_empty() && s.to_lowercase() != word)
        .take(MAX_SUGGESTIONS)
        .collect()
}

#[cfg(windows)]
mod windows_impl {
    use super::{ask, keep_suggestions, language_candidates, Job, QUEUE_DEPTH, REPLY_TIMEOUT};
    use std::sync::mpsc::{self, SyncSender};
    use std::sync::OnceLock;
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Globalization::{
        GetUserDefaultLocaleName, GetUserPreferredUILanguages, ISpellChecker, ISpellCheckerFactory,
        SpellCheckerFactory, MUI_LANGUAGE_NAME,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };

    /// Longest locale name Windows returns, with its null (`LOCALE_NAME_MAX_LENGTH`).
    const LOCALE_NAME_MAX: usize = 85;

    /// The spell thread's queue. `None` when the thread could not be started.
    static QUEUE: OnceLock<Option<SyncSender<Job>>> = OnceLock::new();

    /// The spell thread's queue, starting the thread on first use.
    pub(super) fn queue() -> Option<&'static SyncSender<Job>> {
        QUEUE
            .get_or_init(|| {
                let (tx, rx) = mpsc::sync_channel::<Job>(QUEUE_DEPTH);
                // SpellChecker COM objects are apartment-threaded; keep one on its own thread.
                let spawned =
                    std::thread::Builder::new()
                        .name("spellcheck".into())
                        .spawn(move || {
                            // SAFETY: called once, first thing on this new thread.
                            unsafe {
                                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                            }
                            let checker = create_checker();
                            if let Err(e) = &checker {
                                log::warn!("spellcheck unavailable: {e}");
                            }
                            // Answer every job, with the reason when there is no checker, so
                            // callers never wait out the timeout.
                            while let Ok(job) = rx.recv() {
                                let answer = match &checker {
                                    Ok(checker) => suggest_with(checker, &job.word),
                                    Err(e) => Err(e.clone()),
                                };
                                let _ = job.reply.try_send(answer);
                            }
                        });
                match spawned {
                    Ok(_) => Some(tx),
                    Err(e) => {
                        log::warn!("could not start the spellcheck thread: {e}");
                        None
                    }
                }
            })
            .as_ref()
    }

    /// The user's languages, best first: the display languages they chose in Windows, then
    /// the locale their region settings use.
    fn user_languages() -> Vec<String> {
        let mut tags = preferred_ui_languages();
        let mut buf = [0u16; LOCALE_NAME_MAX];
        // SAFETY: `buf` is a writable buffer of the length passed with it.
        let len = unsafe { GetUserDefaultLocaleName(&mut buf) };
        if len > 1 {
            tags.push(String::from_utf16_lossy(&buf[..len as usize - 1]));
        }
        tags
    }

    /// `GetUserPreferredUILanguages` as tags (`["de-DE", "en-US"]`); empty if it fails.
    fn preferred_ui_languages() -> Vec<String> {
        let mut count = 0u32;
        let mut len = 0u32;
        // SAFETY: the first call only reports the buffer length; the second fills a buffer of
        // exactly that length.
        unsafe {
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut len).is_err()
                || len == 0
            {
                return Vec::new();
            }
            let mut buf = vec![0u16; len as usize];
            if GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
            )
            .is_err()
            {
                return Vec::new();
            }
            // A list of null-terminated names, ended by an empty one.
            buf.split(|c| *c == 0)
                .filter(|s| !s.is_empty())
                .map(String::from_utf16_lossy)
                .collect()
        }
    }

    fn create_checker() -> Result<ISpellChecker, String> {
        // SAFETY: COM was initialised on this thread before the checker is made.
        unsafe {
            let factory: ISpellCheckerFactory =
                CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("spell checker factory: {e}"))?;

            for tag in language_candidates(&user_languages()) {
                let wide: Vec<u16> = tag.encode_utf16().chain(std::iter::once(0)).collect();
                let pcw = PCWSTR(wide.as_ptr());
                if factory
                    .IsSupported(pcw)
                    .map(|v| v.as_bool())
                    .unwrap_or(false)
                {
                    log::info!("spellcheck language: {tag}");
                    return factory
                        .CreateSpellChecker(pcw)
                        .map_err(|e| format!("create spell checker: {e}"));
                }
            }
            Err("no supported spellcheck language".into())
        }
    }

    fn suggest_with(checker: &ISpellChecker, word: &str) -> Result<Vec<String>, String> {
        let word = word.trim();
        if word.is_empty() || word.chars().count() > 64 {
            return Ok(Vec::new());
        }

        // SAFETY: `wide` is null-terminated and outlives the call; each string the enumerator
        // hands back is freed once, after it is copied.
        unsafe {
            let wide: Vec<u16> = word.encode_utf16().chain(std::iter::once(0)).collect();
            let pcw = PCWSTR(wide.as_ptr());

            // Suggest returns S_FALSE + the same word when correctly spelled.
            let enum_str = checker.Suggest(pcw).map_err(|e| e.to_string())?;
            let mut raw = Vec::new();
            loop {
                let mut buf = [PWSTR::null()];
                let mut fetched = 0u32;
                let next_hr = enum_str.Next(&mut buf, Some(&mut fetched));
                if fetched == 0 || buf[0].is_null() {
                    break;
                }
                raw.push(buf[0].to_string().unwrap_or_default());
                CoTaskMemFree(Some(buf[0].as_ptr() as *const _));
                // Enough even if some turn out to be the word itself.
                if raw.len() > super::MAX_SUGGESTIONS * 2 || next_hr.is_err() {
                    break;
                }
            }
            Ok(keep_suggestions(word, raw))
        }
    }

    pub fn suggest(word: &str) -> Result<Vec<String>, String> {
        let queue = queue().ok_or("spellcheck unavailable")?;
        ask(queue, word, REPLY_TIMEOUT)
    }
}

#[cfg(not(windows))]
mod stub {
    pub fn suggest(_word: &str) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
}

#[cfg(windows)]
pub use windows_impl::suggest;

#[cfg(not(windows))]
pub use stub::suggest;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_full_queue_answers_at_once_with_no_suggestions() {
        // A spell thread stuck on a slow word: nothing reads the queue.
        let (queue, _stuck) = mpsc::sync_channel::<Job>(1);
        let (reply, _) = mpsc::sync_channel(1);
        queue
            .try_send(Job {
                word: "first".into(),
                reply,
            })
            .unwrap();

        let started = Instant::now();
        let answer = ask(&queue, "second", Duration::from_secs(30));
        assert_eq!(answer, Ok(Vec::new()));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "waited on the full queue"
        );
    }

    #[test]
    fn a_stopped_thread_is_an_error_not_a_wait() {
        let (queue, thread) = mpsc::sync_channel::<Job>(1);
        drop(thread);
        assert_eq!(
            ask(&queue, "word", Duration::from_secs(30)),
            Err("spellcheck worker stopped".into())
        );
    }

    #[test]
    fn the_thread_answer_comes_back() {
        let (queue, jobs) = mpsc::sync_channel::<Job>(1);
        std::thread::spawn(move || {
            let job = jobs.recv().unwrap();
            let _ = job.reply.send(Ok(vec![format!("{}e", job.word)]));
        });
        assert_eq!(
            ask(&queue, "nic", Duration::from_secs(5)),
            Ok(vec!["nice".to_string()])
        );
    }

    #[test]
    fn a_slow_answer_times_out_and_never_blocks_the_thread() {
        let (queue, jobs) = mpsc::sync_channel::<Job>(1);
        let (answered_tx, answered) = mpsc::channel();
        std::thread::spawn(move || {
            let job = jobs.recv().unwrap();
            std::thread::sleep(Duration::from_millis(100));
            // The asker gave up; answering still returns at once.
            let _ = job.reply.try_send(Ok(Vec::new()));
            answered_tx.send(()).unwrap();
        });
        assert_eq!(
            ask(&queue, "word", Duration::from_millis(10)),
            Err("spellcheck timed out".into())
        );
        assert!(answered.recv_timeout(Duration::from_secs(5)).is_ok());
    }

    #[test]
    fn the_users_languages_come_before_english() {
        let preferred = vec!["de-CH".to_string(), "fr-FR".to_string()];
        assert_eq!(
            language_candidates(&preferred),
            ["de-CH", "de", "fr-FR", "fr", "en-US", "en-GB", "en"]
        );
    }

    #[test]
    fn repeated_languages_are_tried_once() {
        let preferred = vec![
            "en-GB".to_string(),
            "EN-gb".to_string(),
            " ".to_string(),
            "en-US".to_string(),
        ];
        assert_eq!(language_candidates(&preferred), ["en-GB", "en", "en-US"]);
        assert_eq!(language_candidates(&[]), ["en-US", "en-GB", "en"]);
    }

    #[test]
    fn suggestions_drop_the_word_itself_and_stop_at_five() {
        let raw = ["Nic", "", "nice", "nick", "nicer", "nib", "nil", "nit"].map(String::from);
        assert_eq!(
            keep_suggestions("nic", raw),
            ["nice", "nick", "nicer", "nib", "nil"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn suggests_for_misspelling() {
        // The first word also starts the spell thread and loads the dictionary, which can take
        // longer than the menu's deadline on a cold, busy machine (a fresh CI runner). This
        // test is about the Windows spell checker, not the deadline, so it waits longer.
        let queue = windows_impl::queue().expect("spell thread");
        let suggestions = ask(queue, "nic", Duration::from_secs(30)).expect("spellcheck");
        assert!(
            suggestions.iter().any(|s| s.eq_ignore_ascii_case("nice")),
            "expected 'nice' in {suggestions:?}"
        );
    }
}
