//! Fetching files: resumable transfers checked against their hashes, size and gated probes,
//! and the pause / cancel control every download step answers to. HTTP clients and
//! credentials come from [`crate::providers::http`].

mod check_progress;
mod controls;
mod job_control;
mod local;
mod probe;
mod transfer;

pub use check_progress::{with_check_reporter, FileCheckProgress};
pub use controls::{migrate_and_load_provider_tokens, sync_provider_tokens};
pub use job_control::{
    checkpoint, classify, current_control, pause_unmanaged, resume_unmanaged, run_output,
    run_output_timed, stop_reason, with_control, JobControl, Signal, StepError,
};
pub use local::{check_sha256, is_sha256_hex, local_file_complete, local_file_len, pinned_sha256};
pub use probe::{gated_check_due, remote_content_length, url_is_gated, url_is_gated_cached};
pub use transfer::{already_downloaded, download_file, part_path, DownloadProgress};
// Lets download-manager tests run a real transfer without an app handle.
#[cfg(test)]
pub(crate) use transfer::{fetch_to, RetryPolicy, TransferHooks};
