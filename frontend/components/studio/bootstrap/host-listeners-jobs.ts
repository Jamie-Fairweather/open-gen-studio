import {
  listJobQueue,
  onJobProgress,
  onJobQueue,
  onJobsUpdated,
  type JobKind,
} from "@/lib/host"
import {
  finishGenerateJob,
  planGenerateJobUpdate,
  planGenerateProgress,
} from "@/lib/generate-lane"
import { isChatJob } from "@/lib/chat/job-origin"
import { explainError } from "@/lib/explain-error"
import { errorActions, notifyHostError } from "@/lib/host-error"
import { notify, notifyInfo, notifyProgress, notifyDismiss } from "@/lib/notify"
import {
  routeChatJobProgress,
  routeChatJobUpdate,
} from "@/components/studio/bootstrap/host-listeners-chat"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/**
 * One error toast per failed job: the `error` progress event and the `failed` job update
 * both report the same failure, so the second replaces the first instead of stacking.
 */
export function jobErrorToastId(jobId: string): string {
  return `job-error:${jobId}`
}

/**
 * Toast title for a generate-lane Job that failed: an upscale or a Remove background
 * says so, not "Generation".
 */
export function laneFailureTitle(kind: JobKind): string {
  switch (kind) {
    case "upscale":
      return "Upscale failed"
    case "remove-background":
      return "Couldn't remove the background"
    case "chat":
      return "Chat failed"
    case "generate":
    case "prompt-tools":
    case "select-mask":
      return "Generation failed"
  }
}

/** What the toast says when a generate-lane Job was cancelled. */
export function laneCancelledMessage(kind: JobKind): string {
  switch (kind) {
    case "upscale":
      return "Upscale was cancelled"
    case "remove-background":
      return "Remove background was cancelled"
    case "chat":
      return "Chat was cancelled"
    case "generate":
    case "prompt-tools":
    case "select-mask":
      return "Generation was cancelled"
  }
}

/**
 * Bind job-updated, job-progress, and job-queue host events; writes generate-lane state into
 * the store. Events of Jobs Chat queued go to `host-listeners-chat.ts` before any Image
 * handler sees them.
 */
export function registerJobListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onJobsUpdated((job) => {
      if (isChatJob(job)) {
        routeChatJobUpdate(getStore, job)
        return
      }
      const plan = planGenerateJobUpdate(job)
      if (plan.action === "ignore") return
      if (plan.action === "prune") {
        // Defensive: prune even if jobs://queue was missed (ghost chips).
        getStore().setJobQueue((prev) => prev.filter((i) => i.jobId !== job.id))
        return
      }
      finishGenerateJob(getStore, job.id)
      if (plan.notify === "failed") {
        notifyHostError(plan.message, laneFailureTitle(job.kind), {
          id: jobErrorToastId(job.id),
        })
      }
      if (plan.notify === "partial") {
        notify({
          title: "Some images were not saved",
          description: plan.message,
          type: "warning",
          actions: errorActions(explainError(plan.message)),
        })
      }
      if (plan.notify === "cancelled") {
        notifyInfo("Cancelled", laneCancelledMessage(job.kind), "job")
      }
    })
  )

  handles.add(
    onJobProgress((p) => {
      // A Job Chat queued reports to the chat, whatever its kind: never to the stage,
      // the mask editor or Tools.
      if (isChatJob(p)) {
        routeChatJobProgress(getStore, p)
        return
      }
      // Routed on the job's kind, not on the ids the tools hold: a Prompt Tools event
      // never reaches the generate lane, even before its tool knows the job id.
      if (p.kind === "prompt-tools") {
        getStore().handleToolJobProgress(p)
        return
      }
      // Select by name reports to the mask editor, never to the stage.
      if (p.kind === "select-mask") {
        getStore().handleSelectMaskProgress(p)
        return
      }

      const plan = planGenerateProgress(p)
      if (plan.action === "runtime-start") {
        notifyProgress("runtime", "Starting runtime", plan.message)
        getStore().setGenStatus({ jobId: plan.jobId, message: plan.message })
        return
      }
      if (plan.action === "status") {
        notifyDismiss("runtime")
        getStore().setGenStatus({ jobId: plan.jobId, message: plan.message })
        return
      }
      if (plan.action === "paused") {
        // The lane turns `paused` from jobs://queue; drop the frozen step.
        notifyDismiss("runtime")
        getStore().dropGenProgress(plan.jobId)
        return
      }
      if (plan.action === "dismiss-runtime") {
        notifyDismiss("runtime")
        return
      }
      if (plan.action === "step") {
        notifyDismiss("runtime")
        getStore().setGenStep({
          jobId: plan.jobId,
          step: plan.step,
          max: plan.max,
        })
        return
      }
      if (plan.action === "preview") {
        notifyDismiss("runtime")
        getStore().queueLivePreview(plan.path)
        return
      }
      notifyDismiss("runtime")
      finishGenerateJob(getStore, p.jobId)
      if (plan.notify === "cancelled") {
        notifyInfo("Cancelled", plan.message, "job")
      }
      if (plan.notify === "error") {
        notifyHostError(plan.message, laneFailureTitle(p.kind), {
          id: jobErrorToastId(p.jobId),
        })
      }
    })
  )

  // The generate lane (running, paused, queued) is read from `jobQueue`, so the
  // first load restores it after a restart just like a live update does.
  // `receiveJobQueue` drops a snapshot older than the one shown, so a slow
  // first load never overwrites a newer live one.
  void listJobQueue()
    .then((snap) => getStore().receiveJobQueue(snap))
    .catch(() => {})
  handles.add(onJobQueue((snap) => getStore().receiveJobQueue(snap)))
}
