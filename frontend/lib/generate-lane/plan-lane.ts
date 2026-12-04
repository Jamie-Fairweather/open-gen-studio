import type { PlanGenerateLaneInput, PlanGenerateLaneResult } from "./types"

/** GPU-queue collision: start a fresh lane, or enqueue behind the lane holder. */
export function planGenerateLane(
  input: PlanGenerateLaneInput
): PlanGenerateLaneResult {
  const followLive = !input.generating
  if (input.laneHeld) return { action: "enqueue", followLive }
  return { action: "start-lane", followLive }
}
