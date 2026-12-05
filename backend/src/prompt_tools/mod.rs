//! Prompt Tools: Image→Prompt + Prompt Enhancer on Qwen3.5 (9B or 4B), run by ComfyUI's
//! built-in `TextGenerateV2` node. Bidirectional VRAM free around runs; text-only history
//! collect (no gallery).

mod chatter;
mod ensure;
mod io;
mod legacy;
mod models;
mod prompts;
mod run;
mod sections;
mod types;
mod uninstall;
mod workflows;

pub(crate) use ensure::download_files;
pub use ensure::{http_files, list_models, model_for_run, model_ready, set_active_model};
pub use io::{discard_upload, paste_clipboard_image, save_temp_image, sweep as sweep_uploads};
pub(crate) use io::{
    displayed_size, is_saved_upload, leftover_files as leftover_uploads, stage_controlnet_input,
    stage_img2img_input, stage_mask_input, stage_segment_input, stage_style_input,
    stage_upscale_input, StagedInput,
};
pub(crate) use legacy::{legacy_files, legacy_node_dir, legacy_pack_files};
pub use legacy::{uninstall_legacy, LEGACY_NAME, LEGACY_PROVIDER_ID};
pub use models::PromptToolsModelId;
pub use run::{run_image_to_prompt, run_prompt_enhance};
pub use sections::typescript_sections_const;
pub(crate) use types::check_image_count;
pub use types::{
    PromptFormat, PromptTarget, PromptToolsModels, PromptToolsOutput, PromptToolsResult,
    RunImageToPromptArgs, RunPromptEnhanceArgs, IMAGE_TO_PROMPT_MAX_IMAGES,
};
pub use uninstall::uninstall;
