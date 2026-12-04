/** Shared client state for the blocking data-folder move overlay. */

import type { DataDirProgress, DataDirStage } from "@/lib/host/types"

/**
 * Move progress for the blocking overlay: the host's `data-dir://progress` payload, plus
 * `restart`, which only the overlay sets (the move finished but the app could not restart
 * itself). While `stage` is `"copying"`, `current` / `total` are bytes.
 */
export type DataDirMoveProgress = Omit<DataDirProgress, "stage"> & {
  stage: DataDirStage | "restart"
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

/** Host calls {@link rejoinDataDirMove} needs; injected so tests can fake them. */
export type RejoinDataDirMoveDeps = {
  isMoving: () => Promise<boolean>
  dataDirPath: () => Promise<string>
  relaunch: () => Promise<void>
  onError: (message: string) => void
  /** True once the caller unmounted; the watch stops quietly. */
  isCancelled?: () => boolean
  pollMs?: number
}

const sleep = (ms: number) =>
  new Promise<void>((resolve) => setTimeout(resolve, ms))

/**
 * After a webview reload the call that started a move is gone, but the move may
 * still run in Rust. Ask the host; if it is moving, put the overlay back up and
 * poll until the move ends. Then a move that reported `"error"` closes the
 * overlay (the library stayed put and was reopened); any other end restarts the
 * app, which is always safe once the move is over and needed after a success.
 */
export async function rejoinDataDirMove(
  deps: RejoinDataDirMoveDeps
): Promise<void> {
  const pollMs = deps.pollMs ?? 1000
  const cancelled = () => deps.isCancelled?.() ?? false
  const moving = await deps.isMoving().catch(() => false)
  if (!moving || cancelled() || active || restartNeeded) return
  beginDataDirMove("Moving library files…")

  // A failed poll is not the end of the move: restarting mid-move would cut it off.
  while (await deps.isMoving().catch(() => true)) {
    await sleep(pollMs)
    if (cancelled()) return
  }
  // Rust clears the flag just before it sends the last progress event.
  await sleep(pollMs)
  if (cancelled()) return

  if (progress?.stage === "error") {
    const message = progress.message
    endDataDirMove()
    deps.onError(message)
    return
  }
  const path = await deps.dataDirPath().catch(() => "the new folder")
  await relaunchAfterDataDirMove(path, deps.relaunch)
}
