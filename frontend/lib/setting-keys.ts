import type { SettingKey } from "@/lib/host"

/** Refine's default upscale model id - owned by Rust (`upscale::DEFAULT_UPSCALE_ID`). */
export { DEFAULT_UPSCALE_MODEL_ID } from "@/lib/generated/bindings"

export const SETTING_SELECTED_BLUEPRINT =
  "selected_blueprint_id" satisfies SettingKey
export const SETTING_GPU_VENDOR = "gpu_vendor" satisfies SettingKey
export const SETTING_NVIDIA_PORTABLE_OVERRIDE =
  "nvidia_portable_override" satisfies SettingKey
export const SETTING_GALLERY_OPEN = "ui_gallery_open" satisfies SettingKey
export const SETTING_ADVANCED_OPEN = "ui_advanced_open" satisfies SettingKey
export const SETTING_STUDIO_SESSION =
  "ui_studio_session_v1" satisfies SettingKey
/** `0` turns off the OS notification when work finishes in the background; on by default. */
export const SETTING_NOTIFY_WHEN_DONE = "notify_when_done" satisfies SettingKey
/**
 * `0` stops Export, Save as and drag-out from writing the prompt and settings into image
 * copies (A1111-style `parameters` text: a PNG text chunk, or EXIF `UserComment` in a
 * JPEG or WebP); on by default.
 */
export const SETTING_EXPORT_PARAMETERS =
  "export_parameters" satisfies SettingKey
/**
 * `0` makes Blueprints always use their standard model files; on by default, so a Blueprint
 * that offers a smaller copy (int8 on NVIDIA RTX 20-series and newer, nvfp4 on RTX 50)
 * downloads and runs it on a card that handles it well.
 */
export const SETTING_SMALLER_MODEL_FILES =
  "smaller_model_files" satisfies SettingKey
/**
 * The version "Skip this version" turned down: the launch update check stays quiet about it
 * (Check for updates in Settings still offers it).
 */
export const SETTING_UPDATE_SKIPPED_VERSION =
  "update_skipped_version" satisfies SettingKey
