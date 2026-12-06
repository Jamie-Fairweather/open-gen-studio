import type { Announcements, ScreenReaderInstructions } from "@dnd-kit/core"
import {
  MessageSquareIcon,
  ScissorsIcon,
  ScalingIcon,
  SparklesIcon,
  SquareDashedMousePointerIcon,
  WandSparklesIcon,
} from "lucide-react"
import { isChatJob } from "@/lib/chat/job-origin"
import type { JobQueueItem } from "@/lib/host"

/**
 * Tiny icon telling generate, upscale, Prompt Tools, Select by name, Remove background
 * and chat jobs apart.
 */
export function KindGlyph({ kind }: { kind: string }) {
  if (kind === "generate") {
    return <SparklesIcon className="size-3 text-muted-foreground" />
  }
  if (kind === "upscale") {
    return <ScalingIcon className="size-3 text-muted-foreground" />
  }
  if (kind === "select-mask") {
    return (
      <SquareDashedMousePointerIcon className="size-3 text-muted-foreground" />
    )
  }
  if (kind === "remove-background") {
    return <ScissorsIcon className="size-3 text-muted-foreground" />
  }
  if (kind === "chat") {
    return <MessageSquareIcon className="size-3 text-muted-foreground" />
  }
  return <WandSparklesIcon className="size-3 text-muted-foreground" />
}

/** Human label for a queue/history kind; unknown kinds pass through. */
export function kindLabel(kind: string): string {
  if (kind === "generate") return "Generate"
  if (kind === "upscale") return "Upscale"
  if (kind === "prompt-tools") return "Prompt Tools"
  if (kind === "select-mask") return "Select by name"
  if (kind === "remove-background") return "Remove background"
  if (kind === "chat") return "Chat"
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
  if (status === "completed") return "text-success-foreground"
  if (status === "failed" || status === "cancelled") return "text-destructive"
  return "text-muted-foreground"
}

/** The label fields of a queued job that `queueLabel` reads. */
type LabelledJob = Pick<JobQueueItem, "kind" | "label" | "chat">

/**
 * A queued job's label: "Chat" for any job Chat queued, so its picture steps read apart
 * from Image mode's work; otherwise the host's label (the Blueprint's name, Upscale, …).
 */
export function queueLabel(item: LabelledJob): string {
  return isChatJob(item) ? kindLabel("chat") : item.label
}

/**
 * What a screen reader calls a queued job: its label, plus the prompt snippet when there is
 * one, so several runs of one Blueprint can be told apart. Never the job id.
 */
export function jobName(
  item: LabelledJob & Pick<JobQueueItem, "prompt">
): string {
  const label = queueLabel(item)
  return item.prompt ? `${label}: ${item.prompt}` : label
}

/**
 * Accessible name for a per-job button, e.g. "Cancel job, Portrait: a red fox". A bare
 * "Cancel" repeated on every row doesn't say which job it acts on.
 */
export function jobActionLabel(
  action: string,
  item: LabelledJob & Pick<JobQueueItem, "prompt">
): string {
  return `${action}, ${jobName(item)}`
}

/**
 * dnd-kit's screen-reader text for reordering waiting jobs. Its defaults read out the
 * draggable ids, which are job UUIDs; these name the job and say where it sits among the
 * waiting jobs instead.
 */
export function queueDragAccessibility(waiting: readonly JobQueueItem[]): {
  announcements: Announcements
  screenReaderInstructions: ScreenReaderInstructions
} {
  const total = waiting.length
  const indexOf = (id: string | number) =>
    waiting.findIndex((item) => item.jobId === String(id))
  const nameOf = (id: string | number) => {
    const item = waiting[indexOf(id)]
    return item ? jobName(item) : "Job"
  }
  const place = (id: string | number) => `place ${indexOf(id) + 1} of ${total}`

  return {
    screenReaderInstructions: {
      draggable:
        "To move a waiting job, press Space or Enter to pick it up, use the arrow keys to move it, then press Space or Enter to drop it, or Escape to cancel.",
    },
    announcements: {
      onDragStart: ({ active }) =>
        `Picked up ${nameOf(active.id)}, ${place(active.id)} in the queue.`,
      onDragOver: ({ active, over }) =>
        over
          ? `${nameOf(active.id)} moved to ${place(over.id)}.`
          : `${nameOf(active.id)} is outside the queue.`,
      onDragEnd: ({ active, over }) =>
        over
          ? `${nameOf(active.id)} dropped at ${place(over.id)}.`
          : `${nameOf(active.id)} dropped. The order didn't change.`,
      onDragCancel: ({ active }) =>
        `Move cancelled. ${nameOf(active.id)} stays at ${place(active.id)}.`,
    },
  }
}
