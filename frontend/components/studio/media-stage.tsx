"use client"

import { ImageIcon } from "lucide-react"
import { StageImage } from "@/components/workspace"
import { cn } from "@/lib/utils"

/** Starter prompts the empty stage offers; one click puts it in the prompt box. */
export const EXAMPLE_PROMPTS = [
  "A cozy cabin in a snowy pine forest at dusk, warm light in the windows",
  "Close-up portrait of an old fisherman, soft window light, film photo",
  "A red fox asleep on a mossy rock in morning mist",
  "Flat vector poster of a city skyline at sunset, bold colors",
] as const

/** Center canvas: live generation (with pending crossfade), selected still, or an empty stage with a hint and example prompts. */
export function MediaStage({
  showLiveStage,
  livePreviewSrc,
  pendingPreviewSrc,
  previewSrc,
  stageWidth,
  stageHeight,
  studioLabel,
  dimStill = false,
  canGenerate = false,
  onUseExample,
  onOpenLightbox,
  onPromotePending,
}: {
  showLiveStage: boolean
  livePreviewSrc: string | null
  pendingPreviewSrc: string | null
  previewSrc: string | null
  stageWidth: number
  stageHeight: number
  studioLabel: string
  /**
   * Fade the still: a new image is generating but has no preview frame yet, so
   * the still on stage is the old one.
   */
  dimStill?: boolean
  /** This tab can make images; otherwise the empty stage says it isn't available yet. */
  canGenerate?: boolean
  /** Put an example prompt in the prompt box. */
  onUseExample?: (prompt: string) => void
  onOpenLightbox: () => void
  onPromotePending: (src: string) => void
}) {
  if (showLiveStage) {
    return (
      <div className="[container-type:size] relative flex h-full min-h-0 w-full items-center justify-center">
        {livePreviewSrc ? (
          <StageImage
            src={livePreviewSrc}
            width={stageWidth}
            height={stageHeight}
            onOpen={onOpenLightbox}
          />
        ) : null}
        {pendingPreviewSrc ? (
          <StageImage
            key={pendingPreviewSrc}
            src={pendingPreviewSrc}
            width={stageWidth}
            height={stageHeight}
            overlay
            onLoad={() => onPromotePending(pendingPreviewSrc)}
          />
        ) : null}
      </div>
    )
  }

  if (previewSrc) {
    return (
      <div
        data-dimmed={dimStill || undefined}
        className={cn(
          "[container-type:size] relative flex h-full min-h-0 w-full items-center justify-center transition-opacity duration-300",
          dimStill && "opacity-40"
        )}
      >
        <StageImage
          src={previewSrc}
          width={stageWidth}
          height={stageHeight}
          onOpen={onOpenLightbox}
        />
      </div>
    )
  }

  return (
    <div className="flex max-w-xl flex-col items-center text-center">
      <div className="relative mb-5 flex size-16 items-center justify-center rounded-2xl border border-primary/30 bg-primary/10 shadow-[0_0_48px_-8px] shadow-primary/40">
        <ImageIcon className="size-7 text-primary" />
      </div>
      <h1 className="font-heading text-2xl font-semibold tracking-tight md:text-3xl">
        {studioLabel} Studio
      </h1>
      {canGenerate ? (
        <>
          <p className="mt-2 text-sm text-muted-foreground">
            Describe what you want to see in the box below, then press Generate
            (or Ctrl+Enter). Not sure where to start? Try one of these:
          </p>
          <ul className="mt-5 flex flex-wrap justify-center gap-2">
            {EXAMPLE_PROMPTS.map((example) => (
              <li key={example}>
                <button
                  type="button"
                  className="rounded-full border border-border bg-card/60 px-3 py-1.5 text-left text-xs text-muted-foreground transition-colors hover:border-primary/40 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none"
                  onClick={() => onUseExample?.(example)}
                >
                  {example}
                </button>
              </li>
            ))}
          </ul>
        </>
      ) : (
        <p className="mt-2 text-sm text-muted-foreground">
          {studioLabel} generation isn&apos;t available yet. Image Studio is
          ready to use.
        </p>
      )}
    </div>
  )
}
