import { getCurrentWindow } from "@tauri-apps/api/window"
import { isDataDirMoving } from "@/lib/host"
import { getDataDirMoveActive } from "@/lib/data-dir-move"
import { commitPendingDeletes } from "@/lib/undo-delete"
import { flushPendingSessionWrites } from "@/components/studio/slices/session-persist"
import { flushPendingChatSessionWrite } from "@/components/studio/slices/chat-session-persist"

/**
 * Longest a close waits on the session write and pending deletes before the
 * window goes anyway.
 */
export const CLOSE_FLUSH_TIMEOUT_MS = 1500

async function dataDirMoveInProgress(): Promise<boolean> {
  try {
    return await isDataDirMoving()
  } catch {
    return getDataDirMoveActive()
  }
}

/**
 * Write session edits still waiting in a debounce timer (the Studio's and Chat's), and send the deletes
 * still waiting out their Undo window (else those images come back on the next
 * launch). Resolves once both land or {@link CLOSE_FLUSH_TIMEOUT_MS} passes, and
 * never rejects: the app is about to go either way (a close, or an update's
 * installer taking over).
 */
export async function flushBeforeExit(): Promise<void> {
  let timer: ReturnType<typeof setTimeout> | undefined
  await Promise.race([
    Promise.all([
      flushPendingSessionWrites(),
      flushPendingChatSessionWrite(),
      commitPendingDeletes(),
    ]).catch(() => {}),
    new Promise<void>((resolve) => {
      timer = setTimeout(resolve, CLOSE_FLUSH_TIMEOUT_MS)
    }),
  ])
  clearTimeout(timer)
}

/**
 * Before the window closes, {@link flushBeforeExit}. With a close listener,
 * Tauri leaves the close to us: mid data-folder move it stays refused (Rust
 * already says why), otherwise the window closes once the flush is done.
 * Returns the cleanup.
 */
export function registerCloseFlush(): () => void {
  let disposed = false
  let unlisten: (() => void) | null = null
  void getCurrentWindow()
    .onCloseRequested(async (event) => {
      if (await dataDirMoveInProgress()) {
        event.preventDefault()
        return
      }
      await flushBeforeExit()
    })
    .then((fn) => {
      if (disposed) fn()
      else unlisten = fn
    })
    .catch(() => {})
  return () => {
    disposed = true
    unlisten?.()
  }
}
