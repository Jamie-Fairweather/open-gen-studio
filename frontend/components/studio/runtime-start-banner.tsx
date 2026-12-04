"use client"

import { CircleAlertIcon } from "lucide-react"
import { selectComfy } from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
} from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { revealComfyuiLog, type RuntimeInstall } from "@/lib/host"
import { notifyError } from "@/lib/notify"

/** The start error to show, or null when the banner should stay hidden. */
export function runtimeStartError(
  comfy: RuntimeInstall | null | undefined
): string | null {
  if (!comfy || comfy.installState !== "installed") return null
  if (comfy.status !== "stopped") return null
  return comfy.lastStartError?.trim() || null
}

/**
 * Failed ComfyUI start, or a ComfyUI that crashed after it was running, shown above the studio
 * instead of the setup wizard. The install is fine, so the fix is "Start again"; the log tail
 * lives in the file behind "View log".
 */
export function RuntimeStartBanner() {
  const comfy = useStudioSelector(selectComfy)
  const crashed = useStudioStore((s) => s.comfyCrashed)
  const runtimeBusy = useStudioStore((s) => s.runtimeBusy)
  const handleStartComfy = useStudioStore((s) => s.handleStartComfy)
  const error = runtimeStartError(comfy)
  if (!error) return null
  // Errors append the log tail after a blank line; the first line is the reason.
  const summary = error.split("\n")[0]

  return (
    <div className="border-b px-3 py-2">
      <Alert variant="error">
        <CircleAlertIcon />
        <AlertTitle>
          {crashed ? "ComfyUI stopped unexpectedly" : "ComfyUI didn't start"}
        </AlertTitle>
        <AlertDescription>
          <span className="line-clamp-2 break-words">{summary}</span>
        </AlertDescription>
        <AlertAction>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              void revealComfyuiLog().catch((e: unknown) => {
                notifyError(
                  e instanceof Error ? e.message : String(e),
                  "Couldn't open the ComfyUI log"
                )
              })
            }}
          >
            View log
          </Button>
          <Button
            size="sm"
            disabled={runtimeBusy}
            onClick={() => void handleStartComfy()}
          >
            Start again
          </Button>
        </AlertAction>
      </Alert>
    </div>
  )
}
