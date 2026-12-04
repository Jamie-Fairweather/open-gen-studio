"use client"

import {
  AlertDialog,
  AlertDialogClose,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogPopup,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog"
import { Button } from "@/components/ui/button"
import type { JobQueueItem } from "@/lib/host"

/** What the queue would lose on Clear: the job holding the GPU, and how many wait behind it. */
export type ClearQueueSummary = {
  /** The running or paused job, whose progress a full clear throws away. */
  started: "running" | "paused" | null
  waiting: number
}

/** Count what a Clear would cancel. */
export function summarizeClear(
  queue: readonly JobQueueItem[]
): ClearQueueSummary {
  // The snapshot only holds running, paused and queued jobs.
  const holder = queue.find((i) => i.status !== "queued")
  return {
    started: holder
      ? holder.status === "paused"
        ? "paused"
        : "running"
      : null,
    waiting: queue.filter((i) => i.status === "queued").length,
  }
}

/**
 * Clear asks first when it would stop a job that has started (running, or paused with its
 * progress kept) or throw away more than one waiting job. A single waiting job clears at once.
 */
export function clearNeedsConfirm(queue: readonly JobQueueItem[]): boolean {
  const { started, waiting } = summarizeClear(queue)
  return started !== null || waiting > 1
}

/** Plain-words line for the confirm: what a full clear cancels. */
export function describeClear({ started, waiting }: ClearQueueSummary): string {
  const jobs = waiting === 1 ? "1 waiting job" : `${waiting} waiting jobs`
  if (started === "running") {
    return waiting > 0
      ? `This stops the running job and cancels ${jobs}.`
      : "This stops the running job."
  }
  if (started === "paused") {
    return waiting > 0
      ? `This cancels the paused job and ${jobs}.`
      : "This cancels the paused job."
  }
  return `This cancels ${jobs}.`
}

/**
 * Confirm for Clear queue. Offers "Clear waiting only" when a started job would survive it,
 * so the user can drop the backlog without losing the job in progress.
 */
export function ClearQueueDialog({
  open,
  onOpenChange,
  queue,
  onClear,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  queue: readonly JobQueueItem[]
  onClear: (waitingOnly: boolean) => void
}) {
  const summary = summarizeClear(queue)
  const canClearWaiting = summary.started !== null && summary.waiting > 0

  return (
    <AlertDialog open={open && queue.length > 0} onOpenChange={onOpenChange}>
      <AlertDialogPopup>
        <AlertDialogHeader>
          <AlertDialogTitle>Clear the queue?</AlertDialogTitle>
          <AlertDialogDescription>
            {describeClear(summary)}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogClose render={<Button variant="outline" />}>
            Cancel
          </AlertDialogClose>
          {canClearWaiting ? (
            <AlertDialogClose
              render={<Button variant="outline" />}
              onClick={() => onClear(true)}
            >
              Clear waiting only
            </AlertDialogClose>
          ) : null}
          <AlertDialogClose
            render={<Button variant="destructive" />}
            onClick={() => onClear(false)}
          >
            {summary.started !== null ? "Clear all" : "Clear queue"}
          </AlertDialogClose>
        </AlertDialogFooter>
      </AlertDialogPopup>
    </AlertDialog>
  )
}
