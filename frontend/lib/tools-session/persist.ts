import {
  IMAGE_TO_PROMPT_MAX_IMAGES,
  imageToPromptFields,
  isToolUpload,
  parseImageSetMode,
  type PromptFormatId,
  type PromptTargetId,
} from "@/lib/prompt-tools"
import type {
  PersistedImageToPrompt,
  PersistedPromptEnhance,
  ToolsSessionSource,
  ToolsSessionV1,
} from "./types"

const KNOWN_TOOLS_PATHS = new Set([
  "/tools",
  "/tools/image-to-prompt",
  "/tools/prompt-enhancer",
])

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v)
}

function asString(v: unknown, fallback = ""): string {
  return typeof v === "string" ? v : fallback
}

function asBool(v: unknown, fallback = false): boolean {
  return typeof v === "boolean" ? v : fallback
}

function asJobId(v: unknown): string | null {
  return typeof v === "string" && v.trim() ? v : null
}

/** True for the three Prompt Tools routes we persist. */
export function isKnownToolsPath(
  path: string | null | undefined
): path is string {
  return Boolean(path && KNOWN_TOOLS_PATHS.has(path))
}

/** Current tools route, or null when not on /tools (so reopen stays on image). */
export function currentToolsPath(): string | null {
  if (typeof window === "undefined") return null
  const path = window.location.pathname
  return isKnownToolsPath(path) ? path : null
}

function parseFormat(v: unknown): PromptFormatId {
  const s = asString(v, "general")
  if (s === "structured" || s === "graphicDesign" || s === "json") return s
  return "general"
}

function parseTarget(v: unknown): PromptTargetId {
  const s = asString(v, "auto")
  if (
    s === "flux" ||
    s === "stableDiffusion" ||
    s === "ideogram" ||
    s === "qwenImage" ||
    s === "zImageKrea"
  ) {
    return s
  }
  return "auto"
}

/**
 * Saved Image to Prompt images, in order: the `imagePaths` list, or the one `imagePath`
 * an older build saved. Uploads are left out (they are deleted at launch, and older builds
 * saved them), as are blanks, repeats and anything past the cap.
 */
function parseImagePaths(o: Record<string, unknown>): string[] {
  const raw: unknown[] = Array.isArray(o.imagePaths)
    ? o.imagePaths
    : [o.imagePath]
  const paths: string[] = []
  for (const p of raw) {
    if (typeof p !== "string" || !p.trim() || isToolUpload(p)) continue
    if (!paths.includes(p)) paths.push(p)
  }
  return paths.slice(0, IMAGE_TO_PROMPT_MAX_IMAGES)
}

function parseImageToPrompt(raw: unknown): PersistedImageToPrompt {
  const o = isRecord(raw) ? raw : {}
  const format = parseFormat(o.format)
  const result = asString(o.result)
  const imagePaths = parseImagePaths(o)
  const imageMode = parseImageSetMode(o.imageMode)
  // A saved `previewUrl` (older builds) is ignored: it is an asset URL holding the image's
  // full path, so it would go stale when the data folder moves. The host stores the paths
  // relative to the data folder and hands them back whole; previews are made from them.
  return {
    imagePaths,
    imageMode,
    format,
    target: parseTarget(o.target),
    result,
    negative: typeof o.negative === "string" ? o.negative : null,
    // `result` is the source of truth; stored `fields` from older builds could
    // disagree with it (edits never reached the text, missing sections).
    fields: imageToPromptFields(result, format, imagePaths.length, imageMode),
    galleryOpen: asBool(o.galleryOpen),
    thinking: asBool(o.thinking),
    jobId: asJobId(o.jobId),
  }
}

function parsePromptEnhance(raw: unknown): PersistedPromptEnhance {
  const o = isRecord(raw) ? raw : {}
  return {
    input: asString(o.input),
    result: asString(o.result),
    negative: typeof o.negative === "string" ? o.negative : null,
    target: parseTarget(o.target),
    mode: asString(o.mode, "expand") || "expand",
    styleLook: asString(o.styleLook, "cinematic") || "cinematic",
    thinking: asBool(o.thinking),
    jobId: asJobId(o.jobId),
  }
}

/** Snapshot Prompt Tools controls for SQLite. */
export function serializeToolsSession(
  state: ToolsSessionSource
): ToolsSessionV1 {
  return {
    toolsPath: currentToolsPath(),
    imageToPrompt: {
      // An upload is a temporary copy (possibly a personal photo): never saved.
      imagePaths: state.imageToPrompt.imagePaths.filter(
        (p) => !isToolUpload(p)
      ),
      imageMode: state.imageToPrompt.imageMode,
      format: state.imageToPrompt.format,
      target: state.imageToPrompt.target,
      result: state.imageToPrompt.result,
      negative: state.imageToPrompt.negative,
      fields: state.imageToPrompt.fields,
      galleryOpen: state.imageToPrompt.galleryOpen,
      thinking: state.imageToPrompt.thinking,
      jobId: state.imageToPrompt.jobId,
    },
    promptEnhance: {
      input: state.promptEnhance.input,
      result: state.promptEnhance.result,
      negative: state.promptEnhance.negative,
      target: state.promptEnhance.target,
      mode: state.promptEnhance.mode,
      styleLook: state.promptEnhance.styleLook,
      thinking: state.promptEnhance.thinking,
      jobId: state.promptEnhance.jobId,
    },
  }
}

/** Coerce persisted tools-session JSON; unknown paths / formats fall back. */
export function parseToolsSessionFields(
  data: Record<string, unknown>
): ToolsSessionV1 {
  const toolsPath = asString(data.toolsPath).trim() || null
  return {
    toolsPath: isKnownToolsPath(toolsPath) ? toolsPath : null,
    imageToPrompt: parseImageToPrompt(data.imageToPrompt),
    promptEnhance: parsePromptEnhance(data.promptEnhance),
  }
}
