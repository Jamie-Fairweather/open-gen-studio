"use client"

import { ImageIcon } from "lucide-react"
import { StageImage } from "@/components/workspace"
import { cn } from "@/lib/utils"

/** Center canvas: live generation (with pending crossfade), selected still, or empty hero. */
export function MediaStage({
  showLiveStage,
  livePreviewSrc,
  pendingPreviewSrc,
  previewSrc,
  stageWidth,
  stageHeight,
  studioLabel,
  dimStill = false,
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
    <div className="flex flex-col items-center text-center">
      <div className="relative mb-6 flex size-20 items-center justify-center rounded-2xl border border-primary/30 bg-primary/10 shadow-[0_0_48px_-8px] shadow-primary/40">
        <ImageIcon className="size-9 text-primary" />
      </div>
      <h1 className="font-heading text-4xl font-semibold tracking-tight uppercase md:text-5xl">
        {studioLabel} Studio
      </h1>
    </div>
  )
}
