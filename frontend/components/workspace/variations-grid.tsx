"use client"

import type { BatchSlot } from "@/components/studio/selectors"
import { Spinner } from "@/components/ui/spinner"
import { stageFrameStyle } from "@/components/workspace/stage-image"
import { parseGalleryRecipe, type GalleryItem } from "@/lib/host"
import { cn } from "@/lib/utils"

/** Columns for a batch of `count` images: as square a grid as fits, no lone row of one. */
export function variationsGridColumns(count: number): number {
  if (count <= 2) return Math.max(count, 1)
  if (count === 3) return 3
  if (count === 4) return 2
  if (count <= 6) return 3
  return 4
}

/** What a slot without a saved image says. */
const SLOT_LABEL: Record<Exclude<BatchSlot, GalleryItem>, string> = {
  live: "Generating…",
  paused: "Paused",
  queued: "Waiting",
  empty: "No image",
}

/** The seed a saved image was made with, for its tile label. */
function seedOf(item: GalleryItem): string | null {
  const seed = parseGalleryRecipe(item)?.values.seed
  return typeof seed === "number" || typeof seed === "string"
    ? String(seed)
    : null
}

/**
 * Every image of one batch side by side on the stage, in batch order. Saved images
 * and the one being generated can be picked to show alone; the rest say where their
 * job is.
 */
export function VariationsGrid({
  slots,
  selectedId,
  livePreviewSrc,
  srcFor,
  tileWidth,
  tileHeight,
  onSelectImage,
  onSelectLive,
}: {
  slots: BatchSlot[]
  /** The gallery image picked last; its tile is marked. */
  selectedId: string | null
  /** Latest preview frame of the image being generated. */
  livePreviewSrc: string | null
  /** The URL a saved image loads from (`galleryImageSrc`: its path, versioned by its id). */
  srcFor: (item: GalleryItem) => string
  /** Size of one image, so tiles keep its shape. */
  tileWidth: number
  tileHeight: number
  onSelectImage: (id: string) => void
  onSelectLive: () => void
}) {
  const count = slots.length
  const columns = variationsGridColumns(count)
  const rows = Math.ceil(count / columns)

  return (
    <div className="[container-type:size] relative flex h-full min-h-0 w-full items-center justify-center">
      <div
        role="group"
        aria-label={`Variations, ${count} images`}
        className="grid gap-2"
        style={{
          ...stageFrameStyle(tileWidth * columns, tileHeight * rows),
          gridTemplateColumns: `repeat(${columns}, minmax(0, 1fr))`,
          gridTemplateRows: `repeat(${rows}, minmax(0, 1fr))`,
        }}
      >
        {slots.map((slot, index) => {
          const position = `Variation ${index + 1} of ${count}`
          if (typeof slot !== "string") {
            const seed = seedOf(slot)
            const selected = slot.id === selectedId
            return (
              <button
                key={slot.id}
                type="button"
                aria-pressed={selected}
                aria-label={seed ? `${position}, seed ${seed}` : position}
                onClick={() => onSelectImage(slot.id)}
                className={cn(
                  "group relative min-h-0 overflow-hidden rounded-2xl bg-muted/30 transition-[filter,box-shadow] duration-200 outline-none hover:brightness-105 focus-visible:ring-[3px] focus-visible:ring-ring/40",
                  selected && "ring-2 ring-primary"
                )}
              >
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={srcFor(slot)}
                  alt=""
                  className="absolute inset-0 size-full object-cover"
                />
                {seed ? (
                  <span className="absolute bottom-2 left-2 rounded-md bg-background/75 px-1.5 py-0.5 font-mono text-3xs text-foreground tabular-nums backdrop-blur-sm">
                    {seed}
                  </span>
                ) : null}
              </button>
            )
          }
          const label = SLOT_LABEL[slot]
          const body = (
            <>
              {slot === "live" && livePreviewSrc ? (
                // eslint-disable-next-line @next/next/no-img-element
                <img
                  src={livePreviewSrc}
                  alt=""
                  className="absolute inset-0 size-full object-cover"
                />
              ) : null}
              <span className="relative flex items-center gap-1.5 rounded-md bg-background/75 px-2 py-1 text-2xs text-muted-foreground backdrop-blur-sm">
                {slot === "live" ? <Spinner className="size-3" /> : null}
                {label}
              </span>
            </>
          )
          const frame =
            "relative flex min-h-0 items-center justify-center overflow-hidden rounded-2xl border border-dashed border-border/70 bg-muted/20"
          return slot === "live" ? (
            <button
              key={`slot-${index}`}
              type="button"
              aria-label={`${position}, generating`}
              onClick={onSelectLive}
              className={cn(
                frame,
                "border-solid outline-none focus-visible:ring-[3px] focus-visible:ring-ring/40"
              )}
            >
              {body}
            </button>
          ) : (
            <div
              key={`slot-${index}`}
              role="img"
              aria-label={`${position}, ${label.toLowerCase()}`}
              className={frame}
            >
              {body}
            </div>
          )
        })}
      </div>
    </div>
  )
}
