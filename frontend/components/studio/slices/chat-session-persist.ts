import { isTauri, setSetting } from "@/lib/host"
import {
  serializeChatSession,
  SETTING_CHAT_SESSION,
  type ChatSessionSource,
} from "@/lib/chat/session"

/** Same wait as the Studio session's: a burst of typing saves once. */
const DEBOUNCE_MS = 400

/** The store fields the Chat session writer reads. */
export type ChatSessionPersistSource = ChatSessionSource & {
  /** False until startup has read the saved Chat session; nothing is written before. */
  chatSessionLoaded: boolean
}

/** The part of the store the writer watches. */
export type ChatSessionStore = {
  getState: () => ChatSessionPersistSource
  subscribe: (
    listener: (
      state: ChatSessionPersistSource,
      prev: ChatSessionPersistSource
    ) => void
  ) => () => void
}

let timer: ReturnType<typeof setTimeout> | null = null
let source: (() => ChatSessionPersistSource) | null = null

function clearTimer() {
  if (timer) {
    clearTimeout(timer)
    timer = null
  }
}

/**
 * Write the session now; null when nothing was written (the browser preview, no store,
 * or the saved session not read yet).
 */
function writeNow(): Promise<void> | null {
  const src = source?.()
  if (!isTauri() || !src?.chatSessionLoaded) return null
  return setSetting(
    SETTING_CHAT_SESSION,
    JSON.stringify(serializeChatSession(src))
  )
}

/** Debounced write. A failed save stays quiet: the next change writes the whole session. */
function schedule() {
  clearTimer()
  timer = setTimeout(() => {
    timer = null
    writeNow()?.catch(() => {})
  }, DEBOUNCE_MS)
}

/**
 * Save the Chat session (the open thread and every draft) a moment after either changes,
 * once startup has read the saved one (`restoreChatSession`). Returns the cleanup, which
 * drops a write still waiting.
 */
export function watchChatSession(store: ChatSessionStore): () => void {
  source = store.getState
  const unsubscribe = store.subscribe((state, prev) => {
    if (!state.chatSessionLoaded) return
    if (
      state.chatDrafts === prev.chatDrafts &&
      state.activeChatThreadId === prev.activeChatThreadId
    ) {
      return
    }
    schedule()
  })
  return () => {
    unsubscribe()
    clearTimer()
    source = null
  }
}

/**
 * Write a change still waiting in the debounce, for the window close. Resolves once the
 * write has landed (or failed), or at once when nothing is waiting.
 */
export async function flushPendingChatSessionWrite(): Promise<void> {
  if (!timer) return
  clearTimer()
  await writeNow()?.catch(() => {})
}
