//! Live studio job worker threads (generate and Prompt Tools), by kind.
//!
//! A worker registers before its thread starts and leaves when the thread ends, even on a
//! panic, so this never lies the way DB rows can. The data-folder move uses it to wait until
//! every worker that isn't just waiting in the queue has stopped.

use std::sync::{Arc, Mutex};

/// Which studio worker a thread runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobWorkerKind {
    /// `generate` jobs.
    Generate,
    /// `prompt-tool` jobs (Image to Prompt, Prompt Enhancer).
    PromptTool,
}

/// Registry of live worker threads. Shared through `AppState`.
#[derive(Default)]
pub struct JobWorkers {
    live: Mutex<Vec<(String, JobWorkerKind)>>,
}

impl JobWorkers {
    /// Register a worker for `job_id`. Move the guard into the thread; it leaves on drop.
    pub fn enter(self: &Arc<Self>, job_id: &str, kind: JobWorkerKind) -> JobWorkerGuard {
        if let Ok(mut live) = self.live.lock() {
            live.push((job_id.to_string(), kind));
        }
        JobWorkerGuard {
            workers: Arc::clone(self),
            job_id: job_id.to_string(),
            kind,
        }
    }

    /// Job ids with a live worker of `kind`.
    pub fn job_ids(&self, kind: JobWorkerKind) -> Vec<String> {
        self.live
            .lock()
            .map(|live| {
                live.iter()
                    .filter(|(_, k)| *k == kind)
                    .map(|(id, _)| id.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// True while any worker for `job_id` is still running.
    pub fn is_live(&self, job_id: &str) -> bool {
        self.live
            .lock()
            .map(|live| live.iter().any(|(id, _)| id == job_id))
            .unwrap_or(false)
    }

    /// True when every live worker of `kind` passes `idle` (e.g. it is only waiting in the
    /// queue and holds no files).
    pub fn all_idle(&self, kind: JobWorkerKind, idle: impl Fn(&str) -> bool) -> bool {
        self.job_ids(kind).iter().all(|id| idle(id))
    }
}

/// Keeps a worker registered until dropped.
pub struct JobWorkerGuard {
    workers: Arc<JobWorkers>,
    job_id: String,
    kind: JobWorkerKind,
}

impl Drop for JobWorkerGuard {
    fn drop(&mut self) {
        if let Ok(mut live) = self.workers.live.lock() {
            if let Some(i) = live
                .iter()
                .position(|(id, k)| *id == self.job_id && *k == self.kind)
            {
                live.remove(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worker_leaves_when_its_thread_ends_even_on_panic() {
        let workers = Arc::new(JobWorkers::default());
        let guard = workers.enter("a", JobWorkerKind::Generate);
        let panicking = workers.enter("b", JobWorkerKind::PromptTool);
        assert_eq!(workers.job_ids(JobWorkerKind::Generate), vec!["a"]);
        assert_eq!(workers.job_ids(JobWorkerKind::PromptTool), vec!["b"]);

        let thread = std::thread::spawn(move || {
            let _guard = panicking;
            panic!("worker crashed");
        });
        assert!(thread.join().is_err());
        assert!(workers.job_ids(JobWorkerKind::PromptTool).is_empty());

        drop(guard);
        assert!(workers.job_ids(JobWorkerKind::Generate).is_empty());
    }

    #[test]
    fn two_workers_for_one_job_each_count() {
        let workers = Arc::new(JobWorkers::default());
        let first = workers.enter("a", JobWorkerKind::Generate);
        let second = workers.enter("a", JobWorkerKind::Generate);
        drop(first);
        assert_eq!(workers.job_ids(JobWorkerKind::Generate), vec!["a"]);
        assert!(workers.is_live("a"));
        drop(second);
        assert!(workers.job_ids(JobWorkerKind::Generate).is_empty());
        assert!(!workers.is_live("a"));
    }

    #[test]
    fn all_idle_checks_only_the_given_kind() {
        let workers = Arc::new(JobWorkers::default());
        let _waiting = workers.enter("waiting", JobWorkerKind::Generate);
        let _running = workers.enter("running", JobWorkerKind::PromptTool);
        let is_waiting = |id: &str| id == "waiting";
        assert!(workers.all_idle(JobWorkerKind::Generate, is_waiting));
        assert!(!workers.all_idle(JobWorkerKind::PromptTool, is_waiting));
    }
}
