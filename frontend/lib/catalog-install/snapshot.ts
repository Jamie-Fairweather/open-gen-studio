import type { DownloadSpec } from "@/lib/host"
import type { DownloadSnapshotLike, SpecJob } from "./types"

/** The Blueprint id a download job installs, or null when it installs something else. */
export function blueprintIdOf(job: SpecJob): string | null {
  return job.spec.kind === "blueprint" ? job.spec.id : null
}

/** The `id:arch` key the LoRA cards use for a job's variant, or null for any other job. */
export function loraKeyOf(job: SpecJob): string | null {
  return job.spec.kind === "lora" ? `${job.spec.id}:${job.spec.arch}` : null
}

/** The upscale id a download job installs, or null when it installs something else. */
export function upscaleIdOf(job: SpecJob): string | null {
  return job.spec.kind === "upscale" ? job.spec.id : null
}

/** The ControlNet or style catalog id a download job installs, or null for any other job. */
export function controlModelIdOf(job: SpecJob): string | null {
  return job.spec.kind === "control-model" ? job.spec.id : null
}

/** True when the download installs Prompt Tools (every tool shares one install job). */
export function isPromptToolsJob(job: SpecJob): boolean {
  return job.spec.kind === "prompt-tools"
}

/** Each of `jobs`' values from `pick`, skipping the jobs it gives null for. */
function pickAll(
  jobs: readonly SpecJob[],
  pick: (job: SpecJob) => string | null
): string[] {
  return jobs.flatMap((job) => {
    const value = pick(job)
    return value == null ? [] : [value]
  })
}

/** `pick` of the active job, or null when nothing runs or it is another kind. */
function pickActive(
  snapshot: DownloadSnapshotLike,
  pick: (job: SpecJob) => string | null
): string | null {
  return snapshot.active ? pick(snapshot.active) : null
}

/**
 * The download job installing the Catalog row `kind` `id`: the active one, else one
 * waiting in the queue, else a paused one; null when none is.
 */
export function downloadJobFor<J extends SpecJob>(
  snapshot: { active: J | null; queued: J[]; paused?: J[] },
  kind: DownloadSpec["kind"],
  id: string
): J | null {
  const installs = (job: J) =>
    job.spec.kind === kind && "id" in job.spec && job.spec.id === id
  const jobs = [
    ...(snapshot.active ? [snapshot.active] : []),
    ...snapshot.queued,
    ...(snapshot.paused ?? []),
  ]
  return jobs.find(installs) ?? null
}

/** Upscale ids currently active or queued in the download snapshot. */
export function liveUpscaleIds(snapshot: DownloadSnapshotLike): Set<string> {
  const active = pickActive(snapshot, upscaleIdOf)
  return new Set([
    ...(active ? [active] : []),
    ...pickAll(snapshot.queued, upscaleIdOf),
  ])
}

/** ControlNet and style catalog ids installing, queued or paused in the download snapshot. */
export function liveControlModelIds(
  snapshot: DownloadSnapshotLike & { paused?: SpecJob[] }
): Set<string> {
  const active = pickActive(snapshot, controlModelIdOf)
  return new Set([
    ...(active ? [active] : []),
    ...pickAll(snapshot.queued, controlModelIdOf),
    ...pickAll(snapshot.paused ?? [], controlModelIdOf),
  ])
}

/** Pending upscale ids that are not already live in the download queue. */
export function nextPendingUpscaleIds(
  pending: string[],
  snapshot: DownloadSnapshotLike
): string[] {
  const live = liveUpscaleIds(snapshot)
  return pending.filter((id) => !live.has(id))
}

/** Append an upscale id to pending if it is not already there. */
export function addPendingUpscaleId(pending: string[], id: string): string[] {
  return pending.includes(id) ? pending : [...pending, id]
}

/** Remove one upscale id from the pending-start list. */
export function dropPendingUpscaleId(pending: string[], id: string): string[] {
  return pending.filter((x) => x !== id)
}

/** Active download's Blueprint id, or null if the active job is not a Blueprint. */
export function installingBlueprintId(
  snapshot: DownloadSnapshotLike
): string | null {
  return pickActive(snapshot, blueprintIdOf)
}

/** Blueprint ids in the download queue (other kinds omitted). */
export function queuedBlueprintIds(snapshot: DownloadSnapshotLike): string[] {
  return pickAll(snapshot.queued, blueprintIdOf)
}

/** Active download's LoRA key, or null if the active job is not a LoRA. */
export function installingLoraKey(
  snapshot: DownloadSnapshotLike
): string | null {
  return pickActive(snapshot, loraKeyOf)
}

/** LoRA keys in the download queue (non-LoRA jobs omitted). */
export function queuedLoraKeys(snapshot: DownloadSnapshotLike): string[] {
  return pickAll(snapshot.queued, loraKeyOf)
}

/** Active download's upscale id, or null if not an upscale job. */
export function installingUpscaleId(
  snapshot: DownloadSnapshotLike
): string | null {
  return pickActive(snapshot, upscaleIdOf)
}

/** Upscale ids in the download queue (other kinds omitted). */
export function queuedUpscaleIds(snapshot: DownloadSnapshotLike): string[] {
  return pickAll(snapshot.queued, upscaleIdOf)
}
