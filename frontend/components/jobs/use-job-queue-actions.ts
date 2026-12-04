"use client"

import { useState } from "react"
import { arrayMove } from "@dnd-kit/sortable"
import type { DragEndEvent } from "@dnd-kit/core"
import { clearNeedsConfirm } from "@/components/jobs/clear-queue-dialog"
import { queueDragAccessibility } from "@/components/jobs/queue-labels"
import { useStudioStore } from "@/components/studio/store"
import { onGenerateLane } from "@/lib/generate-lane"
import { clearJobQueue, reorderJobQueue, type JobQueueItem } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notifySuccess } from "@/lib/notify"

/**
 * Shared clear / reorder helpers for queue rail + expand dialog. The queue on screen only
 * changes from host snapshots, apart from a drag's guessed order, which is put back if the
 * move fails.
 */
export function useJobQueueActions() {
  const jobQueue = useStudioStore((s) => s.jobQueue)
  const setJobQueue = useStudioStore((s) => s.setJobQueue)
  const [clearConfirmOpen, setClearConfirmOpen] = useState(false)
  // Nothing left to clear: drop the confirm, so it doesn't pop up again with the next job.
  if (clearConfirmOpen && jobQueue.length === 0) setClearConfirmOpen(false)

  const waiting = jobQueue.filter((i) => i.status === "queued")
  const waitingIds = waiting.map((w) => w.jobId)

  /** Clear the queue, or the waiting jobs only, and show the queue the host returns. */
  async function clearQueue(waitingOnly: boolean) {
    try {
      const snap = await clearJobQueue(waitingOnly)
      useStudioStore.getState().receiveJobQueue(snap)
      notifySuccess(waitingOnly ? "Waiting jobs cleared" : "Queue cleared")
    } catch (e) {
      notifyHostError(e, "Couldn't clear the queue")
    }
  }

  /** The Clear button: asks first when a started job or several waiting jobs would go. */
  function requestClear() {
    if (clearNeedsConfirm(jobQueue)) {
      setClearConfirmOpen(true)
      return
    }
    // clearQueue shows its own failure.
    clearQueue(false).catch(() => {})
  }

  /**
   * Drop a dragged waiting job: show the new order at once, send the host the move (job and
   * new place among the waiting jobs), then show the queue it returns. A failed move puts the
   * old order back, unless a newer host snapshot already replaced the guess.
   */
  function reorderWaiting(event: DragEndEvent) {
    const { active, over } = event
    if (!over || active.id === over.id) return
    const jobId = String(active.id)
    const oldIndex = waitingIds.indexOf(jobId)
    const newIndex = waitingIds.indexOf(String(over.id))
    if (oldIndex < 0 || newIndex < 0) return
    const before = jobQueue
    const head = jobQueue.filter((i) => i.status !== "queued")
    const guess = [...head, ...arrayMove(waiting, oldIndex, newIndex)]
    setJobQueue(guess)
    reorderJobQueue(jobId, newIndex).then(
      (snap) => useStudioStore.getState().receiveJobQueue(snap),
      (e: unknown) => {
        if (useStudioStore.getState().jobQueue === guess) setJobQueue(before)
        notifyHostError(e, "Couldn't move the job")
      }
    )
  }

  return {
    jobQueue,
    waiting,
    waitingIds,
    clearQueue,
    requestClear,
    clearConfirmOpen,
    setClearConfirmOpen,
    reorderWaiting,
    /** Pass to `DndContext`'s `accessibility` so drags read job names, not ids. */
    dragAccessibility: queueDragAccessibility(waiting),
  }
}

/** Live sampler progress for the running generate or upscale job only. */
export function runningStepLabel(
  jobQueue: JobQueueItem[],
  genStep: { jobId: string; step: number; max: number } | null
): string | null {
  const running = jobQueue.find((i) => i.status === "running")
  if (
    running &&
    onGenerateLane(running.kind) &&
    genStep &&
    genStep.jobId === running.jobId &&
    genStep.max > 0
  ) {
    return `${genStep.step}/${genStep.max}`
  }
  return null
}
