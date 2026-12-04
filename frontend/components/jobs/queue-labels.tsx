import { SparklesIcon, WandSparklesIcon } from "lucide-react"
import type { JobQueueItem } from "@/lib/host"

/** Tiny icon distinguishing generate jobs from prompt-tool jobs. */
export function KindGlyph({ kind }: { kind: string }) {
  if (kind === "generate") {
    return <SparklesIcon className="size-3 text-muted-foreground" />
  }
  return <WandSparklesIcon className="size-3 text-muted-foreground" />
}

/** Human label for a queue/history kind; unknown kinds pass through. */
export function kindLabel(kind: string): string {
  if (kind === "generate") return "Generate"
  if (kind === "prompt-tool") return "Prompt Tools"
  return kind
}

/** Full text for a waiting job that can't start because a paused job holds the GPU. */
export const BLOCKED_BY_PAUSED = "Blocked by paused job"

/** Tooltip for a blocked job: why it waits and how to let it go on. */
export const BLOCKED_BY_PAUSED_HINT =
  "Blocked by paused job. Resume or cancel the paused job to continue."

/**
 * True when a paused job holds the GPU, so no waiting job starts until it is resumed or
 * cancelled.
 */
export function queueBlockedByPause(queue: readonly JobQueueItem[]): boolean {
  return queue.some((item) => item.status === "paused")
}

/**
 * Status text for a queue item. Running uses the live step label, or Pausing… /
 * Cancelling… while it stops (it still holds the GPU). A waiting job behind a paused one
 * is Blocked (`long` gives the full "Blocked by paused job"); otherwise Paused or Waiting.
 */
export function statusLabel(
  item: JobQueueItem,
  stepLabel: string | null,
  { blocked = false, long = false }: { blocked?: boolean; long?: boolean } = {}
): string {
  if (item.status === "running") {
    if (item.stopping === "pause") return "Pausing…"
    if (item.stopping === "cancel") return "Cancelling…"
    return stepLabel ?? "Running"
  }
  if (item.status === "paused") return "Paused"
  if (blocked) return long ? BLOCKED_BY_PAUSED : "Blocked"
  return "Waiting"
}

/** Tailwind color class for completed vs failed/cancelled vs other. */
export function statusTone(status: string): string {
  if (status === "completed") return "text-emerald-400"
  if (status === "failed" || status === "cancelled") return "text-destructive"
  return "text-muted-foreground"
}
