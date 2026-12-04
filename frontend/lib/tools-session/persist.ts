import {
  imageToPromptFields,
  isToolUpload,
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

function parseImageToPrompt(raw: unknown): PersistedImageToPrompt {
  const o = isRecord(raw) ? raw : {}
  const format = parseFormat(o.format)
  const result = asString(o.result)
  // Uploads are deleted at launch (older builds saved them): don't point at a gone file.
  const imagePath =
    typeof o.imagePath === "string" && !isToolUpload(o.imagePath)
      ? o.imagePath
      : null
  // A saved `previewUrl` (older builds) is ignored: it is an asset URL holding the image's
  // full path, so it would go stale when the data folder moves. The host stores
  // `imagePath` relative to the data folder and hands it back whole; the preview is made
  // from it on restore.
  return {
    imagePath,
    format,
    target: parseTarget(o.target),
    result,
    negative: typeof o.negative === "string" ? o.negative : null,
    // `result` is the source of truth; stored `fields` from older builds could
    // disagree with it (edits never reached the text, missing sections).
    fields: imageToPromptFields(result, format),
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
      imagePath: isToolUpload(state.imageToPrompt.imagePath)
        ? null
        : state.imageToPrompt.imagePath,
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
