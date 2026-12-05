import type { JobKind } from "@/lib/host"
import type {
  GenerateLane,
  GenerateLaneView,
  GenerateQueueItem,
  ViewGenerateLaneInput,
} from "./types"

/**
 * Job kinds that run on the generate lane: they report sampler steps and live
 * previews to the stage and save gallery images. A generate, an upscale of an
 * image already in the gallery, or a Remove background of one.
 */
export function onGenerateLane(kind: JobKind): boolean {
  return (
    kind === "generate" || kind === "upscale" || kind === "remove-background"
  )
}

/** The Job holding the GPU lane (running, or paused until resumed), if any. */
export function gpuLaneHolder<T extends GenerateQueueItem>(
  items: readonly T[]
): T | undefined {
  return items.find(
    (item) => item.status === "running" || item.status === "paused"
  )
}

/**
 * Read the generate lane from a GPU-queue snapshot. The queue is the only
 * source: a paused generate Job is `paused`, not running, and generate Jobs
 * waiting behind another kind of Job are `queued`.
 */
export function readGenerateLane(
  items: readonly GenerateQueueItem[]
): GenerateLane {
  const holder = gpuLaneHolder(items)
  if (holder && onGenerateLane(holder.kind)) {
    return holder.status === "paused"
      ? { state: "paused", jobId: holder.jobId }
      : { state: "running", jobId: holder.jobId }
  }
  if (items.some((item) => onGenerateLane(item.kind))) {
    return { state: "queued", jobId: null }
  }
  return { state: "idle", jobId: null }
}

/** Shown while a generate Job runs but has not reported a stage yet. */
const STARTING_MESSAGE = "Starting…"
/** Shown while generate Jobs wait for the GPU lane. */
const QUEUED_MESSAGE = "Waiting in the queue"
/** Shown while the generate Job holding the lane is paused. */
const PAUSED_MESSAGE = "Paused"

/**
 * What the studio shows for the generate lane. Step and status count only
 * when they belong to the running Job, so a paused or finished Job's last
 * step never sticks on screen.
 */
export function viewGenerateLane(
  input: ViewGenerateLaneInput
): GenerateLaneView {
  const lane = readGenerateLane(input.queue)
  if (lane.state === "idle") {
    return { state: "idle", message: null, step: null, max: null }
  }
  if (lane.state === "queued") {
    return { state: "queued", message: QUEUED_MESSAGE, step: null, max: null }
  }
  if (lane.state === "paused") {
    return { state: "paused", message: PAUSED_MESSAGE, step: null, max: null }
  }
  const status =
    input.genStatus?.jobId === lane.jobId && input.genStatus.message
      ? input.genStatus.message
      : STARTING_MESSAGE
  const step =
    input.genStep?.jobId === lane.jobId && input.genStep.max > 0
      ? input.genStep
      : null
  return {
    state: "running",
    message: status,
    step: step?.step ?? null,
    max: step?.max ?? null,
  }
}
