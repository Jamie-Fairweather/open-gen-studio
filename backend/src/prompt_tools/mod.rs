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

pub(crate) use ensure::{check_tool_nodes_loaded, download_files};
pub use ensure::{http_files, list_models, model_for_run, model_ready, set_active_model};
/// The upload sweep's view of a library, for chat's sweep tests.
#[cfg(test)]
pub(crate) use io::unused_library_uploads;
pub use io::{discard_upload, paste_clipboard_image, save_temp_image, sweep as sweep_uploads};
pub(crate) use io::{
    displayed_size, is_library_upload, leftover_files as leftover_uploads, stage_controlnet_input,
    stage_img2img_input, stage_input_images, stage_mask_input, stage_segment_input,
    stage_style_input, stage_upscale_input, StagedInput,
};
pub(crate) use legacy::{legacy_files, legacy_node_dir, legacy_pack_files};
pub use legacy::{uninstall_legacy, LEGACY_NAME, LEGACY_PROVIDER_ID};
pub use models::PromptToolsModelId;
// Chat's agent (`crate::chat::agent::context`) writes its prompt guidance from these.
pub(crate) use prompts::family_guidance;
pub use run::{run_image_to_prompt, run_prompt_enhance};
pub(crate) use run::{strip_thinking, wait_for_text_or_cancel, TEXT_IDLE_TIMEOUT};
pub(crate) use sections::prompt_checklist;
pub use sections::typescript_sections_const;
pub(crate) use types::check_image_count;
pub use types::{
    PromptFormat, PromptTarget, PromptToolsModels, PromptToolsOutput, PromptToolsResult,
    RunImageToPromptArgs, RunPromptEnhanceArgs, IMAGE_TO_PROMPT_MAX_IMAGES,
};
pub use uninstall::uninstall;
// Chat's agent (`crate::chat::agent`) builds its raw-mode graph from the same parts.
pub(crate) use workflows::{
    loader_node, preview_any_node, random_seed, raw_text_generate_node, Sampling, ANSWER_SLOT,
    REASONING_SLOT,
};
