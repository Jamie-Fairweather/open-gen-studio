//! User (Mine) LoRA packs, plus the Official helper LoRAs that power a Blueprint feature
//! (multi-arch variants). Files live in the shared `models/loras/` library; manifests are
//! metadata only.

mod catalog;
mod install;
mod types;
mod uninstall;
mod user;

#[cfg(test)]
pub(crate) use catalog::pack_files_in;
pub(crate) use catalog::{download_files, pack_files, unreadable_packs};
pub use catalog::{get_lora, list_broken_loras, list_loras, official_dir, open_user_loras_dir};
pub use install::variant_download;
pub use types::{BrokenLoraPack, LoraPack, SaveUserLoraArgs};
pub use uninstall::uninstall_variant;
pub use user::{
    check_stack_for_generate, clear_user_lora_thumbnail, delete_user_lora,
    resolve_stack_for_generate, save_user_lora, set_user_lora_thumbnail, StackTarget,
};
