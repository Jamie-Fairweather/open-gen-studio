import type {
  ChatImageInput,
  ChatPictureRef,
  GalleryItem,
  SettingKey,
} from "@/lib/host"

/**
 * Chat's last session (JSON, {@link ChatSessionV1}): the open thread and each thread's
 * unsent draft. The host stores the pictures' paths relative to the data folder and the
 * upload sweep keeps them (`db::settings`), so keep the field names in step with Rust.
 */
export const SETTING_CHAT_SESSION = "ui_chat_session_v1" satisfies SettingKey

/** The draft key of the composer with no thread open (Send starts a new thread). */
export const NEW_CHAT_DRAFT = "new"

/** A picture waiting in a draft: what Send sends, and the file the composer shows. */
export type ChatDraftPicture = {
  /** What Send sends. */
  input: ChatImageInput
  /** The file shown: the upload itself, or the Gallery picture's thumbnail (or image). */
  path: string
  /** Changes with the picture, so the webview never shows a cached older one (`gallerySrc`). */
  version: string | null
}

/** What the composer holds for one thread until it is sent. */
export type ChatComposerDraft = {
  /** The words typed so far, as typed. */
  text: string
  /** Pictures dropped, pasted, uploaded or picked from the Gallery, in order. */
  pictures: ChatDraftPicture[]
  /**
   * "Continue from here": the picture the next Send branches from; null follows the branch
   * on screen. Dropped once its message leaves the branch on screen.
   */
  continueFrom: ChatPictureRef | null
}

/** On-disk Chat session (v1). */
export type ChatSessionV1 = {
  v: 1
  /** The thread open when the app closed; null when none was. */
  threadId: string | null
  /** Unsent drafts by {@link chatDraftKey}; empty ones are left out. */
  drafts: Record<string, ChatComposerDraft>
}

/** The store fields a Chat session is made from. */
export type ChatSessionSource = {
  activeChatThreadId: string | null
  chatDrafts: Record<string, ChatComposerDraft>
}

/** A draft with nothing in it: what a thread nobody wrote in shows. */
export const EMPTY_CHAT_DRAFT: ChatComposerDraft = Object.freeze({
  text: "",
  pictures: [],
  continueFrom: null,
}) as ChatComposerDraft

/** The key thread `threadId`'s draft is kept under ({@link NEW_CHAT_DRAFT} for none). */
export function chatDraftKey(threadId: string | null): string {
  return threadId ?? NEW_CHAT_DRAFT
}

/** True when `draft` holds nothing worth keeping. */
export function isEmptyChatDraft(draft: ChatComposerDraft): boolean {
  return (
    draft.text === "" &&
    draft.pictures.length === 0 &&
    draft.continueFrom === null
  )
}

/** The same picture twice is one picture in a draft. */
export function sameChatInput(a: ChatImageInput, b: ChatImageInput): boolean {
  if (a.kind === "gallery" && b.kind === "gallery") return a.id === b.id
  if (a.kind === "file" && b.kind === "file") return a.path === b.path
  return false
}

/** A dropped, pasted or uploaded picture (an upload at `path`) as a draft picture. */
export function uploadDraftPicture(path: string): ChatDraftPicture {
  return { input: { kind: "file", path }, path, version: null }
}

/**
 * A Gallery picture as a draft picture, shown by its thumbnail (or its image when it has
 * none), versioned like `galleryThumbSrc`.
 */
export function galleryDraftPicture(
  item: Pick<GalleryItem, "id" | "path" | "thumbnailPath" | "thumbnailRev">
): ChatDraftPicture {
  const input: ChatImageInput = { kind: "gallery", id: item.id }
  return item.thumbnailPath
    ? {
        input,
        path: item.thumbnailPath,
        version: `${item.id}.${item.thumbnailRev}`,
      }
    : { input, path: item.path, version: item.id }
}

/** The session to save: the open thread, and every draft with something in it. */
export function serializeChatSession(state: ChatSessionSource): ChatSessionV1 {
  const drafts: Record<string, ChatComposerDraft> = {}
  for (const [key, draft] of Object.entries(state.chatDrafts)) {
    if (!isEmptyChatDraft(draft)) drafts[key] = draft
  }
  return { v: 1, threadId: state.activeChatThreadId, drafts }
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v)
}

function nonEmptyString(v: unknown): string | null {
  return typeof v === "string" && v.trim() ? v : null
}

function parseInput(raw: unknown): ChatImageInput | null {
  if (!isRecord(raw)) return null
  if (raw.kind === "gallery") {
    const id = nonEmptyString(raw.id)
    return id ? { kind: "gallery", id } : null
  }
  if (raw.kind === "file") {
    const path = nonEmptyString(raw.path)
    return path ? { kind: "file", path } : null
  }
  return null
}

function parsePicture(raw: unknown): ChatDraftPicture | null {
  if (!isRecord(raw)) return null
  const input = parseInput(raw.input)
  const path = nonEmptyString(raw.path)
  if (!input || !path) return null
  return {
    input,
    path,
    version: typeof raw.version === "string" ? raw.version : null,
  }
}

function parsePictureRef(raw: unknown): ChatPictureRef | null {
  if (!isRecord(raw)) return null
  const messageId = nonEmptyString(raw.messageId)
  const idx = raw.idx
  if (!messageId || typeof idx !== "number" || !Number.isInteger(idx)) {
    return null
  }
  return idx >= 0 ? { messageId, idx } : null
}

function parseDraft(raw: unknown): ChatComposerDraft | null {
  if (!isRecord(raw)) return null
  const pictures: ChatDraftPicture[] = []
  for (const item of Array.isArray(raw.pictures) ? raw.pictures : []) {
    const picture = parsePicture(item)
    if (picture && !pictures.some((p) => sameChatInput(p.input, picture.input)))
      pictures.push(picture)
  }
  const draft: ChatComposerDraft = {
    text: typeof raw.text === "string" ? raw.text : "",
    pictures,
    continueFrom: parsePictureRef(raw.continueFrom),
  }
  return isEmptyChatDraft(draft) ? null : draft
}

/**
 * Parse a saved Chat session; null when there is none, or it is from another version or
 * not JSON. Pictures and drafts that can't be read are left out, the rest kept.
 */
export function parseChatSession(
  raw: string | null | undefined
): ChatSessionV1 | null {
  if (!raw?.trim()) return null
  let data: unknown
  try {
    data = JSON.parse(raw)
  } catch {
    return null
  }
  if (!isRecord(data) || data.v !== 1) return null
  const drafts: Record<string, ChatComposerDraft> = {}
  if (isRecord(data.drafts)) {
    for (const [key, value] of Object.entries(data.drafts)) {
      const draft = key ? parseDraft(value) : null
      if (draft) drafts[key] = draft
    }
  }
  return { v: 1, threadId: nonEmptyString(data.threadId), drafts }
}
