"use client"

import { ChevronDownIcon, ImagePlusIcon, XIcon } from "lucide-react"
import { useRef, type ChangeEvent } from "react"
import { Button } from "@/components/ui/button"
import { Popover, PopoverPopup, PopoverTrigger } from "@/components/ui/popover"
import { Slider } from "@/components/ui/slider"
import { WithTooltip } from "@/components/ui/tooltip"
import { ACCEPTED_IMAGE_TYPES } from "@/lib/host/raw-image"
import {
  IMG2IMG_DENOISE_MAX,
  IMG2IMG_DENOISE_MIN,
  VARY_STRENGTH_STEP,
  formatVaryStrength,
} from "@/lib/vary"

type StartImageControlProps = {
  /** The start image as the webview loads it; null starts from noise. */
  src: string | null
  /** How much of the image a Vary redraws (0.05 to 1). */
  strength: number
  disabled?: boolean
  onStrengthChange: (strength: number) => void
  /** A picked image file to start from (the store saves and checks it). */
  onFile: (file: File) => void
  /** Start from noise again. */
  onClear: () => void
  /** The start image's pixel size, once it has loaded. */
  onImageSize?: (width: number, height: number) => void
}

/**
 * The prompt bar's Vary control. With no start image it is a button that picks
 * one (an image can also be dropped on the bar, or sent from the gallery). With
 * one, it shows the image and opens the strength slider, Change and Remove.
 */
export function StartImageControl({
  src,
  strength,
  disabled = false,
  onStrengthChange,
  onFile,
  onClear,
  onImageSize,
}: StartImageControlProps) {
  const fileRef = useRef<HTMLInputElement>(null)
  const pick = () => fileRef.current?.click()
  const percent = formatVaryStrength(strength)

  const onFileChange = (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ""
    if (file) onFile(file)
  }

  const fileInput = (
    <input
      ref={fileRef}
      type="file"
      accept={ACCEPTED_IMAGE_TYPES.join(",")}
      className="sr-only"
      tabIndex={-1}
      aria-label="Image to start from"
      onChange={onFileChange}
      disabled={disabled}
    />
  )

  if (!src) {
    return (
      <>
        {fileInput}
        <WithTooltip label="Start from an image (or drop one on the prompt bar)">
          <Button
            type="button"
            size="sm"
            variant="ghost"
            className="rounded-full"
            onClick={pick}
            disabled={disabled}
            aria-label="Start from an image"
          >
            <ImagePlusIcon className="size-3.5" />
            <span className="hidden sm:inline">Vary</span>
          </Button>
        </WithTooltip>
      </>
    )
  }

  return (
    <>
      {fileInput}
      <Popover>
        <PopoverTrigger
          render={
            <Button
              type="button"
              size="sm"
              variant="secondary"
              className="rounded-full ps-1.5"
              disabled={disabled}
              aria-label={`Vary: starts from an image, ${percent} changed`}
            />
          }
        >
          {/* eslint-disable-next-line @next/next/no-img-element */}
          <img
            src={src}
            alt=""
            className="size-5 rounded-full object-cover"
            onLoad={(e) =>
              onImageSize?.(
                e.currentTarget.naturalWidth,
                e.currentTarget.naturalHeight
              )
            }
          />
          <span className="tabular-nums">Vary · {percent}</span>
          <ChevronDownIcon className="size-3.5 opacity-60" />
        </PopoverTrigger>
        <PopoverPopup
          align="start"
          side="top"
          sideOffset={8}
          className="w-[18rem]"
        >
          <div className="flex flex-col gap-3">
            <div className="overflow-hidden rounded-lg border border-border/60 bg-muted/30">
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img
                src={src}
                alt="Start from this"
                className="mx-auto max-h-40 w-full object-contain"
              />
            </div>
            <div className="flex flex-col gap-2">
              <div className="flex items-center justify-between gap-2">
                <span className="text-[11px] font-medium text-muted-foreground">
                  How much to change
                </span>
                <span className="font-mono text-xs text-foreground tabular-nums">
                  {percent}
                </span>
              </div>
              <Slider
                aria-label="How much to change"
                min={IMG2IMG_DENOISE_MIN}
                max={IMG2IMG_DENOISE_MAX}
                step={VARY_STRENGTH_STEP}
                value={[strength]}
                onValueChange={(value) => {
                  const next = Array.isArray(value) ? value[0] : value
                  if (typeof next === "number") onStrengthChange(next)
                }}
              />
              <p className="text-[11px] text-muted-foreground">
                Low keeps the picture close to this one. High redraws most of
                it.
              </p>
            </div>
            <div className="flex gap-1.5 border-t border-border/60 pt-3">
              <Button
                type="button"
                size="sm"
                variant="secondary"
                className="flex-1"
                onClick={pick}
              >
                <ImagePlusIcon className="size-3.5" />
                Change image
              </Button>
              <Button
                type="button"
                size="sm"
                variant="ghost"
                className="flex-1"
                onClick={onClear}
              >
                <XIcon className="size-3.5" />
                Remove
              </Button>
            </div>
          </div>
        </PopoverPopup>
      </Popover>
    </>
  )
}
