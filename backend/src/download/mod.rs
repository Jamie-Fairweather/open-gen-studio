mod controls;
mod http;
mod job_control;
mod local;
mod transfer;

pub use crate::providers::{SETTING_CIVITAI_TOKEN, SETTING_HF_TOKEN};

#[allow(unused_imports)]
pub use controls::{
    migrate_and_load_provider_tokens, set_stored_civitai_token, set_stored_hf_token,
    sync_provider_tokens,
};
#[allow(unused_imports)]
pub use http::{
    gated_check_due, remote_content_length, resolve_download_url, url_is_gated, url_is_gated_cached,
};
#[allow(unused_imports)]
pub use job_control::{
    checkpoint, classify, current_control, pause_unmanaged, resume_unmanaged, run_output,
    run_output_timed, with_control, JobControl, Signal, StepError,
};
#[allow(unused_imports)]
pub use local::{check_sha256, is_sha256_hex, local_file_complete, local_file_len};
#[allow(unused_imports)]
pub use transfer::{
    already_downloaded, download_file, part_path, DownloadProgress, DownloadProgressStatus,
};
// Lets download-manager tests run a real transfer without an app handle.
#[cfg(test)]
pub(crate) use transfer::{fetch_to, RetryPolicy, TransferHooks};
