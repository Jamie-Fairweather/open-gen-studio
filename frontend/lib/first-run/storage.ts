import { formatBytes } from "@/lib/format"
import type { DataDirInfo, DriveSpaceInfo } from "@/lib/host"

/** The Storage step's selection: the default folder, or a custom folder (null until picked). */
export type StorageChoice =
  | { mode: "default"; customPath: null }
  | { mode: "custom"; customPath: string | null }

/** What confirming the Storage step must do with the data folder. */
export type StorageConfirmPlan =
  /** Already where the library lives and already chosen: change nothing. */
  | { action: "skip" }
  /** Save the choice; nothing to move (first pick, or the folder is unchanged). */
  | { action: "set" }
  /** Relocate an existing library: show the move overlay while it runs. */
  | { action: "move" }

/** Same folder, ignoring slash style, a trailing slash and (for drive paths) case. */
export function sameDataDirPath(a: string, b: string): boolean {
  const norm = (p: string) => {
    const slashed = p.trim().replace(/\\/g, "/").replace(/\/+$/, "")
    // Windows drive paths are case-insensitive.
    return /^[a-z]:/i.test(slashed) ? slashed.toLowerCase() : slashed
  }
  return norm(a) === norm(b)
}

/** Start the Storage step from where the library lives now, not always "Default". */
export function storageChoiceFromInfo(
  info: DataDirInfo | null | undefined
): StorageChoice {
  if (info?.isCustom && info.path.trim()) {
    return { mode: "custom", customPath: info.path }
  }
  return { mode: "default", customPath: null }
}

/**
 * Decide what Continue on the Storage step does. `path` is the picked custom folder, or
 * null for the default. Unknown `info` always saves (the backend decides).
 */
export function planStorageConfirm(
  info: DataDirInfo | null | undefined,
  path: string | null
): StorageConfirmPlan {
  if (!info) return { action: "set" }
  const target = path?.trim() ? path : info.defaultPath
  const unchanged = sameDataDirPath(target, info.path)
  // A first pick must still be saved, so `storageChosen` turns true.
  if (!info.storageChosen) return { action: "set" }
  return unchanged ? { action: "skip" } : { action: "move" }
}

/** Below this much free space the Storage step warns: one large Blueprint can fill it. */
export const MIN_FREE_STORAGE_BYTES = 50 * 1024 ** 3

/** The Storage step's line about the chosen drive, and whether it is short of space. */
export type StorageSpaceSummary = {
  /** e.g. "120.50 GB free of 931.51 GB". */
  text: string
  /** Under the 50 GB minimum. */
  low: boolean
}

/**
 * Free and total space of the chosen drive in words, or null when the OS couldn't say how
 * much is free (nothing useful to show).
 */
export function storageSpaceSummary(
  space: DriveSpaceInfo | null | undefined
): StorageSpaceSummary | null {
  if (space?.freeBytes == null) return null
  const free = formatBytes(space.freeBytes)
  return {
    text:
      space.totalBytes != null
        ? `${free} free of ${formatBytes(space.totalBytes)}`
        : `${free} free`,
    low: space.freeBytes < MIN_FREE_STORAGE_BYTES,
  }
}
