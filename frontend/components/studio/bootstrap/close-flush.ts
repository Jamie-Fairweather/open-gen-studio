import { getCurrentWindow } from "@tauri-apps/api/window"
import { isDataDirMoving } from "@/lib/host"
import { getDataDirMoveActive } from "@/lib/data-dir-move"
import { flushPendingSessionWrites } from "@/components/studio/slices/session-persist"

/** Longest a close waits on the session write before the window goes anyway. */
export const CLOSE_FLUSH_TIMEOUT_MS = 1500

async function dataDirMoveInProgress(): Promise<boolean> {
  try {
    return await isDataDirMoving()
  } catch {
    return getDataDirMoveActive()
  }
}

/**
 * Before the window closes, write session edits still waiting in a debounce
 * timer. With a close listener, Tauri leaves the close to us: mid data-folder
 * move it stays refused (Rust already says why), otherwise the window closes
 * once the write lands or the timeout passes. Returns the cleanup.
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
      let timer: ReturnType<typeof setTimeout> | undefined
      await Promise.race([
        flushPendingSessionWrites(),
        new Promise<void>((resolve) => {
          timer = setTimeout(resolve, CLOSE_FLUSH_TIMEOUT_MS)
        }),
      ])
      clearTimeout(timer)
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
