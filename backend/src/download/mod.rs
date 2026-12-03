mod controls;
mod http;
mod local;
mod transfer;

pub use crate::providers::{SETTING_CIVITAI_TOKEN, SETTING_HF_TOKEN};

#[allow(unused_imports)]
pub use controls::{
    clear_cancel, clear_pause, clear_transfer_controls, is_cancelled, is_paused,
    migrate_and_load_provider_tokens, request_cancel, request_pause, set_stored_civitai_token,
    set_stored_hf_token, sync_provider_tokens,
};
#[allow(unused_imports)]
pub use http::{remote_content_length, resolve_download_url, url_is_gated, url_is_gated_cached};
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
