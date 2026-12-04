import { commands } from "@/lib/generated/bindings"
import type {
  CleanupKind,
  CleanupResult,
  StorageReport,
} from "@/lib/generated/bindings"

export type {
  CleanupKind,
  CleanupResult,
  StorageCategory,
  StorageCategoryKind,
  StorageCleanup,
  StorageExtra,
  StorageReport,
} from "@/lib/generated/bindings"

/** Space by category, what can be freed and where data lives via `get_storage_report` (walks the library; can take seconds). */
export async function getStorageReport(): Promise<StorageReport> {
  return commands.getStorageReport()
}

/** Free one kind of space via `clean_storage`; files still in use come back in `failed`. */
export async function cleanStorage(kind: CleanupKind): Promise<CleanupResult> {
  return commands.cleanStorage(kind)
}

/**
 * Delete everything the app keeps on this PC via `remove_all_app_data`. The app quits on
 * success, so this only returns when the host refused (then nothing was deleted).
 */
export async function removeAllAppData(): Promise<void> {
  await commands.removeAllAppData()
}
