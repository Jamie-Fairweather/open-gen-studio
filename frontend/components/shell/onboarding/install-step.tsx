"use client"

import { OnboardingInstallProgress } from "@/components/shell/onboarding-install-progress"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { OnboardingStepFrame } from "./step-frame"

/** Install step: ComfyUI then the picked Blueprint download, with Retry on failure. */
export function InstallStep({
  title,
  blueprintId,
  comfyReady,
  error,
  onRetry,
}: {
  title: string
  blueprintId: string | null
  comfyReady: boolean
  /** What failed, or null while installing. Shows Retry in the footer. */
  error: string | null
  onRetry: () => void
}) {
  const snapshot = useStudioStore((s) => s.downloadSnapshot)
  const speedBps = useStudioStore((s) => s.downloadSpeedBps)
  const runtimeMessage = useStudioStore((s) => s.runtimeMessage)

  return (
    <OnboardingStepFrame
      step="install"
      title={title}
      primary={
        error ? (
          <Button type="button" onClick={onRetry}>
            Retry
          </Button>
        ) : (
          <span className="text-xs text-muted-foreground tabular-nums">
            Installing…
          </span>
        )
      }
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
