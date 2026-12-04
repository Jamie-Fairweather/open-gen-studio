//! GPU jobs: generate and Prompt Tools share one ComfyUI, so they run one at a time.
//!
//! Built like the Download Manager. The `jobs` table is the only record of where a job is:
//! commands insert rows or change them with `Db::transition_job` (which applies
//! `JobStatus::can_transition`), then wake the single worker. The worker takes the next queued
//! row by `queue_order`, runs it through the runner (with a crash guard) and records how it
//! ended the same way. The only state kept in memory is the running job's [`CancelToken`] and
//! the lane holds.

mod control;
mod lane;
mod queue;
mod runner;
mod summary;
mod worker;

pub use control::{
    cancel, cancel_all, emit_history_changed, enqueue, pause, pause_running, reorder,
    restore_on_startup, resume, snapshot,
};
pub use lane::{
    has_running_job, is_running, running_kind, set_hold, wait_for_running_job, CancelToken,
    LaneHold,
};
pub use queue::JobKind;
pub use summary::label_for_job_cached;
pub use worker::start_worker;
