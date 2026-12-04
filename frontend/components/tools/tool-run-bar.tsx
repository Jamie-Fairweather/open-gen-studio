"use client"

import { Loader2Icon, SparklesIcon } from "lucide-react"
import type { ToolProgress } from "@/components/studio/slices/tools"
import { Button } from "@/components/ui/button"
import {
  Progress,
  ProgressIndicator,
  ProgressTrack,
} from "@/components/ui/progress"

/**
 * Run/cancel strip plus status/error for a tool job. Cancel shows for the whole run,
 * including before the host has given the job an id (the store sends it once it has).
 * While the model writes, `progress` moves a bar under the status line.
 */
export function ToolRunBar({
  label,
  busy,
  cancelling,
  disabled,
  status,
  error,
  progress = null,
  onRun,
  onCancel,
}: {
  label: string
  busy: boolean
  cancelling: boolean
  disabled: boolean
  status: string | null
  error: string | null
  /** How much the model has written so far; null hides the bar. */
  progress?: ToolProgress | null
  onRun: () => void
  onCancel: () => void
}) {
  return (
    <>
      <div className="flex flex-wrap items-center gap-2 border-t border-border pt-4">
        <Button
          type="button"
          className="min-h-9 min-w-[9rem] gap-1.5"
          disabled={busy || disabled}
          onClick={onRun}
        >
          {busy ? (
            <Loader2Icon className="size-4 animate-spin" />
          ) : (
            <SparklesIcon className="size-4" />
          )}
          {label}
        </Button>
        {busy ? (
          <Button
            type="button"
            variant="ghost"
            className="min-h-9"
            disabled={cancelling}
            onClick={onCancel}
          >
            Cancel
          </Button>
        ) : null}
        {status ? (
          <p className="text-xs text-muted-foreground">{status}</p>
        ) : null}
      </div>
      {busy && progress ? <WritingProgress progress={progress} /> : null}
      {error ? (
        <p className="text-sm text-destructive" role="alert">
          {error}
        </p>
      ) : null}
    </>
  )
}

/**
 * How much text the model has written, of the most it may write. It usually finishes well
 * before that most, so the bar stops short and the run then ends.
 */
function WritingProgress({ progress }: { progress: ToolProgress }) {
  const { step, max } = progress
  const count = `${step} of up to ${max}`
  return (
    <div className="flex items-center gap-2">
      <Progress
        value={Math.min(step, max)}
        max={max}
        aria-label="Text written"
        getAriaValueText={() => `${count} pieces of text written`}
        className="flex-1 gap-0"
      >
        <ProgressTrack className="h-1 bg-muted">
          <ProgressIndicator className="rounded-full duration-300" />
        </ProgressTrack>
      </Progress>
      <span
        aria-hidden
        title="Pieces of text the model has written. It usually finishes well before the limit."
        className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums"
      >
        {count}
      </span>
    </div>
  )
}
