import {
  onChatMessageUpdated,
  onChatThreadUpdated,
  type JobProgress,
  type JobUpdated,
} from "@/lib/host"
import { isTerminalJobStatus } from "@/components/studio/slices/chat"
import type {
  GetStore,
  HostListenerHandles,
} from "@/components/studio/bootstrap/host-listeners-shared"

/**
 * A `jobs://progress` event of a Job Chat queued (`isChatJob`). `host-listeners-jobs.ts`
 * sends it here instead of to the Image screens, so the stage, the mask editor and Tools
 * never see it.
 */
export function routeChatJobProgress(getStore: GetStore, p: JobProgress) {
  getStore().handleChatJobProgress(p)
}

/**
 * A `jobs://updated` event of a Job Chat queued (`isChatJob`). A finished one leaves the
 * shared Job rail even if its `jobs://queue` snapshot was missed (no ghost chips), and
 * nothing else on the Image screens moves: no lane finish, toast or live-preview change.
 */
export function routeChatJobUpdate(getStore: GetStore, job: JobUpdated) {
  if (isTerminalJobStatus(job.status)) {
    getStore().setJobQueue((prev) => prev.filter((i) => i.jobId !== job.id))
  }
  getStore().handleChatJobUpdate(job)
}

/**
 * Bind `chat://thread-updated` (a thread was made, changed or deleted, so the thread rail
 * and the open thread read it again, or drop it) and `chat://message-updated` (a running
 * turn wrote its message, so the open thread shows it). A deleted Gallery picture reaches
 * the open thread through the gallery listener (`handleChatGalleryDeleted`).
 */
export function registerChatListeners(
  handles: HostListenerHandles,
  getStore: GetStore
) {
  handles.add(
    onChatThreadUpdated((update) => getStore().handleChatThreadUpdated(update))
  )
  handles.add(
    onChatMessageUpdated((update) =>
      getStore().handleChatMessageUpdated(update)
    )
  )
}
