"use client"

import {
  BrushIcon,
  ChevronDownIcon,
  ClipboardPasteIcon,
  ImagePlusIcon,
  ShuffleIcon,
  XIcon,
} from "lucide-react"
import { useRef, type ChangeEvent, type ClipboardEvent } from "react"
import { Button } from "@/components/ui/button"
import { Popover, PopoverPopup, PopoverTrigger } from "@/components/ui/popover"
import { Slider } from "@/components/ui/slider"
import { WithTooltip } from "@/components/ui/tooltip"
import { ACCEPTED_IMAGE_TYPES } from "@/lib/host/raw-image"
import { cn } from "@/lib/utils"
import {
  IMG2IMG_DENOISE_MAX,
  IMG2IMG_DENOISE_MIN,
  INPAINT_AREA_LABEL,
  VARY_MODE_LABEL,
  VARY_STRENGTH_STEP,
  formatVaryStrength,
  type InpaintArea,
  type VaryMode,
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
  /**
   * Start from the image on the clipboard (the store reads, saves and checks
   * it): the Paste button, and Ctrl+V while the control or its popover has
   * focus. Omitted: no Paste.
   */
  onPasteImage?: () => void
  /** Start from noise again. */
  onClear: () => void
  /** The start image's pixel size, once it has loaded. */
  onImageSize?: (width: number, height: number) => void
  /** What the start image does: a Vary, or (with a mask or outpaint) an inpaint or outpaint. */
  mode?: VaryMode
  /**
   * Open the mask editor (inpaint and outpaint). Omitted: the Blueprint's arch
   * can't repaint part of an image, so the control offers no editor.
   */
  onEditMask?: () => void
  /** Drop the mask and outpaint, to vary the whole image again. */
  onClearMask?: () => void
  /** How much of the picture an inpaint samples (shown in `inpaint` mode). */
  inpaintArea?: InpaintArea
  /** Pick the inpaint area. Omitted: no choice is shown. */
  onInpaintAreaChange?: (area: InpaintArea) => void
  /** The arch's name, to say why a mask set before is not used. */
  archLabel?: string | null
}

/** The inpaint areas, in the order the control offers them. */
const INPAINT_AREAS: readonly InpaintArea[] = ["mask", "whole"]

/** How the control says what it does, for screen readers. */
const MODE_SAYS: Record<VaryMode, string> = {
  vary: "starts from an image",
  inpaint: "repaints part of an image",
  outpaint: "grows the image’s canvas",
}

/**
 * The prompt bar's Vary control. With no start image it is a button that picks
 * one and a Paste button (an image can also be dropped on the bar, pasted into
 * the prompt, or sent from the gallery). With one, it shows the image and opens
 * the strength slider, the mask editor (inpaint and outpaint, when the
 * Blueprint can), Change, Paste and Remove.
 */
export function StartImageControl({
  src,
  strength,
  disabled = false,
  onStrengthChange,
  onFile,
  onPasteImage,
  onClear,
  onImageSize,
  mode = "vary",
  onEditMask,
  onClearMask,
  inpaintArea = "mask",
  onInpaintAreaChange,
  archLabel = null,
}: StartImageControlProps) {
  const fileRef = useRef<HTMLInputElement>(null)
  const pick = () => fileRef.current?.click()
  const percent = formatVaryStrength(strength)
  // A mask on a Blueprint that can't inpaint is not sent: the whole image varies.
  const shownMode: VaryMode = onEditMask ? mode : "vary"
  const label = VARY_MODE_LABEL[shownMode]

  const onFileChange = (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0]
    e.target.value = ""
    if (file) onFile(file)
  }

  // Ctrl+V while the control (or its popover) has focus takes the clipboard's
  // image, as Paste does.
  const onPasteKey = (e: ClipboardEvent) => {
    if (!onPasteImage || disabled) return
    e.preventDefault()
    onPasteImage()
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
            onPaste={onPasteKey}
            disabled={disabled}
            aria-label="Start from an image"
          >
            <ImagePlusIcon className="size-3.5" />
            <span className="hidden sm:inline">Vary</span>
          </Button>
        </WithTooltip>
        {onPasteImage ? (
          <WithTooltip label="Paste an image to start from (or press Ctrl+V in the prompt)">
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              className="-ms-1.5 rounded-full"
              onClick={onPasteImage}
              onPaste={onPasteKey}
              disabled={disabled}
              aria-label="Paste an image to start from"
            >
              <ClipboardPasteIcon className="size-3.5" />
            </Button>
          </WithTooltip>
        ) : null}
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
              aria-label={`${label}: ${MODE_SAYS[shownMode]}, ${percent} changed`}
            />
          }
          onPaste={onPasteKey}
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
          <span className="tabular-nums">
            {label} · {percent}
          </span>
          <ChevronDownIcon className="size-3.5 opacity-60" />
        </PopoverTrigger>
        <PopoverPopup
          align="start"
          side="top"
          sideOffset={8}
          className="w-[18rem]"
          onPaste={onPasteKey}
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
                <span className="text-2xs font-medium text-muted-foreground">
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
              <p className="text-2xs text-muted-foreground">
                {shownMode === "vary"
                  ? "Low keeps the picture close to this one. High redraws most of it."
                  : "How much of the painted part (and the new border) is redrawn. Outside it the picture is kept."}
              </p>
            </div>
            {shownMode === "inpaint" && onInpaintAreaChange ? (
              <div className="flex flex-col gap-2">
                <span className="text-2xs font-medium text-muted-foreground">
                  Inpaint area
                </span>
                <div
                  role="group"
                  aria-label="Inpaint area"
                  className="grid grid-cols-2 gap-1"
                >
                  {INPAINT_AREAS.map((area) => {
                    const selected = area === inpaintArea
                    return (
                      <button
                        key={area}
                        type="button"
                        aria-pressed={selected}
                        onClick={() => onInpaintAreaChange(area)}
                        className={cn(
                          "rounded-md py-1.5 text-xs transition-colors",
                          selected
                            ? "bg-primary text-primary-foreground"
                            : "bg-muted/45 text-muted-foreground hover:bg-muted/70 hover:text-foreground"
                        )}
                      >
                        {INPAINT_AREA_LABEL[area]}
                      </button>
                    )
                  })}
                </div>
                <p className="text-2xs text-muted-foreground">
                  {inpaintArea === "whole"
                    ? "The model sees the whole picture, so the new part matches its light and style."
                    : "The model works on the mask and the picture around it, for more detail. A big mask uses the whole picture."}
                </p>
              </div>
            ) : null}
            {onEditMask || mode !== "vary" ? (
              <div className="flex flex-col gap-1.5 border-t border-border/60 pt-3">
                {onEditMask ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="secondary"
                    onClick={onEditMask}
                  >
                    <BrushIcon className="size-3.5" />
                    {mode === "vary"
                      ? "Inpaint or outpaint"
                      : "Edit mask and canvas"}
                  </Button>
                ) : (
                  <p className="text-2xs text-muted-foreground">
                    {archLabel ?? "These"} models can&apos;t repaint part of an
                    image, so the whole image is varied.
                  </p>
                )}
                {mode !== "vary" && onClearMask ? (
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    onClick={onClearMask}
                  >
                    <ShuffleIcon className="size-3.5" />
                    Vary the whole image
                  </Button>
                ) : null}
              </div>
            ) : null}
            <div className="flex gap-1.5 border-t border-border/60 pt-3">
              <Button
                type="button"
                size="sm"
                variant="secondary"
                className="flex-1"
                onClick={pick}
              >
                <ImagePlusIcon className="size-3.5" />
                Change
              </Button>
              {onPasteImage ? (
                <Button
                  type="button"
                  size="sm"
                  variant="secondary"
                  className="flex-1"
                  onClick={onPasteImage}
                  disabled={disabled}
                >
                  <ClipboardPasteIcon className="size-3.5" />
                  Paste
                </Button>
              ) : null}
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
