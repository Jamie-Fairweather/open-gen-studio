import { isTauri, setSetting } from "@/lib/host"
import {
  parseImageSessionFields,
  serializeImageSession,
} from "@/lib/blueprint-session/image-persist"
import { blueprintSession } from "@/lib/blueprint-session/state"
import type {
  ImageSessionSource,
  ImageSessionV1,
} from "@/lib/blueprint-session/types"
import {
  currentToolsPath,
  isKnownToolsPath,
  parseToolsSessionFields,
  serializeToolsSession,
} from "@/lib/tools-session/persist"
import type {
  PersistedImageToPrompt,
  PersistedPromptEnhance,
  ToolsSessionSource,
} from "@/lib/tools-session/types"
import { SETTING_STUDIO_SESSION } from "./helpers"

export { SETTING_STUDIO_SESSION }
export { currentToolsPath, isKnownToolsPath }
export {
  filterSessionLoras,
  overlayControlValues,
  overlaySessionControls,
  resolveSessionUpscaleModelId,
} from "@/lib/blueprint-session/overlay"

const DEBOUNCE_MS = 400

export type { PersistedImageToPrompt, PersistedPromptEnhance }

/** Persisted v1 studio session: image fields plus tools path and Prompt Tools drafts. */
export type StudioSessionV1 = ImageSessionV1 & {
  toolsPath: string | null
  imageToPrompt: PersistedImageToPrompt
  promptEnhance: PersistedPromptEnhance
}

/** Minimal store shape needed to serialize a session. */
export type StudioSessionSource = ImageSessionSource & ToolsSessionSource

/** Live store shape the writer reads: session fields plus the load gate. */
export type SessionPersistSource = StudioSessionSource & {
  /** False until startup has read the saved session; nothing is written before. */
  sessionLoaded: boolean
}

let debounceImage: ReturnType<typeof setTimeout> | null = null
let debounceTools: ReturnType<typeof setTimeout> | null = null
let getSource: (() => SessionPersistSource) | null = null

/** Wire the persist writer to the live store getter. */
export function bindSessionPersist(get: () => SessionPersistSource) {
  getSource = get
}

/** Compose image + tools fields into the v1 session blob. */
export function serializeStudioSession(
  state: StudioSessionSource
): StudioSessionV1 {
  return {
    v: 1,
    ...serializeImageSession(state),
    ...serializeToolsSession(state),
  }
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v)
}

/** Parse a stored session JSON; null on empty, wrong version, or corrupt payload. */
export function parseStudioSession(
  raw: string | undefined | null
): StudioSessionV1 | null {
  if (!raw?.trim()) return null
  try {
    const data: unknown = JSON.parse(raw)
    if (!isRecord(data) || data.v !== 1) return null
    return {
      v: 1,
      ...parseImageSessionFields(data),
      ...parseToolsSessionFields(data),
    }
  } catch {
    return null
  }
}

/** Store to write from, or null when writes are off (web build, or saved session not read yet). */
function liveSource(): SessionPersistSource | null {
  if (!isTauri() || !getSource) return null
  const src = getSource()
  return src?.sessionLoaded ? src : null
}

/**
 * Write the session now. While a restored session waits for its Blueprint
 * detail, image writes are skipped and tools writes keep its image fields.
 * Returns the write, or null when nothing was written.
 */
function persistNow(page: "image" | "tools"): Promise<void> | null {
  const src = liveSource()
  if (!src) return null
  const gated = blueprintSession.suppressImagePersist
  if (page === "image" && gated) return null
  const pending = gated ? blueprintSession.pendingSession : null
  const session: StudioSessionV1 = pending
    ? { ...pending, ...serializeToolsSession(src) }
    : serializeStudioSession(src)
  return setSetting(SETTING_STUDIO_SESSION, JSON.stringify(session))
}

/**
 * Write the session without waiting. A failed save stays quiet: every write stores the
 * whole session, so the next edit's write covers it.
 */
function persistInBackground(page: "image" | "tools") {
  persistNow(page)?.catch(() => {})
}

function clearTimer(which: "image" | "tools") {
  if (which === "image" && debounceImage) {
    clearTimeout(debounceImage)
    debounceImage = null
  }
  if (which === "tools" && debounceTools) {
    clearTimeout(debounceTools)
    debounceTools = null
  }
}

function canWriteImage() {
  return liveSource() !== null && !blueprintSession.suppressImagePersist
}

/** Debounced image-session write; no-ops until the session is loaded and merged. */
export function schedulePersistImageSession() {
  if (!canWriteImage()) return
  clearTimer("image")
  debounceImage = setTimeout(() => {
    debounceImage = null
    persistInBackground("image")
  }, DEBOUNCE_MS)
}

/** Immediate image-session write; no-ops until the session is loaded and merged. */
export function flushPersistImageSession() {
  if (!canWriteImage()) return
  clearTimer("image")
  persistInBackground("image")
}

/** Debounced tools-session write (path + Prompt Tools drafts); no-ops until loaded. */
export function schedulePersistToolsSession() {
  if (!liveSource()) return
  clearTimer("tools")
  debounceTools = setTimeout(() => {
    debounceTools = null
    persistInBackground("tools")
  }, DEBOUNCE_MS)
}

/** Immediate tools-session write (path + Prompt Tools drafts); no-ops until loaded. */
export function flushPersistToolsSession() {
  if (!liveSource()) return
  clearTimer("tools")
  persistInBackground("tools")
}

/** Image + tools. Image writes no-op while the persist gate is on. */
export function schedulePersistSession() {
  schedulePersistImageSession()
  schedulePersistToolsSession()
}

/** Flush image + tools now. Image writes no-op while the persist gate is on. */
export function flushPersistSession() {
  flushPersistImageSession()
  flushPersistToolsSession()
}

/**
 * Write any edit still waiting in a debounce timer, for the window close.
 * Resolves once the write has landed, or at once when nothing is waiting.
 */
export async function flushPendingSessionWrites(): Promise<void> {
  const image = debounceImage !== null
  const tools = debounceTools !== null
  clearTimer("image")
  clearTimer("tools")
  // Every write stores the whole session, so one write covers both timers.
  const write =
    (image ? persistNow("image") : null) ?? (tools ? persistNow("tools") : null)
  // A failed write must not hold the window open.
  await write?.catch(() => {})
}
