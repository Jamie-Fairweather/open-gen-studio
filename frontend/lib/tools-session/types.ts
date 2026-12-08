import type {
  ImageSetModeId,
  PromptFormatId,
  PromptTargetId,
  StructuredFields,
} from "@/lib/prompt-tools"

/**
 * Image-to-prompt fields written to the tools session file. No preview URLs: they are
 * made from `imagePaths` when shown, so nothing saved names the data folder.
 */
export type PersistedImageToPrompt = {
  /**
   * The images, in order, uploads left out (they are deleted at launch). The host stores
   * each relative to the data folder (`db::settings`) and returns them whole, so they
   * survive a data-folder move. Keep the field name in step with Rust. Sessions from
   * older builds saved one `imagePath`, read as a list of one.
   */
  imagePaths: string[]
  /** What to write from several images; "common" when a session from an older build has none. */
  imageMode: ImageSetModeId
  format: PromptFormatId
  target: PromptTargetId
  result: string
  negative: string | null
  fields: StructuredFields | null
  galleryOpen: boolean
  /** "Think first" for this tool's runs; false when a session from an older build has none. */
  thinking: boolean
  /**
   * The Prompt Tools job this panel is waiting on. Kept so a restart can find the job
   * again and show it (or its result) on this panel.
   */
  jobId: string | null
}

/** Prompt-enhance fields written to the tools session file. */
export type PersistedPromptEnhance = {
  input: string
  result: string
  negative: string | null
  target: PromptTargetId
  mode: string
  styleLook: string
  /** "Think first" for this tool's runs; false when a session from an older build has none. */
  thinking: boolean
  /**
   * The Prompt Tools job this panel is waiting on. Kept so a restart can find the job
   * again and show it (or its result) on this panel.
   */
  jobId: string | null
}

/** On-disk tools session (v1). `toolsPath` is the last Tools route. */
export type ToolsSessionV1 = {
  toolsPath: string | null
  imageToPrompt: PersistedImageToPrompt
  promptEnhance: PersistedPromptEnhance
}

/** Live store slice `serializeToolsSession` reads (same fields, not versioned). */
export type ToolsSessionSource = {
  /**
   * The last Studio page open (the store's `lastStudioPath`): saved as `toolsPath` when it
   * is a Tools page, so a restart reopens it even when the app was closed in Chat. None
   * saves no Tools page.
   */
  lastStudioPath?: string
  imageToPrompt: {
    imagePaths: string[]
    imageMode: ImageSetModeId
    format: PromptFormatId
    target: PromptTargetId
    result: string
    negative: string | null
    fields: StructuredFields | null
    galleryOpen: boolean
    thinking: boolean
    jobId: string | null
  }
  promptEnhance: {
    input: string
    result: string
    negative: string | null
    target: PromptTargetId
    mode: string
    styleLook: string
    thinking: boolean
    jobId: string | null
  }
}
