import { formatBytes } from "@/lib/format"
import type {
  CleanupKind,
  CleanupResult,
  DownloadSpec,
  StorageCategoryKind,
} from "@/lib/host"

/** What each part of the library is called in Settings > Storage. */
export const STORAGE_CATEGORY_LABELS: Record<StorageCategoryKind, string> = {
  models: "Models",
  runtime: "ComfyUI runtime",
  gallery: "Gallery",
  downloads: "Installer downloads",
  uploads: "Image to Prompt uploads",
  other: "Database, packs and caches",
}

/** Plain words for one clean-up: what it is, why it's safe, and its button. */
export type CleanupCopy = {
  title: string
  description: string
  action: string
}

/** Copy for every clean-up the host offers. */
export const CLEANUP_COPY: Record<CleanupKind, CleanupCopy> = {
  orphanedModels: {
    title: "Unused model files",
    description:
      "Downloads no Blueprint, LoRA or tool uses any more, for example after a Blueprint was edited or deleted, or an update removed a Blueprint or LoRA. Nothing will load them again.",
    action: "Delete",
  },
  partialDownloads: {
    title: "Unfinished downloads",
    description:
      "Partial files no download will continue, and paused downloads untouched for a week. A paused download starts that file again when resumed.",
    action: "Delete",
  },
  moveLeftovers: {
    title: "Old library copies",
    description:
      "Parts of your library a folder move couldn't delete. Your library is safe in its new folder.",
    action: "Delete",
  },
  comfyArchive: {
    title: "ComfyUI installer",
    description:
      "Kept so Reinstall doesn't download it again. Without it, Reinstall downloads about 2 GB.",
    action: "Free this",
  },
  uploads: {
    title: "Image to Prompt uploads",
    description:
      "Copies of images you added to Image to Prompt. They are also deleted when you clear them and at the next launch.",
    action: "Delete",
  },
}

/**
 * A stable key for the Catalog row a Storage extra uninstalls. Each Prompt Tools model
 * (and the old one older builds installed) is a row of its own.
 */
export function extraKey(spec: DownloadSpec): string {
  switch (spec.kind) {
    case "blueprint":
    case "upscale":
    case "control-model":
    case "custom-node":
      return `${spec.kind}:${spec.id}`
    case "lora":
      return `lora:${spec.id}:${spec.arch}`
    case "prompt-tools":
      return `prompt-tools:${spec.provider}`
    case "runtime":
      return `runtime:${spec.engine}`
  }
}

/** A category's share of the total, as a whole percent for a bar (0 when nothing is used). */
export function categoryShare(bytes: number, total: number): number {
  if (total <= 0 || bytes <= 0) return 0
  return Math.max(1, Math.round((bytes / total) * 100))
}

/** How many files a clean-up lists, in words ("1 file", "12 files"). */
export function itemCount(n: number): string {
  return n === 1 ? "1 file" : `${n} files`
}

/** Toast for a finished clean-up: freed space, and what couldn't be deleted. */
export function cleanupResultMessage(result: CleanupResult): {
  ok: boolean
  title: string
  description: string
} {
  const freed = `Freed ${formatBytes(result.freedBytes)}`
  if (result.failed.length === 0) {
    return {
      ok: true,
      title: freed,
      description:
        result.removed === 0
          ? "Nothing needed deleting."
          : `Deleted ${itemCount(result.removed)}.`,
    }
  }
  const shown = result.failed.slice(0, 3).join(", ")
  const more =
    result.failed.length > 3 ? ` and ${result.failed.length - 3} more` : ""
  return {
    ok: false,
    title: `${freed}, but ${itemCount(result.failed.length)} couldn't be deleted`,
    description: `${shown}${more} may be open in another program. Close it and try again.`,
  }
}
