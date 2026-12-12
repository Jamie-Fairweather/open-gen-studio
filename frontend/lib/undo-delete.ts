import { toastManager } from "@/components/ui/toast"
import { notifyHostError } from "@/lib/host-error"

/** How long the Undo toast stays up before a delete is sent to the host. */
export const UNDO_DELETE_MS = 6000

/**
 * One delete that waits out an Undo window before it really happens. The caller
 * has already hidden the thing from the UI; `restore` puts it back.
 */
export type UndoableDelete = {
  /** Unique per deleted thing, e.g. `gallery:<id>`. Also keys the toast. */
  key: string
  /**
   * Keys of the things a bulk delete holds (e.g. each `gallery:<id>` of a
   * selection): `isDeletePending` is true for every one of them until the delete
   * commits or is undone, as if each had its own delete.
   */
  members?: string[]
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
  members: string[]
  restore: () => void
  run: () => Promise<void>
}

const pending = new Map<string, Pending>()
/** Deletes whose Undo window is over and that the host is still running. */
const committing = new Set<Promise<void>>()
/** Member key → how many pending deletes hold it. */
const pendingMembers = new Map<string, number>()

function toastIdFor(key: string) {
  return `undo-delete:${key}`
}

function holdMembers(members: string[]) {
  for (const m of members)
    pendingMembers.set(m, (pendingMembers.get(m) ?? 0) + 1)
}

/** Take `key` out of the pending set (and its members with it), closing its toast. */
function release(key: string, closeToast = true): Pending | undefined {
  const entry = pending.get(key)
  if (!entry) return undefined
  clearTimeout(entry.timer)
  pending.delete(key)
  for (const m of entry.members) {
    const left = (pendingMembers.get(m) ?? 1) - 1
    if (left > 0) pendingMembers.set(m, left)
    else pendingMembers.delete(m)
  }
  if (closeToast) toastManager.close(entry.toastId)
  return entry
}

/**
 * Show an "<title> · Undo" toast and run `commit` after the Undo window. Undo
 * (or a failed commit) calls `restore`; a failure also shows an error toast,
 * so nothing is ever left as an unhandled rejection.
 */
export function scheduleUndoableDelete({
  key,
  members = [],
  title,
  description,
  commit,
  restore,
  errorTitle = "Delete failed",
  delayMs = UNDO_DELETE_MS,
}: UndoableDelete): void {
  // A second delete of the same key replaces the first (its toast too).
  release(key, false)

  const toastId = toastIdFor(key)
  const run = (): Promise<void> => {
    const entry = pending.get(key)
    if (!entry || entry.run !== run) return Promise.resolve()
    release(key)
    const sent = (async () => {
      try {
        await commit()
      } catch (e) {
        restore()
        notifyHostError(e, errorTitle)
      }
    })()
    committing.add(sent)
    // `sent` never rejects: a failed commit is handled above.
    return sent.then(() => {
      committing.delete(sent)
    })
  }
  // run never rejects: a failed commit shows its own error toast.
  const timer = setTimeout(() => run().catch(() => {}), delayMs)
  pending.set(key, { timer, toastId, members, restore, run })
  holdMembers(members)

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
  const entry = release(key)
  if (!entry) return false
  entry.restore()
  return true
}

/**
 * Run every pending delete now, without waiting out its Undo window, and resolve once
 * each has finished, along with any the host is still running from before (a failed
 * one restores and says so, as after the window). For the window closing: a delete the
 * user already saw happen must not be lost with the app.
 */
export async function commitPendingDeletes(): Promise<void> {
  const now = [...pending.values()].map((entry) => entry.run())
  await Promise.all([...now, ...committing])
}

/**
 * True while `key` is hidden in the UI but not yet deleted on the host: its own
 * delete is pending, or it is a member of a pending bulk delete.
 */
export function isDeletePending(key: string): boolean {
  return pending.has(key) || pendingMembers.has(key)
}
