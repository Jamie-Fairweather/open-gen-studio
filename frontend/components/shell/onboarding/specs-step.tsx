"use client"

import { OnboardingErrorAlert } from "@/components/shell/onboarding-error-alert"
import { Button } from "@/components/ui/button"
import {
  bytesToGb,
  formatSpecGb,
  MIN_RAM_GB,
  MIN_VRAM_GB,
  REC_RAM_GB,
  REC_VRAM_GB,
} from "@/lib/first-run"
import { hasAtLeastGb } from "@/lib/hardware-fit"
import type { SystemSpecs } from "@/lib/host"
import { cn } from "@/lib/utils"
import { OnboardingStepFrame, useStageBusy } from "./step-frame"

/**
 * Hardware step: warns an under-powered PC, or one whose GPU can't run the ComfyUI build
 * setup would download, and lets the user continue anyway.
 */
export function SpecsStep({
  systemSpecs,
  gpuProblem,
  onContinue,
}: {
  systemSpecs: SystemSpecs | null
  /** Why the detected GPU can't run its ComfyUI build (from detection), or null. */
  gpuProblem: string | null
  onContinue: () => void
}) {
  const stageBusy = useStageBusy()
  const ramGb = bytesToGb(systemSpecs?.ramBytes)
  const vramGb = bytesToGb(systemSpecs?.vramBytes)

  return (
    <OnboardingStepFrame
      step="specs"
      title={
        gpuProblem
          ? "This GPU can't run local models"
          : "This PC may be under-powered"
      }
      primary={
        <Button type="button" disabled={stageBusy} onClick={onContinue}>
          Continue anyway
        </Button>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-center text-sm text-muted-foreground">
          Open Gen Studio runs image models locally. This machine looks short of
          the recommended hardware — generation may be slow, fail, or be
          unavailable.
        </p>
        {gpuProblem ? (
          <OnboardingErrorAlert
            title="Unsupported GPU"
            description={`${gpuProblem} If you continue, setup still downloads a ComfyUI build, but it is unlikely to run on this GPU.`}
          />
        ) : null}
        <div className="overflow-hidden rounded-lg border border-border">
          <table className="w-full text-left text-sm">
            <thead className="bg-muted/40 text-[0.6875rem] font-medium tracking-[0.06em] text-muted-foreground uppercase">
              <tr>
                <th className="px-3 py-2 font-medium"> </th>
                <th className="px-3 py-2 font-medium">This PC</th>
                <th className="px-3 py-2 font-medium">Minimum</th>
                <th className="px-3 py-2 font-medium">Recommended</th>
              </tr>
            </thead>
            <tbody>
              <SpecRow
                label="RAM"
                detectedGb={ramGb}
                short={ramGb != null && !hasAtLeastGb(ramGb, MIN_RAM_GB)}
                minGb={MIN_RAM_GB}
                recGb={REC_RAM_GB}
              />
              <SpecRow
                label="GPU VRAM"
                detectedGb={vramGb}
                // Unknown VRAM fails closed, like `meetsMinimumSpecs`.
                short={!hasAtLeastGb(vramGb, MIN_VRAM_GB)}
                minGb={MIN_VRAM_GB}
                recGb={REC_VRAM_GB}
              />
            </tbody>
          </table>
        </div>
        <p className="text-center text-xs text-muted-foreground">
          {systemSpecs?.gpuName
            ? `Detected GPU: ${systemSpecs.gpuName}`
            : "No supported discrete GPU was detected. Integrated graphics usually cannot run these models."}
        </p>
        <p className="text-center text-xs text-muted-foreground">
          You can continue anyway — setup will still run, but expect limited
          results on this hardware.
        </p>
      </div>
    </OnboardingStepFrame>
  )
}

function SpecRow({
  label,
  detectedGb,
  short,
  minGb,
  recGb,
}: {
  label: string
  detectedGb: number | null
  /** Below the minimum: shown in red and marked in text. */
  short: boolean
  minGb: number
  recGb: number
}) {
  return (
    <tr className="border-t border-border">
      <td className="px-3 py-2.5 font-medium">{label}</td>
      <td
        className={cn("px-3 py-2.5 tabular-nums", short && "text-destructive")}
      >
        {formatSpecGb(detectedGb)}
        {short ? <span className="sr-only"> (below minimum)</span> : null}
      </td>
      <td className="px-3 py-2.5 text-muted-foreground tabular-nums">
        {minGb} GB
      </td>
      <td className="px-3 py-2.5 text-muted-foreground tabular-nums">
        {recGb} GB
      </td>
    </tr>
  )
}
