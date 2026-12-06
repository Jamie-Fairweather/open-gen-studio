//! GPU jobs: generate, upscale and Prompt Tools share one ComfyUI, so they run one at a time.
//!
//! Built like the Download Manager. The `jobs` table is the only record of where a job is:
//! commands insert rows or change them with `Db::transition_job` (which applies
//! `JobStatus::can_transition`), then wake the single worker. The worker takes the next queued
//! row by `queue_order`, runs it through the runner (with a crash guard) and records how it
//! ended the same way. The only state kept in memory is the running job's [`CancelToken`] and
//! the lane holds, plus the record of which kind of model is on the graphics card
//! ([`vram`]).
//!
//! Pause and Cancel of the running job only ask it to stop. It keeps the lane until its run
//! returns, and only then does the worker record `paused` / `cancelled` (or `completed`, for
//! a pause that came after the work was done) and take the next job.

mod control;
mod lane;
mod queue;
mod runner;
mod summary;
pub(crate) mod vram;
mod worker;

pub use crate::db::JobKind;
pub use control::{
    cancel, clear, emit_history_changed, enqueue, enqueue_all_next, enqueue_next, pause,
    pause_running, reorder, restore_on_startup, resume, snapshot,
};
pub use lane::{
    has_running_job, is_running, running_kind, set_hold, wait_for_running_job, CancelToken,
    LaneHold,
};
pub use runner::on_job_thread;
pub use summary::{history_summary, job_chat_ref, label_for_job_cached, upscale_label};
pub use worker::start_worker;
