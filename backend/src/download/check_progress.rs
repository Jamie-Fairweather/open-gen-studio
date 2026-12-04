//! How far a file's hash check has got, for the screens.
//!
//! Checking a big download against its pinned SHA-256 reads the whole file again, which can
//! take a while. The download worker installs a reporter for each step
//! ([`with_check_reporter`]); the hashing inside the step (a finished download, a file
//! already on disk, the ComfyUI archive before Extract) reports to it, so the step reads
//! "Checking…" with its own percent instead of a frozen 100%. Work outside the download
//! manager has no reporter, and its checks report nowhere.

use serde::{Deserialize, Serialize};
use specta::Type;
use std::cell::RefCell;
use std::rc::Rc;

/// A file being checked against its pinned SHA-256: how much of it has been read so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FileCheckProgress {
    /// The file's name, without its folder.
    pub file: String,
    /// Bytes read and hashed so far.
    pub checked: u64,
    /// The file's size.
    pub size: u64,
}

/// Hears every check on its thread: `Some` as a check goes, `None` once it has ended.
type Reporter = Rc<dyn Fn(Option<&FileCheckProgress>)>;

thread_local! {
    static REPORTER: RefCell<Option<Reporter>> = const { RefCell::new(None) };
}

/// Puts the previous reporter back when dropped, also when `f` panics.
struct Restore(Option<Reporter>);

impl Drop for Restore {
    fn drop(&mut self) {
        let previous = self.0.take();
        REPORTER.with(|r| *r.borrow_mut() = previous);
    }
}

/// Run `f` with `reporter` hearing every hash check `f` runs on this thread: a `Some` as
/// each check goes (throttled, see [`super::local::CHECK_PROGRESS_INTERVAL`]), then `None`
/// once it ends, whether the file passed, failed or could not be read.
pub fn with_check_reporter<T>(
    reporter: impl Fn(Option<&FileCheckProgress>) + 'static,
    f: impl FnOnce() -> T,
) -> T {
    let previous = REPORTER.with(|r| r.borrow_mut().replace(Rc::new(reporter)));
    let _restore = Restore(previous);
    f()
}

/// Tell this thread's reporter how a check stands (nothing happens without one).
pub(crate) fn report(progress: Option<&FileCheckProgress>) {
    // Cloned out first, so a reporter that itself hashes a file can't hit a busy RefCell.
    let reporter = REPORTER.with(|r| r.borrow().clone());
    if let Some(reporter) = reporter {
        reporter(progress);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_go_to_the_installed_reporter_and_stop_after() {
        let heard = Rc::new(RefCell::new(Vec::new()));
        let sink = heard.clone();
        let progress = FileCheckProgress {
            file: "a.bin".into(),
            checked: 1,
            size: 2,
        };
        with_check_reporter(
            move |p| sink.borrow_mut().push(p.cloned()),
            || {
                report(Some(&progress));
                report(None);
            },
        );
        // Outside `with_check_reporter` nothing is listening any more.
        report(Some(&progress));
        assert_eq!(*heard.borrow(), vec![Some(progress), None]);
    }
}
