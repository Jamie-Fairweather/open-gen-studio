import {
  readGenerateLane,
  viewGenerateLane,
  type GenerateLaneView,
} from "@/lib/generate-lane"
import type { StudioStore } from "../studio-store-types"

/**
 * The generate lane as the studio shows it, read from the GPU queue. Use with
 * `useStudioSelector` (shallow): the view is a new flat object each call.
 */
export function selectGenerateLane(s: StudioStore): GenerateLaneView {
  return viewGenerateLane({
    queue: s.jobQueue,
    genStep: s.genStep,
    genStatus: s.genStatus,
  })
}

/** Some generate Job is on the lane (running, paused or waiting): Generate adds to the queue. */
export function selectGenerating(s: StudioStore): boolean {
  return readGenerateLane(s.jobQueue).state !== "idle"
}
