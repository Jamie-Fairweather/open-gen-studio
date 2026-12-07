"use client"

import { Loader2Icon, PauseIcon } from "lucide-react"
import { useStudioStore } from "@/components/studio/store"
import { gallerySrc } from "@/lib/host"
import { cn } from "@/lib/utils"
import { LIVE_PREVIEW } from "./chat-picture"
import { chatStatusPhase, chatStatusText } from "./status-phase"

/**
 * One assistant message's status line while its turn runs, small and quiet: waiting for
 * the queue, loading models, reading the conversation, thinking (with tokens), then
 * making (with steps and the live preview, at the same modest size as the pictures). It
 * reads the Jobs the turn queued, so it carries on wherever the turn is when the thread
 * opens.
 */
export function StatusLine({ messageId }: { messageId: string }) {
  const jobs = useStudioStore((s) => s.chatJobs)
  const queue = useStudioStore((s) => s.jobQueue)
  const phase = chatStatusPhase(messageId, jobs, queue)
  const text = chatStatusText(phase)
  const making = phase.kind === "making" ? phase : null
  const percent =
    making && making.step != null && making.max
      ? Math.min(100, (making.step / making.max) * 100)
      : null

  return (
    <div className="flex w-full flex-col gap-2">
      <p
        role="status"
        className="flex items-center gap-2 text-sm text-muted-foreground"
      >
        {phase.kind === "paused" ? (
          <PauseIcon aria-hidden className="size-3.5" />
        ) : (
          <Loader2Icon aria-hidden className="size-3.5 animate-spin" />
        )}
        <span className="tabular-nums">{text}</span>
      </p>
      {percent !== null ? (
        <div
          role="progressbar"
          aria-label="Making the picture"
          aria-valuemin={0}
          aria-valuemax={making?.max ?? 100}
          aria-valuenow={making?.step ?? 0}
          className="h-1 w-full max-w-sm overflow-hidden rounded-full bg-foreground/8"
        >
          <div
            className="h-full bg-primary transition-[width] duration-300 ease-out motion-reduce:transition-none"
            style={{ width: `${percent}%` }}
          />
        </div>
      ) : null}
      {making?.previewPath ? (
        // eslint-disable-next-line @next/next/no-img-element -- a local preview frame
        <img
          src={gallerySrc(making.previewPath, making.previewRev)}
          alt="Live preview"
          className={cn(
            "block h-auto w-auto rounded-xl bg-muted object-contain",
            LIVE_PREVIEW
          )}
        />
      ) : null}
    </div>
  )
}
