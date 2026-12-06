"use client"

import { useSortable } from "@dnd-kit/sortable"
import { CSS } from "@dnd-kit/utilities"
import { GripVerticalIcon, PauseIcon, PlayIcon, XIcon } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { WithTooltip } from "@/components/ui/tooltip"
import type { JobQueueItem } from "@/lib/host"
import { cn } from "@/lib/utils"
import {
  BLOCKED_BY_PAUSED_HINT,
  jobActionLabel,
  queueLabel,
  statusLabel,
} from "@/components/jobs/queue-labels"

/** Approx px for icon + gaps + two action buttons + chip padding. */
export const CHIP_CHROME_PX = 12 + 8 + 48 + 12

/** Every fixed status a chip can show (see `statusLabel`). */
const FIXED_STATUSES = [
  "Waiting",
  "Blocked",
  "Paused",
  "Running",
  "Pausing…",
  "Cancelling…",
]

/** Shared status column width in ch so chips don't jump as steps or states change. */
export function statusSlotCh(maxSteps: number): number {
  const stepSample = maxSteps > 0 ? `${maxSteps}/${maxSteps}` : "0/0"
  return Math.max(...FIXED_STATUSES.map((s) => s.length), stepSample.length)
}

/**
 * A chip's main line: the job's prompt snippet, so queued runs of one Blueprint tell apart,
 * else its label ("Chat" for a job Chat queued). The label then shows on a smaller second
 * line.
 */
export function chipText(item: JobQueueItem): string {
  return item.prompt ?? queueLabel(item)
}

/** Shared label column width in ch, capped so one long name doesn't dominate. */
export function labelSlotCh(labels: string[]): number {
  let longest = 10
  for (const label of labels) {
    if (label.length > longest) longest = label.length
  }
  // Cap so one absurd name doesn't dominate the strip.
  return Math.min(18, longest)
}

/** Chip pixel width from chrome plus label/status character slots. */
export function chipWidthPx(labelCh: number, statusCh: number): number {
  // text-xs ≈ 7px/ch for Outfit; mono status is similar with tabular-nums.
  return Math.round(CHIP_CHROME_PX + labelCh * 7 + statusCh * 7)
}

/**
 * Compact rail chip; queued items drag, action slots stay two-wide. `blocked` marks a waiting
 * job that can't start because a paused job holds the GPU.
 */
export function SortableChip({
  item,
  stepLabel,
  chipWidth,
  statusCh,
  labelCh,
  fresh,
  blocked = false,
  onPause,
  onResume,
  onCancel,
}: {
  item: JobQueueItem
  stepLabel: string | null
  chipWidth: number
  statusCh: number
  labelCh: number
  fresh?: boolean
  blocked?: boolean
  onPause: () => void
  onResume: () => void
  onCancel: () => void
}) {
  const running = item.status === "running"
  const paused = item.status === "paused"
  const waiting = item.status === "queued"
  // Asked to pause or cancel, but it holds the GPU until its run has stopped.
  const stopping = running ? item.stopping : null
  const isBlocked = waiting && blocked
  const label = queueLabel(item)
  const {
    attributes,
    listeners,
    setNodeRef,
    transform,
    transition,
    isDragging,
  } = useSortable({
    id: item.jobId,
    disabled: !waiting,
  })

  return (
    <div
      ref={setNodeRef}
      style={{
        transform: CSS.Transform.toString(transform),
        transition,
        width: chipWidth,
      }}
      className={cn(
        "flex h-8 shrink-0 items-center gap-1 rounded-lg border bg-card/40 pr-0.5 pl-1.5",
        fresh && "animate-queue-chip-in border-primary/45 bg-primary/[0.06]",
        running && "border-primary/35 bg-primary/[0.04]",
        paused && "border-border/70",
        waiting && "border-border/50",
        isDragging && "z-10 opacity-80 shadow-lg"
      )}
    >
      <div className="flex size-3 shrink-0 items-center justify-center">
        {waiting ? (
          <button
            type="button"
            className="text-muted-foreground hover:text-foreground"
            aria-label={jobActionLabel("Drag to reorder", item)}
            {...attributes}
            {...listeners}
          >
            <GripVerticalIcon className="size-3" />
          </button>
        ) : running ? (
          <Spinner className="size-3 text-primary" />
        ) : (
          <PauseIcon className="size-3 text-muted-foreground" />
        )}
      </div>

      <p className="flex min-w-0 flex-1 items-center gap-1 text-xs tracking-tight">
        <span
          className="flex min-w-0 flex-col"
          style={{ width: `${labelCh}ch` }}
          title={item.prompt ? `${label}\n${item.prompt}` : label}
        >
          <span className="truncate leading-[14px] font-medium">
            {chipText(item)}
          </span>
          {item.prompt ? (
            <span className="truncate text-3xs leading-[12px] text-muted-foreground">
              {label}
            </span>
          ) : null}
        </span>
        {isBlocked ? (
          <WithTooltip label={BLOCKED_BY_PAUSED_HINT}>
            <span
              className="shrink-0 cursor-default font-mono text-2xs leading-none text-warning-foreground tabular-nums"
              style={{ width: `${statusCh}ch` }}
            >
              {statusLabel(item, stepLabel, { blocked: true })}
              {/* Screen readers get the whole reason, not just "Blocked". */}
              <span className="sr-only"> by paused job</span>
            </span>
          </WithTooltip>
        ) : (
          <span
            className={cn(
              "shrink-0 font-mono text-2xs leading-none text-muted-foreground tabular-nums",
              running && !stopping && "text-primary",
              paused && "text-foreground/80"
            )}
            style={{ width: `${statusCh}ch` }}
          >
            {statusLabel(item, stepLabel)}
          </span>
        )}
      </p>

      {/* Always two action slots so running↔waiting doesn't shift neighbors. */}
      <div className="flex w-12 shrink-0 items-center justify-end">
        {running && !stopping ? (
          <WithTooltip label="Pause job">
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              className="size-6"
              aria-label={jobActionLabel("Pause job", item)}
              onClick={onPause}
            >
              <PauseIcon className="size-3" />
            </Button>
          </WithTooltip>
        ) : paused ? (
          <WithTooltip label="Resume job">
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              className="size-6"
              aria-label={jobActionLabel("Resume job", item)}
              onClick={onResume}
            >
              <PlayIcon className="size-3" />
            </Button>
          </WithTooltip>
        ) : (
          <span className="size-6" aria-hidden />
        )}
        <WithTooltip label={running || paused ? "Cancel job" : "Remove"}>
          <Button
            type="button"
            size="icon-xs"
            variant="ghost"
            className="size-6 text-muted-foreground hover:text-foreground"
            aria-label={jobActionLabel(
              running || paused ? "Cancel job" : "Remove from queue",
              item
            )}
            disabled={stopping === "cancel"}
            onClick={onCancel}
          >
            <XIcon className="size-3" />
          </Button>
        </WithTooltip>
      </div>
    </div>
  )
}
