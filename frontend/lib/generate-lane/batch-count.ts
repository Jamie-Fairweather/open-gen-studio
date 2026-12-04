import { GENERATE_BATCH_MAX } from "@/lib/generated/bindings"

/** Most images one Generate can queue - owned by Rust (`generate::BATCH_MAX`). */
export { GENERATE_BATCH_MAX }

/**
 * A batch count the host accepts: a whole number from 1 to `GENERATE_BATCH_MAX`.
 * Anything else (a stale saved value, NaN) falls back to 1.
 */
export function clampBatchCount(value: unknown): number {
  if (typeof value !== "number" || !Number.isFinite(value)) return 1
  return Math.min(GENERATE_BATCH_MAX, Math.max(1, Math.round(value)))
}
