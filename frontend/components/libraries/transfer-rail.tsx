"use client"

import {
  Progress,
  ProgressIndicator,
  ProgressTrack,
} from "@/components/ui/progress"
import { cn } from "@/lib/utils"

/**
 * Thick progress track; idle hides the indicator. `working` pulses the track while a step
 * runs that reports no progress of its own, so a long step doesn't look stuck.
 */
export function TransferRail({
  value,
  label,
  idle,
  working = false,
}: {
  value: number
  /** Accessible name of the progress bar, e.g. "Download progress". */
  label: string
  idle?: boolean
  working?: boolean
}) {
  return (
    <Progress value={idle ? 0 : value} aria-label={label} className="gap-0">
      <ProgressTrack
        data-working={working || undefined}
        className={cn(
          "h-3 rounded-full bg-white/[0.06]",
          idle && "border border-white/[0.06]",
          working && "animate-pulse motion-reduce:animate-none"
        )}
      >
        <ProgressIndicator
          className={cn("rounded-full", idle ? "opacity-0" : "duration-300")}
        />
      </ProgressTrack>
    </Progress>
  )
}
