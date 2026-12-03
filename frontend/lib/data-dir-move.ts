/** Shared client state for the blocking data-folder move overlay. */

/**
 * Move progress for the blocking overlay; `stage` is a free string, not a closed
 * enum. While `stage` is `"copying"`, `current` / `total` are bytes.
 */
export type DataDirMoveProgress = {
  stage: string
  message: string
  current: number
  total: number
}

type Listener = () => void

let active = false
let restartNeeded = false
let progress: DataDirMoveProgress | null = null
const listeners = new Set<Listener>()

function emit() {
  for (const listener of listeners) listener()
}

/** Subscribe to the in-process data-dir move overlay; not a Tauri event. */
export function subscribeDataDirMove(listener: Listener): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

/** Whether a move is running. Closing the window is refused while this is true. */
export function getDataDirMoveActive(): boolean {
  return active
}

/**
 * Whether the move finished but the app could not restart itself. The overlay stays
 * up (the old library is closed) but closing the window is allowed.
 */
export function getDataDirMoveRestartNeeded(): boolean {
  return restartNeeded
}

/** Latest move progress, or null when the overlay is idle. */
export function getDataDirMoveProgress(): DataDirMoveProgress | null {
  return progress
}

/** Open the overlay and seed a preparing stage. */
export function beginDataDirMove(message = "Preparing to move library…") {
  active = true
  restartNeeded = false
  progress = { stage: "preparing", message, current: 0, total: 0 }
  emit()
}

/** Replace progress while a move is active; ignored if none is in flight. */
export function updateDataDirMove(next: DataDirMoveProgress) {
  if (!active) return
  progress = next
  emit()
}

/**
 * The library moved to `path` but the automatic restart failed: keep the overlay
 * up, ask the user to reopen the app, and stop blocking the window close.
 */
export function markDataDirMoveRestartNeeded(path: string) {
  active = false
  restartNeeded = true
  progress = {
    stage: "restart",
    message: `Your library is now in ${path}. Close Open Gen Studio and open it again to finish.`,
    current: 1,
    total: 1,
  }
  emit()
}

/**
 * Restart after a finished move. The move already succeeded, so a failed restart
 * is not a move error: it switches the overlay to "close and reopen" instead.
 */
export async function relaunchAfterDataDirMove(
  path: string,
  relaunch: () => Promise<void>
): Promise<void> {
  try {
    await relaunch()
  } catch {
    markDataDirMoveRestartNeeded(path)
  }
}

/** Clear overlay state after the move finishes or fails. */
export function endDataDirMove() {
  active = false
  restartNeeded = false
  progress = null
  emit()
}
