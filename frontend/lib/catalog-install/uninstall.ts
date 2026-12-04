import type { UninstallSummary } from "@/lib/generated/bindings"
import { notifySuccess, notifyWarning } from "@/lib/notify"

/** How many locked file names the toast lists before "and N more". */
const MAX_LISTED = 3

/**
 * What removed the files: an Uninstall keeps the pack, so it can be tried again; a Delete
 * also removes the pack, so files it couldn't delete stay behind in the models folder.
 */
export type UninstallAction = "uninstall" | "delete"

/**
 * Toast body after Uninstall or Delete: what was removed, what was kept and why, and which
 * files could not be deleted (they stay installed).
 */
export function uninstallToastDescription(
  summary: UninstallSummary,
  action: UninstallAction = "uninstall"
): string {
  const parts = [`Removed ${summary.removed} file(s)`]
  if (summary.kept > 0) parts.push(`kept ${summary.kept} shared`)
  if (summary.skipped > 0) {
    parts.push(`left ${summary.skipped} the app didn't download`)
  }
  const done = parts.join("; ")
  const failed = summary.failed
  if (failed.length === 0) return done
  const listed = failed.slice(0, MAX_LISTED).join(", ")
  const more =
    failed.length > MAX_LISTED ? ` and ${failed.length - MAX_LISTED} more` : ""
  const files = failed.length === 1 ? "1 file" : `${failed.length} files`
  const next =
    action === "delete"
      ? "They stay in your models folder."
      : "Close whatever is using them, then try again."
  return `${done}. Couldn't delete ${files} still in use: ${listed}${more}. ${next}`
}

/** Report an Uninstall or Delete: success, or a warning when files in use were left behind. */
export function notifyUninstallSummary(
  title: string,
  summary: UninstallSummary,
  action: UninstallAction = "uninstall"
): void {
  const description = uninstallToastDescription(summary, action)
  if (summary.failed.length > 0) {
    notifyWarning(title, description)
  } else {
    notifySuccess(title, description)
  }
}
