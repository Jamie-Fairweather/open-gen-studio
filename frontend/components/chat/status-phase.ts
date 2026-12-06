import type { ChatJobLive } from "@/components/studio/slices/chat"
import type { JobQueueItem, JobStage } from "@/lib/host"

/** What a running turn's status line says, worked out from its Jobs' events. */
export type ChatStatusPhase =
  /** Its next Job waits behind `ahead` others in the queue. */
  | { kind: "waiting"; ahead: number }
  /**
   * A line the host wrote for the Job as it gets going: "Loading models…", "Reading the
   * conversation…", "Starting runtime…", "Cancelling…".
   */
  | { kind: "line"; text: string }
  /** The chat model is writing; `tokens` so far, once it has started. */
  | { kind: "thinking"; tokens: number | null }
  /** A picture is being made: sampler `step` of `max`, and the latest preview frame. */
  | {
      kind: "making"
      step: number | null
      max: number | null
      previewPath: string | null
      previewRev: number
    }
  /** Its Job was paused from the queue. */
  | { kind: "paused" }

/** The line before a turn's first Job reports anything. */
export const STARTING_LINE = "Getting ready…"

/** Stages a picture Job reports while it gets going, before it makes anything. */
const SETUP_STAGES: JobStage[] = ["start", "upscale", "pausing", "cancelling"]

/** The phase of `job`, which has reported at least once. */
function livePhase(job: ChatJobLive): ChatStatusPhase {
  if (job.status === "paused" || job.stage === "paused") {
    return { kind: "paused" }
  }
  if (job.kind === "chat") {
    if (job.stage === "step") return { kind: "thinking", tokens: job.step }
    return { kind: "line", text: job.message || STARTING_LINE }
  }
  if (job.stage && SETUP_STAGES.includes(job.stage) && job.message) {
    return { kind: "line", text: job.message }
  }
  return {
    kind: "making",
    step: job.step,
    max: job.max,
    previewPath: job.previewPath,
    previewRev: job.previewRev,
  }
}

/**
 * The status line of assistant message `messageId` while its turn runs, from the Jobs the
 * turn queued: the one running (its progress events), else the next one waiting (its
 * place in the `jobs://queue` snapshot).
 */
export function chatStatusPhase(
  messageId: string,
  jobs: Record<string, ChatJobLive>,
  queue: JobQueueItem[]
): ChatStatusPhase {
  const mine = Object.values(jobs).filter(
    (j) => j.chat?.messageId === messageId
  )
  const reporting = mine.find((j) => j.status !== "queued" && j.stage !== null)
  if (reporting) return livePhase(reporting)

  const at = queue.findIndex((item) => item.chat?.messageId === messageId)
  const item = queue[at]
  if (item) {
    if (item.status === "paused") return { kind: "paused" }
    if (item.status === "running") {
      return item.kind === "chat"
        ? { kind: "line", text: STARTING_LINE }
        : {
            kind: "making",
            step: null,
            max: null,
            previewPath: null,
            previewRev: 0,
          }
    }
    if (at > 0) return { kind: "waiting", ahead: at }
  }
  return { kind: "line", text: STARTING_LINE }
}

/** The words of `phase`, as the status line reads them out. */
export function chatStatusText(phase: ChatStatusPhase): string {
  switch (phase.kind) {
    case "waiting":
      return `Waiting for ${phase.ahead} ${phase.ahead === 1 ? "job" : "jobs"} ahead…`
    case "line":
      return phase.text
    case "thinking":
      return phase.tokens
        ? `Thinking… ${phase.tokens} ${phase.tokens === 1 ? "token" : "tokens"}`
        : "Thinking…"
    case "making":
      return phase.step != null && phase.max
        ? `Making… step ${phase.step} of ${phase.max}`
        : "Making…"
    case "paused":
      return "Paused. Resume it from the queue."
  }
}
