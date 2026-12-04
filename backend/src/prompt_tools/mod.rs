//! Prompt Tools: Image→Prompt + Prompt Enhancer via Comfy utility workflows.
//! Bidirectional VRAM free around runs; text-only history collect (no gallery).

mod chatter;
mod ensure;
mod io;
mod prompts;
mod run;
mod sections;
mod types;
mod uninstall;
mod workflows;

pub(crate) use ensure::download_files;
pub use ensure::{
    install_qwenvl_python_deps, is_qwenvl_provider, list_weights, provider_ready, qwenvl_http_files,
};
pub use io::{discard_upload, paste_clipboard_image, save_temp_image, sweep as sweep_uploads};
pub(crate) use io::{
    displayed_size, is_saved_upload, leftover_files as leftover_uploads, stage_controlnet_input,
    stage_img2img_input, stage_mask_input, stage_style_input, stage_upscale_input, StagedInput,
};
pub use run::{run_image_to_prompt, run_prompt_enhance};
pub use sections::typescript_sections_const;
pub use types::{
    PromptFormat, PromptTarget, PromptToolsResult, PromptToolsWeightInfo, RunImageToPromptArgs,
    RunPromptEnhanceArgs, QWENVL_MODEL_ID,
};
pub use uninstall::uninstall;
