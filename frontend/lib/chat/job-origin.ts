import type { ChatJobRef, JobKind } from "@/lib/host"

/**
 * The fields that say who queued a Job. Every `jobs://progress` and `jobs://updated` event
 * and every `jobs://queue` item carries them.
 */
export type JobOrigin = {
  kind: JobKind
  chat?: ChatJobRef | null
}

/**
 * True for a Job Chat queued: the chat model's own turn (kind `chat`), or a picture step
 * (generate, upscale, Select by name, Remove background) its turn marked with `chat`. The
 * Image screens never react to these; they report to the chat instead.
 */
export function isChatJob(job: JobOrigin): boolean {
  return job.kind === "chat" || job.chat != null
}
