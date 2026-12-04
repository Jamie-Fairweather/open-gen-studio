"use client"

import { HourglassIcon, Loader2Icon, PauseIcon } from "lucide-react"
import { selectGenerateLane } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import type { GenerateLaneView } from "@/lib/generate-lane"
import { cn } from "@/lib/utils"

/**
 * On-stage status for the generate lane: the stage line (upscale, queue, run…),
 * the sampler step, or Paused / Waiting. Nothing when the lane is idle.
 */
export function GenerationStatus({ lane }: { lane: GenerateLaneView }) {
  if (lane.state === "idle" || !lane.message) return null
  const { step, max } = lane
  const hasStep = step != null && max != null
  const percent = hasStep ? Math.min(100, (step / Math.max(max, 1)) * 100) : 0
  const Icon =
    lane.state === "paused"
      ? PauseIcon
      : lane.state === "queued"
        ? HourglassIcon
        : Loader2Icon

  return (
    <div className="pointer-events-none absolute inset-x-0 top-4 z-10 flex justify-center px-4">
      <div
        role="status"
        className="flex max-w-full min-w-44 flex-col gap-1.5 rounded-2xl border border-border bg-card/90 px-3.5 py-2 text-xs shadow-lg backdrop-blur-md"
      >
        <div className="flex items-center gap-2">
          <Icon
            aria-hidden
            className={cn(
              "size-3.5 shrink-0",
              lane.state === "running" && "animate-spin text-primary",
              lane.state !== "running" && "text-muted-foreground"
            )}
          />
          <span className="truncate font-medium text-foreground">
            {lane.message}
          </span>
          {hasStep ? (
            // The prompt bar's progressbar carries the step for assistive tech;
            // announcing every step here would be noise.
            <span
              aria-hidden
              className="ms-auto font-mono text-muted-foreground tabular-nums"
            >
              {step}/{max}
            </span>
          ) : null}
        </div>
        {lane.state === "running" ? (
          <div
            aria-hidden
            className="h-1 overflow-hidden rounded-full bg-muted"
          >
            <div
              className="h-full rounded-full bg-primary transition-[width] duration-300 ease-out"
              style={{ width: `${percent}%` }}
            />
          </div>
        ) : null}
      </div>
    </div>
  )
}

/**
 * Subscribes to the lane on its own, so step events re-render only this badge,
 * and shows it only while the stage follows the live generate.
 */
export function StudioGenerationStatus() {
  const lane = useStudioSelector(selectGenerateLane)
  const followLive = useStudioStore((s) => s.followLive)
  if (!followLive) return null
  return <GenerationStatus lane={lane} />
}
