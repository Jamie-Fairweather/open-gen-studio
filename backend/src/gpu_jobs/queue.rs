//! Queue rules with no app attached: display order, reorder and launch restore.

use crate::db::{Job, JobStatus};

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

/// The whole queue's new order after the user moved the waiting job `id` to `to_index` among
/// the waiting jobs (past the end means last). The job holding the lane stays first and the
/// other waiting jobs keep their order around the moved one. Stored for every active job, so
/// the order (the running job's place included) survives a restart.
///
/// A move names one job rather than the whole list, so it still applies when the worker
/// started a waiting job, or a new job was queued, after the user last saw the queue.
///
/// Fails when `id` is not waiting any more: it started, finished or was cancelled meanwhile.
pub(super) fn moved_queue(
    active: &[Job],
    id: &str,
    to_index: usize,
) -> Result<Vec<String>, String> {
    let shown = display_order(active.to_vec());
    match shown.iter().find(|j| j.id == id).map(|j| j.status) {
        Some(JobStatus::Queued) => {}
        Some(_) => return Err("That job has already started, so it can't be moved.".into()),
        None => return Err("That job is no longer in the queue.".into()),
    }
    let (waiting, holders): (Vec<Job>, Vec<Job>) = shown
        .into_iter()
        .partition(|j| j.status == JobStatus::Queued);
    let mut waiting: Vec<String> = waiting
        .into_iter()
        .map(|j| j.id)
        .filter(|w| w != id)
        .collect();
    waiting.insert(to_index.min(waiting.len()), id.to_string());
    let mut order: Vec<String> = holders.into_iter().map(|j| j.id).collect();
    order.extend(waiting);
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
    use crate::db::JobKind;
    use JobStatus::*;

    fn job(id: &str, status: JobStatus) -> Job {
        Job {
            id: id.into(),
            status,
            kind: JobKind::Generate,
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
        for kind in [JobKind::Generate, JobKind::PromptTools] {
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
    fn a_move_keeps_the_lane_holder_first_and_the_other_waiting_jobs_in_order() {
        let active = [
            job("run", Running),
            job("a", Queued),
            job("b", Queued),
            job("c", Queued),
        ];
        assert_eq!(
            moved_queue(&active, "c", 0).unwrap(),
            ["run", "c", "a", "b"]
        );
        assert_eq!(
            moved_queue(&active, "a", 1).unwrap(),
            ["run", "b", "a", "c"]
        );
        assert_eq!(
            moved_queue(&active, "a", 2).unwrap(),
            ["run", "b", "c", "a"]
        );
        // Past the end means last; its own place changes nothing.
        assert_eq!(
            moved_queue(&active, "a", 99).unwrap(),
            ["run", "b", "c", "a"]
        );
        assert_eq!(
            moved_queue(&active, "b", 1).unwrap(),
            ["run", "a", "b", "c"]
        );
    }

    #[test]
    fn a_move_still_applies_after_the_worker_started_the_next_job() {
        // The user saw a, b, c waiting and dragged c to the front; meanwhile a started.
        let active = [job("a", Running), job("b", Queued), job("c", Queued)];
        assert_eq!(moved_queue(&active, "c", 0).unwrap(), ["a", "c", "b"]);
        // A job queued after the user looked stays behind the others.
        let active = [job("b", Queued), job("c", Queued), job("new", Queued)];
        assert_eq!(moved_queue(&active, "c", 0).unwrap(), ["c", "b", "new"]);
    }

    #[test]
    fn a_job_that_is_not_waiting_cannot_move() {
        let active = [job("run", Running), job("paused", Paused), job("a", Queued)];
        for id in ["run", "paused"] {
            assert!(moved_queue(&active, id, 1)
                .unwrap_err()
                .contains("already started"));
        }
        assert!(moved_queue(&active, "gone", 0)
            .unwrap_err()
            .contains("no longer in the queue"));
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
