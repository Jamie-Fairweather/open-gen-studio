"use client"

import { useState } from "react"
import {
  ClipboardCopyIcon,
  CopyIcon,
  RotateCcwIcon,
  ScrollTextIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
} from "lucide-react"
import { Button } from "@/components/ui/button"
import { ScrollArea } from "@/components/ui/scroll-area"
import { WithTooltip } from "@/components/ui/tooltip"
import { useStudioStore } from "@/components/studio/store"
import {
  KindGlyph,
  kindLabel,
  statusTone,
} from "@/components/jobs/queue-labels"
import { explainError } from "@/lib/explain-error"
import {
  gallerySrc,
  isTauri,
  parseGalleryRecipe,
  retryJob,
  type JobHistoryItem,
} from "@/lib/host"
import { copyDiagnostics, notifyHostError, openLogs } from "@/lib/host-error"
import { notifyError, notifySuccess } from "@/lib/notify"
import { cn } from "@/lib/utils"

function copyText(text: string) {
  void navigator.clipboard.writeText(text).then(
    () => notifySuccess("Copied"),
    () => notifyError("Could not copy")
  )
}

function PromptBlock({
  label,
  text,
  showCopy = true,
}: {
  label: string
  text: string
  showCopy?: boolean
}) {
  return (
    <div className="min-h-0">
      <div className="mb-1.5 flex items-center justify-between gap-2">
        <p className="font-mono text-[10px] tracking-wide text-muted-foreground uppercase">
          {label}
        </p>
        {showCopy ? (
          <WithTooltip label={`Copy ${label.toLowerCase()}`}>
            <Button
              type="button"
              size="icon-xs"
              variant="ghost"
              className="size-7"
              aria-label={`Copy ${label.toLowerCase()}`}
              onClick={() => copyText(text)}
            >
              <CopyIcon className="size-3.5" />
            </Button>
          </WithTooltip>
        ) : null}
      </div>
      <div className="h-40 overflow-hidden rounded-lg border border-border/40 bg-white/[0.03]">
        <ScrollArea className="h-full w-full" scrollFade>
          <p className="px-3 py-2.5 text-sm leading-relaxed whitespace-pre-wrap text-foreground/90">
            {text}
          </p>
        </ScrollArea>
      </div>
    </div>
  )
}

/**
 * A job's error in plain words with Open logs / Copy diagnostics. A failed job shows the
 * explained message and next step; a completed job with an error is a batch where only some
 * images were saved, and its note is already written for people, so it is shown as is.
 */
function JobErrorBlock({
  item,
  error,
}: {
  item: JobHistoryItem
  error: string
}) {
  const partial = item.status === "completed"
  const cancelled = item.status === "cancelled"
  const explained = explainError(error, `${kindLabel(item.kind)} failed`)
  if (cancelled) {
    return <p className="text-xs text-muted-foreground select-text">{error}</p>
  }
  return (
    <div className="space-y-1.5">
      {partial ? (
        <p className="text-xs text-warning-foreground select-text">{error}</p>
      ) : (
        <div className="text-xs select-text">
          <p className="font-medium text-destructive">{explained.title}</p>
          <p className="mt-0.5 text-foreground/90">{explained.message}</p>
          <p className="mt-0.5 text-muted-foreground">{explained.action}</p>
        </div>
      )}
      <div className="flex flex-wrap gap-1.5">
        {isTauri() ? (
          <Button
            type="button"
            size="xs"
            variant="outline"
            onClick={() => void openLogs()}
          >
            <ScrollTextIcon className="size-3.5" />
            Open logs
          </Button>
        ) : null}
        <Button
          type="button"
          size="xs"
          variant="outline"
          onClick={() => void copyDiagnostics(explained)}
        >
          <ClipboardCopyIcon className="size-3.5" />
          Copy diagnostics
        </Button>
      </div>
    </div>
  )
}

/**
 * Compact history list row: thumb, status, and Shift-click delete. Selecting and removing
 * are two sibling buttons (never one inside the other), so both are reachable with Tab and
 * work with Enter or Space. Delete on the row removes it too (Shift+Delete keeps images).
 */
export function HistoryRow({
  item,
  selected,
  onSelect,
  onDelete,
}: {
  item: JobHistoryItem
  selected: boolean
  onSelect: () => void
  onDelete: (shiftKey: boolean) => void
}) {
  const thumb = item.galleryItems[0]
  const { metaLine } = item.summary

  return (
    <li
      className={cn(
        "group flex items-center gap-1 rounded-lg pe-1 transition-colors [contain-intrinsic-size:auto_52px] [content-visibility:auto]",
        "hover:bg-white/[0.04]",
        selected && "bg-white/[0.06] ring-1 ring-border/80"
      )}
    >
      <button
        type="button"
        aria-current={selected ? "true" : undefined}
        onClick={onSelect}
        onKeyDown={(e) => {
          if (e.key === "Delete") {
            e.preventDefault()
            onDelete(e.shiftKey)
          }
        }}
        className="flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 rounded-lg px-2 py-1.5 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      >
        {thumb ? (
          // eslint-disable-next-line @next/next/no-img-element
          <img
            src={gallerySrc(thumb.thumbnailPath ?? thumb.path)}
            alt=""
            className="size-9 shrink-0 rounded-md object-cover"
          />
        ) : (
          <span className="flex size-9 shrink-0 items-center justify-center rounded-md bg-white/[0.04]">
            <KindGlyph kind={item.kind} />
          </span>
        )}
        {/* Spans, not divs or paragraphs: a button may only hold phrasing content. */}
        <span className="block min-w-0 flex-1">
          <span className="flex min-w-0 items-baseline gap-2">
            <span className="truncate text-sm font-medium tracking-tight">
              {item.label}
            </span>
            <span
              className={cn(
                "shrink-0 text-[11px] capitalize",
                statusTone(item.status)
              )}
            >
              {item.status}
            </span>
          </span>
          <span className="mt-0.5 block truncate text-[11px] text-muted-foreground">
            {kindLabel(item.kind)}
            {metaLine ? ` · ${metaLine}` : ""}
          </span>
        </span>
      </button>
      <WithTooltip label="Remove (Shift+click keeps images)">
        <Button
          type="button"
          size="icon-xs"
          variant="ghost"
          className="size-7 shrink-0 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100"
          aria-label={`Remove ${item.label} from history`}
          onClick={(e) => onDelete(e.shiftKey)}
        >
          <Trash2Icon className="size-3.5" />
        </Button>
      </WithTooltip>
    </li>
  )
}

/**
 * Queues a failed or cancelled generate again with the params it stored (same prompt and
 * seed). Disabled while the request is out, so one click queues one job.
 */
function RetryButton({ jobId }: { jobId: string }) {
  const [busy, setBusy] = useState(false)
  const retry = () => {
    setBusy(true)
    retryJob(jobId)
      .then(() => notifySuccess("Queued again"))
      .catch((e: unknown) => notifyHostError(e, "Couldn't retry the job"))
      .finally(() => setBusy(false))
  }
  return (
    <Button
      type="button"
      size="sm"
      variant="outline"
      className="h-8 gap-1.5"
      disabled={busy}
      onClick={retry}
    >
      <RotateCcwIcon className="size-3.5" />
      Retry
    </Button>
  )
}

/** Selected history item: preview, copy/reuse/retry, and prompt or enhance I/O. */
export function HistoryDetail({ item }: { item: JobHistoryItem }) {
  const thumb = item.galleryItems[0]
  const {
    prompt,
    inputPrompt,
    outputPrompt,
    inputImagePath,
    isEnhance,
    sizeLabel,
    seedLabel,
    canRetry,
  } = item.summary
  const handleReuseGallerySettings = useStudioStore(
    (s) => s.handleReuseGallerySettings
  )
  const setQueueExpandOpen = useStudioStore((s) => s.setQueueExpandOpen)
  const recipe = thumb ? parseGalleryRecipe(thumb) : null
  const canReuseSettings = recipe != null
  // Without an image, the prompt block below has its own Copy button instead.
  const canCopyPrompt = thumb != null && Boolean(prompt?.trim())
  const previewSrc = thumb
    ? gallerySrc(thumb.path)
    : inputImagePath
      ? gallerySrc(inputImagePath)
      : null

  return (
    <div className="flex h-full min-h-0 flex-col gap-4 pe-3">
      {!isEnhance && previewSrc ? (
        <div className="overflow-hidden rounded-xl border border-border/50 bg-black/40">
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img
            src={previewSrc}
            alt=""
            className="mx-auto max-h-[42vh] w-full object-contain"
          />
        </div>
      ) : null}

      <div className="min-w-0 space-y-3">
        <div>
          <p className="text-sm font-medium tracking-tight">{item.label}</p>
          <p className="mt-1 text-xs text-muted-foreground">
            <span className={cn("capitalize", statusTone(item.status))}>
              {item.status}
            </span>
            <span className="text-muted-foreground/80"> · </span>
            {kindLabel(item.kind)}
            {sizeLabel ? (
              <>
                <span className="text-muted-foreground/80"> · </span>
                <span className="font-mono">{sizeLabel}</span>
              </>
            ) : null}
            {seedLabel ? (
              <>
                <span className="text-muted-foreground/80"> · </span>
                <span className="font-mono select-text">seed {seedLabel}</span>
              </>
            ) : null}
          </p>
        </div>

        {item.error ? <JobErrorBlock item={item} error={item.error} /> : null}

        {canRetry || canCopyPrompt || canReuseSettings ? (
          <div className="flex flex-wrap gap-1.5">
            {canRetry ? <RetryButton jobId={item.jobId} /> : null}
            {canCopyPrompt ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-8 gap-1.5"
                onClick={() => copyText(prompt!)}
              >
                <CopyIcon className="size-3.5" />
                Copy prompt
              </Button>
            ) : null}
            {thumb && canReuseSettings ? (
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-8 gap-1.5"
                onClick={() => {
                  handleReuseGallerySettings(thumb)
                  setQueueExpandOpen(false)
                }}
              >
                <SlidersHorizontalIcon className="size-3.5" />
                Reuse all settings
              </Button>
            ) : null}
          </div>
        ) : null}

        {isEnhance ? (
          <div className="space-y-3">
            {inputPrompt ? (
              <PromptBlock label="Input" text={inputPrompt} />
            ) : null}
            {outputPrompt ? (
              <PromptBlock label="Output" text={outputPrompt} />
            ) : (
              <p className="text-xs text-muted-foreground">
                No enhanced prompt stored.
              </p>
            )}
          </div>
        ) : prompt ? (
          <PromptBlock label="Prompt" text={prompt} showCopy={!thumb} />
        ) : (
          <p className="text-xs text-muted-foreground">No prompt stored.</p>
        )}
      </div>
    </div>
  )
}
