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
pub use http::{remote_content_length, resolve_download_url, url_is_gated, url_is_gated_cached};
#[allow(unused_imports)]
pub use job_control::{
    checkpoint, classify, current_control, pause_unmanaged, resume_unmanaged, run_output,
    run_status, with_control, JobControl, Signal, StepError,
};
pub(crate) use local::finished_file_matches;
#[allow(unused_imports)]
pub use local::{local_file_complete, local_file_len, local_file_usable};
#[allow(unused_imports)]
pub use transfer::{
    already_downloaded, download_file, part_path, DownloadProgress, DownloadProgressStatus,
};
// Lets download-manager tests run a real transfer without an app handle.
#[cfg(test)]
pub(crate) use transfer::{fetch_to, TransferHooks};
