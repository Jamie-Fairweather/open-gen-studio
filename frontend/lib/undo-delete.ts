import { toastManager } from "@/components/ui/toast"
import { notifyError } from "@/lib/notify"

/** How long the Undo toast stays up before a delete is sent to the host. */
export const UNDO_DELETE_MS = 6000

/**
 * One delete that waits out an Undo window before it really happens. The caller
 * has already hidden the thing from the UI; `restore` puts it back.
 */
export type UndoableDelete = {
  /** Unique per deleted thing, e.g. `gallery:<id>`. Also keys the toast. */
  key: string
  /** Toast title, e.g. "Image deleted". */
  title: string
  description?: string
  /** The real delete, run once the Undo window ends. */
  commit: () => Promise<unknown>
  /** Undo the optimistic hide. Runs on Undo, and when `commit` fails. */
  restore: () => void
  /** Error toast title when `commit` fails. */
  errorTitle?: string
  delayMs?: number
}

type Pending = {
  timer: ReturnType<typeof setTimeout>
  toastId: string
  restore: () => void
  run: () => Promise<void>
}

const pending = new Map<string, Pending>()

function toastIdFor(key: string) {
  return `undo-delete:${key}`
}

/**
 * Show an "<title> · Undo" toast and run `commit` after the Undo window. Undo
 * (or a failed commit) calls `restore`; a failure also shows an error toast,
 * so nothing is ever left as an unhandled rejection.
 */
export function scheduleUndoableDelete({
  key,
  title,
  description,
  commit,
  restore,
  errorTitle = "Delete failed",
  delayMs = UNDO_DELETE_MS,
}: UndoableDelete): void {
  // A second delete of the same key replaces the first (its toast too).
  const existing = pending.get(key)
  if (existing) clearTimeout(existing.timer)

  const toastId = toastIdFor(key)
  const run = async () => {
    const entry = pending.get(key)
    if (!entry || entry.run !== run) return
    clearTimeout(entry.timer)
    pending.delete(key)
    toastManager.close(toastId)
    try {
      await commit()
    } catch (e) {
      restore()
      notifyError(e instanceof Error ? e.message : String(e), errorTitle)
    }
  }
  const timer = setTimeout(() => void run(), delayMs)
  pending.set(key, { timer, toastId, restore, run })

  toastManager.add({
    id: toastId,
    title,
    description,
    type: "success",
    // The commit timer closes it; the toast must not vanish while Undo still works.
    timeout: 0,
    actionProps: {
      children: "Undo",
      onClick: () => {
        undoDelete(key)
      },
    },
  })
}

/** Cancel a pending delete and restore it. Returns false when nothing was pending. */
export function undoDelete(key: string): boolean {
  const entry = pending.get(key)
  if (!entry) return false
  clearTimeout(entry.timer)
  pending.delete(key)
  toastManager.close(entry.toastId)
  entry.restore()
  return true
}

/** True while `key` is hidden in the UI but not yet deleted on the host. */
export function isDeletePending(key: string): boolean {
  return pending.has(key)
}
