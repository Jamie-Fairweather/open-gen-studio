"use client"

import { FirstRunInstallProgress } from "@/components/shell/first-run-install-progress"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import type { PromptToolsModelId } from "@/lib/host"
import { FirstRunStepFrame, useStageBusy } from "./step-frame"

/**
 * Install step: ComfyUI then the picked Blueprint download (and the chat model with Chat
 * mode on), with Retry on failure. The setup job can be paused and resumed, and "Change
 * Blueprint" (or "Change chat model") cancels only the model downloads and goes back a
 * step while ComfyUI carries on.
 */
export function InstallStep({
  title,
  blueprintId,
  chatModelId = null,
  backLabel = "Change Blueprint",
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
  /** The chat model setup installs too (Chat mode on), or null for none. */
  chatModelId?: PromptToolsModelId | null
  /** The Back button's text: what going back lets the user change. */
  backLabel?: string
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
  const chatModel = useStudioStore((s) =>
    chatModelId
      ? (s.promptToolsModels?.models.find((m) => m.id === chatModelId) ?? null)
      : null
  )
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
    <FirstRunStepFrame
      step="install"
      title={paused ? `${title} (paused)` : title}
      onBack={onChangeBlueprint}
      backLabel={backLabel}
      backDisabled={controlBusy}
      primary={primary()}
    >
      <div className="flex flex-col items-center">
        <FirstRunInstallProgress
          snapshot={snapshot}
          blueprintId={blueprintId}
          chatModelId={chatModelId}
          chatModel={chatModel}
          comfyReady={comfyReady}
          speedBps={speedBps}
          runtimeMessage={runtimeMessage}
          error={error}
          onRetry={onRetry}
          hideRetry
        />
      </div>
    </FirstRunStepFrame>
  )
}
