"use client"

import { OnboardingInstallProgress } from "@/components/shell/onboarding-install-progress"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { OnboardingStepFrame, useStageBusy } from "./step-frame"

/**
 * Install step: ComfyUI then the picked Blueprint download, with Retry on failure. The
 * setup job can be paused and resumed, and "Change Blueprint" cancels only the Blueprint
 * download and goes back to the picker while ComfyUI carries on.
 */
export function InstallStep({
  title,
  blueprintId,
  comfyReady,
  error,
  onRetry,
  setupJobStatus,
  controlBusy,
  onPause,
  onResume,
  onChangeBlueprint,
}: {
  title: string
  blueprintId: string | null
  comfyReady: boolean
  /** What failed, or null while installing. Shows Retry in the footer. */
  error: string | null
  onRetry: () => void
  /** Status of the job Pause / Resume acts on, or null when there's none to control. */
  setupJobStatus: string | null
  /** A Pause, Resume or Change Blueprint request is in flight. */
  controlBusy: boolean
  onPause: () => void
  onResume: () => void
  onChangeBlueprint: () => void
}) {
  const stageBusy = useStageBusy()
  const snapshot = useStudioStore((s) => s.downloadSnapshot)
  const speedBps = useStudioStore((s) => s.downloadSpeedBps)
  const runtimeMessage = useStudioStore((s) => s.runtimeMessage)
  const paused = setupJobStatus === "paused"

  function primary() {
    if (error) {
      return (
        <Button type="button" onClick={onRetry}>
          Retry
        </Button>
      )
    }
    if (setupJobStatus == null) {
      return (
        <span className="text-xs text-muted-foreground tabular-nums">
          Installing…
        </span>
      )
    }
    return (
      <Button
        type="button"
        variant="outline"
        disabled={controlBusy || stageBusy}
        onClick={paused ? onResume : onPause}
      >
        {paused ? "Resume" : "Pause"}
      </Button>
    )
  }

  return (
    <OnboardingStepFrame
      step="install"
      title={paused ? `${title} (paused)` : title}
      onBack={onChangeBlueprint}
      backLabel="Change Blueprint"
      backDisabled={controlBusy}
      primary={primary()}
    >
      <div className="flex flex-col items-center">
        <OnboardingInstallProgress
          snapshot={snapshot}
          blueprintId={blueprintId}
          comfyReady={comfyReady}
          speedBps={speedBps}
          runtimeMessage={runtimeMessage}
          error={error}
          onRetry={onRetry}
          hideRetry
        />
      </div>
    </OnboardingStepFrame>
  )
}
