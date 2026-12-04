//! Queue rules with no app attached: job kinds, display order, reorder and launch restore.

use crate::db::{Job, JobStatus};
use std::collections::HashSet;

/// Which pipeline runs a GPU job (the `jobs.kind` column).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    /// Image generation from a Blueprint.
    Generate,
    /// Image to Prompt or Prompt Enhancer.
    PromptTool,
}

impl JobKind {
    /// Value stored in `jobs.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Generate => "generate",
            Self::PromptTool => "prompt-tool",
        }
    }

    /// Parse `jobs.kind`; `None` for a kind the worker can't run.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "generate" => Some(Self::Generate),
            "prompt-tool" => Some(Self::PromptTool),
            _ => None,
        }
    }
}

/// Active rows (already in `queue_order`) in the order the queue shows them: the job holding
/// the lane (running, else paused) first, then the waiting jobs.
pub(super) fn display_order(mut jobs: Vec<Job>) -> Vec<Job> {
    // Stable: each group keeps its queue order.
    jobs.sort_by_key(|job| match job.status {
        JobStatus::Running => 0,
        JobStatus::Paused => 1,
        _ => 2,
    });
    jobs
}

/// The whole queue's new order after the user reordered the waiting jobs: the job holding the
/// lane stays first, then `waiting` as given. Stored for every active job, so the order (the
/// running job's place included) survives a restart.
///
/// Fails unless `waiting` is exactly the queued jobs, each once.
pub(super) fn reordered_queue(active: &[Job], waiting: &[String]) -> Result<Vec<String>, String> {
    let queued: HashSet<&str> = active
        .iter()
        .filter(|j| j.status == JobStatus::Queued)
        .map(|j| j.id.as_str())
        .collect();
    let mut seen = HashSet::new();
    for id in waiting {
        if !queued.contains(id.as_str()) {
            return Err(format!("unknown waiting job: {id}"));
        }
        if !seen.insert(id.as_str()) {
            return Err("duplicate job id in reorder list".into());
        }
    }
    if seen.len() != queued.len() {
        return Err("reorder list must include every waiting job".into());
    }
    let mut order: Vec<String> = display_order(active.to_vec())
        .into_iter()
        .filter(|j| j.status != JobStatus::Queued)
        .map(|j| j.id)
        .collect();
    order.extend(waiting.iter().cloned());
    Ok(order)
}

/// The status each active row (in queue order) gets at launch.
///
/// A job that was running when the app quit or crashed comes back paused instead of starting
/// again by itself (no surprise GPU load, no crash loop, no duplicate images). The lane holds
/// one paused job, so only one row stays paused: the interrupted job, else the first paused
/// one. Any other paused row (older builds paused every queued job before a data-folder move)
/// goes back in the queue, so it can't stay stuck with no way to resume it.
pub(super) fn restore_plan(statuses: &[JobStatus]) -> Vec<JobStatus> {
    let holder = statuses
        .iter()
        .position(|s| *s == JobStatus::Running)
        .or_else(|| statuses.iter().position(|s| *s == JobStatus::Paused));
    statuses
        .iter()
        .enumerate()
        .map(|(i, status)| match status {
            JobStatus::Running | JobStatus::Paused if Some(i) == holder => JobStatus::Paused,
            JobStatus::Running | JobStatus::Paused => JobStatus::Queued,
            other => *other,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use JobStatus::*;

    fn job(id: &str, status: JobStatus) -> Job {
        Job {
            id: id.into(),
            status,
            kind: "generate".into(),
            params_json: "{}".into(),
            error: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn ids(jobs: &[Job]) -> Vec<&str> {
        jobs.iter().map(|j| j.id.as_str()).collect()
    }

    #[test]
    fn kinds_round_trip() {
        for kind in [JobKind::Generate, JobKind::PromptTool] {
            assert_eq!(JobKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(JobKind::parse("gen"), None);
    }

    #[test]
    fn the_lane_holder_shows_first_and_the_rest_keep_queue_order() {
        let shown = display_order(vec![
            job("b", Queued),
            job("run", Running),
            job("a", Queued),
        ]);
        assert_eq!(ids(&shown), ["run", "b", "a"]);
        let shown = display_order(vec![job("b", Queued), job("paused", Paused)]);
        assert_eq!(ids(&shown), ["paused", "b"]);
    }

    #[test]
    fn reorder_stores_the_running_job_first_then_the_new_waiting_order() {
        let active = [job("run", Running), job("a", Queued), job("b", Queued)];
        let order = reordered_queue(&active, &["b".into(), "a".into()]).unwrap();
        assert_eq!(order, ["run", "b", "a"]);
    }

    #[test]
    fn reorder_rejects_lists_that_are_not_the_waiting_jobs() {
        let active = [job("run", Running), job("a", Queued), job("b", Queued)];
        assert!(reordered_queue(&active, &["a".into()]).is_err());
        assert!(reordered_queue(&active, &["a".into(), "a".into()]).is_err());
        assert!(reordered_queue(&active, &["run".into(), "a".into(), "b".into()]).is_err());
        assert!(reordered_queue(&active, &["a".into(), "x".into()]).is_err());
    }

    #[test]
    fn an_interrupted_job_comes_back_paused_instead_of_running_again() {
        assert_eq!(
            restore_plan(&[Running, Queued, Queued]),
            [Paused, Queued, Queued]
        );
        // The queue was reordered, so a waiting job sorts ahead of the running one.
        assert_eq!(restore_plan(&[Queued, Running]), [Queued, Paused]);
        assert_eq!(restore_plan(&[Queued, Queued]), [Queued, Queued]);
    }

    #[test]
    fn only_one_job_stays_paused_and_the_rest_come_back_queued() {
        // What older builds left after a data-folder move: every active job paused.
        assert_eq!(
            restore_plan(&[Paused, Paused, Queued, Paused]),
            [Paused, Queued, Queued, Queued]
        );
        // The interrupted job holds the lane over an older paused one.
        assert_eq!(restore_plan(&[Paused, Running]), [Queued, Paused]);
    }
}
