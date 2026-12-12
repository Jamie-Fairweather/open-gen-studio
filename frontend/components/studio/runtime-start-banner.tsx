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
import { explainError, type ExplainedError } from "@/lib/explain-error"
import { revealComfyuiLog, type RuntimeInstall } from "@/lib/host"
import { copyDiagnostics, notifyHostError } from "@/lib/host-error"

/**
 * A start error or crash in plain words, the way its toast says it. A known kind (out of
 * memory, a missing extension) is found anywhere, the log tail included; anything else is
 * its first line, which is the reason (the host adds the log tail after a blank line).
 * `title` says what happened, for an error that is not a known kind.
 */
export function explainStartError(
  error: string,
  title: string
): ExplainedError {
  const explained = explainError(error, title)
  if (explained.kind !== "unknown") return explained
  const reason = explainError(error.split("\n")[0] ?? "", title)
  return { ...explained, message: reason.message }
}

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
 * instead of the setup wizard. The install is fine, so the fix is "Start again". The reason is
 * said in plain words; the log tail lives in the file behind "View log", and Copy diagnostics
 * takes the raw text along with it.
 */
export function RuntimeStartBanner() {
  const comfy = useStudioSelector(selectComfy)
  const crashed = useStudioStore((s) => s.comfyCrashed)
  const runtimeBusy = useStudioStore((s) => s.runtimeBusy)
  const handleStartComfy = useStudioStore((s) => s.handleStartComfy)
  const error = runtimeStartError(comfy)
  if (!error) return null
  const title = crashed
    ? "ComfyUI stopped unexpectedly"
    : "ComfyUI didn't start"
  const explained = explainStartError(error, title)

  return (
    <div className="border-b px-3 py-2">
      <Alert variant="error">
        <CircleAlertIcon />
        <AlertTitle>{title}</AlertTitle>
        <AlertDescription className="gap-0.5">
          <span className="line-clamp-2 break-words">{explained.message}</span>
          <span className="line-clamp-2 text-xs">{explained.action}</span>
        </AlertDescription>
        <AlertAction>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              // copyDiagnostics shows its own failure.
              copyDiagnostics(explained).catch(() => {})
            }}
          >
            Copy diagnostics
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              void revealComfyuiLog().catch((e: unknown) => {
                notifyHostError(e, "Couldn't open the ComfyUI log")
              })
            }}
          >
            View log
          </Button>
          <Button
            size="sm"
            disabled={runtimeBusy}
            onClick={() => {
              // handleStartComfy shows its own failure.
              handleStartComfy().catch(() => {})
            }}
          >
            Start again
          </Button>
        </AlertAction>
      </Alert>
    </div>
  )
}
