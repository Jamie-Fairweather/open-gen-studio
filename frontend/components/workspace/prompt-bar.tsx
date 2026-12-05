"use client"

import {
  ChevronDownIcon,
  CopyIcon,
  ImageIcon,
  LayersIcon,
  LayoutTemplateIcon,
  LibraryIcon,
  PaletteIcon,
  RatioIcon,
  SparklesIcon,
  WandSparklesIcon,
} from "lucide-react"
import type {
  ClipboardEvent,
  CSSProperties,
  DragEvent,
  KeyboardEvent,
} from "react"
import { useEffect, useId, useState } from "react"
import { useShallow } from "zustand/react/shallow"
import {
  selectActiveArch,
  selectActiveDetail,
  selectCanEdit,
  selectCanLayout,
  selectCanGenerate,
  selectEditing,
  selectGenerateLane,
  selectHasNegativePrompt,
  selectHasSizeControls,
  selectSelected,
  selectSizeLabel,
  selectStudioLabel,
} from "@/components/studio/selectors"
import { useStudioSelector, useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { Popover, PopoverPopup, PopoverTrigger } from "@/components/ui/popover"
import { Slider } from "@/components/ui/slider"
import { WithTooltip } from "@/components/ui/tooltip"
import {
  ASPECT_RATIOS,
  SIDE_LENGTH_MAX,
  SIDE_LENGTH_MIN,
  SIDE_LENGTH_PRESETS,
  SIDE_LENGTH_STEP,
  type AspectRatio,
} from "@/lib/image-size"
import { GENERATE_BATCH_MAX, type GenerateLaneView } from "@/lib/generate-lane"
import { gallerySrc, type PromptEntry } from "@/lib/host"
import { hasStyle, PROMPT_STYLES, toggleStyle } from "@/lib/prompt-styles"
import { cn } from "@/lib/utils"
import {
  IMG2IMG_DENOISE_DEFAULT,
  asInpaintArea,
  varyMode as startImageMode,
  type InpaintArea,
  type VaryMode,
} from "@/lib/vary"
import { inpaintSupported } from "@/lib/inpaint"
import { archLabel as archDisplayName } from "@/lib/arch"
import { formatLayoutCount, labelledLayoutBoxes } from "@/lib/layout"
import { PromptLibrary } from "./prompt-library"
import { StartImageControl } from "./start-image-control"

/** Batch counts the picker offers: 1 to the host's limit. */
const BATCH_COUNTS = Array.from({ length: GENERATE_BATCH_MAX }, (_, i) => i + 1)

/** Mini frame for aspect picker tiles (max edge ~14px). */
function aspectFrameStyle(aspect: AspectRatio): CSSProperties {
  const max = 14
  const scale = max / Math.max(aspect.w, aspect.h)
  return {
    width: Math.max(5, Math.round(aspect.w * scale)),
    height: Math.max(5, Math.round(aspect.h * scale)),
  }
}

type PromptBarProps = {
  prompt: string
  onPromptChange: (value: string) => void
  showNegative: boolean
  negativePrompt: string
  onNegativeChange: (value: string) => void
  canGenerate: boolean
  studioLabel: string
  /** The generate lane read from the GPU queue (see `selectGenerateLane`). */
  lane: GenerateLaneView
  blueprintName: string | null
  onOpenBlueprintPicker: () => void
  hasSizeControls: boolean
  aspectId: string
  sideLength: number
  sizeLabel: string
  onApplySize: (aspectId: string, sideLength: number) => void
  /** Images one Generate queues, each with its own seed. */
  batchCount?: number
  /** Omitted: no batch picker, and Generate queues one image. */
  onBatchCountChange?: (count: number) => void
  onGenerate: () => void | Promise<void>
  /** Cancel the generate holding the lane; Escape in a prompt field calls it. */
  onCancelGenerate?: () => void | Promise<void>
  /** Bumps when a job lands — drives the expose flash. */
  queuePulseToken: number
  /** Empty prompt → Image to Prompt; non-empty → Prompt Enhancer. */
  onOpenImageToPrompt?: () => void
  onOpenPromptEnhancer?: () => void
  /** Put a prompt from the library in the bar. Omitted: no Prompts button. */
  onUsePrompt?: (entry: PromptEntry) => void
  /**
   * Start from a picked or dropped image file (Vary). Omitted: no Vary control,
   * and the bar takes no dropped images.
   */
  onStartImageFile?: (file: File) => void
  /**
   * Start from the image on the clipboard: the Vary control's Paste, Ctrl+V on
   * it, and Ctrl+V in the prompt box when the clipboard holds an image and no
   * text. Only offered alongside `onStartImageFile`.
   */
  onPasteStartImage?: () => void
  /** The start image as the webview loads it; null starts from noise. */
  startImageSrc?: string | null
  /** How much of the start image a Vary redraws. */
  varyStrength?: number
  onVaryStrengthChange?: (strength: number) => void
  onClearStartImage?: () => void
  /** The start image's pixel size, once it has loaded. */
  onStartImageSize?: (width: number, height: number) => void
  /** What the start image does: a Vary, an inpaint or an outpaint. */
  varyMode?: VaryMode
  /** Open the mask editor. Omitted: the Blueprint can't inpaint. */
  onEditStartImageMask?: () => void
  /** Drop the start image's mask and outpaint. */
  onClearStartImageMask?: () => void
  /** How much of the picture an inpaint samples. */
  inpaintArea?: InpaintArea
  /** Pick the inpaint area. Omitted: no choice is shown. */
  onInpaintAreaChange?: (area: InpaintArea) => void
  /** The Blueprint's arch name, for saying it can't inpaint. */
  archLabel?: string | null
  /**
   * Edit mode: the start image is changed as the prompt says. Only set on a
   * Blueprint that can edit.
   */
  editing?: boolean
  /** Switch between Vary and Edit. Omitted: the Blueprint can't edit. */
  onEditingChange?: (editing: boolean) => void
  /** Labelled layout boxes the next Generate places things in. */
  layoutBoxCount?: number
  /** Open the layout editor. Omitted: the Blueprint reads no layout, so no Layout button. */
  onOpenLayout?: () => void
}

/** True when a drag carries files (not text or a link). */
function dragHasFiles(e: DragEvent): boolean {
  return Array.from(e.dataTransfer?.types ?? []).includes("Files")
}

/**
 * True when a paste carries an image (a copied picture or file) and no text,
 * so Ctrl+V in the prompt box starts from it instead of typing nothing.
 */
function pasteHasImageOnly(e: ClipboardEvent): boolean {
  const data = e.clipboardData
  if (!data || data.getData("text/plain")) return false
  return Array.from(data.types ?? []).includes("Files")
}

/** Presentational generate bar. Does not subscribe to the store — pair with StudioPromptBar. */
export function PromptBar({
  prompt,
  onPromptChange,
  showNegative,
  negativePrompt,
  onNegativeChange,
  canGenerate,
  studioLabel,
  lane,
  blueprintName,
  onOpenBlueprintPicker,
  hasSizeControls,
  aspectId,
  sideLength,
  sizeLabel,
  onApplySize,
  batchCount = 1,
  onBatchCountChange,
  onGenerate,
  onCancelGenerate,
  queuePulseToken,
  onOpenImageToPrompt,
  onOpenPromptEnhancer,
  onUsePrompt,
  onStartImageFile,
  onPasteStartImage,
  startImageSrc = null,
  varyStrength = IMG2IMG_DENOISE_DEFAULT,
  onVaryStrengthChange,
  onClearStartImage,
  onStartImageSize,
  varyMode = "vary",
  onEditStartImageMask,
  onClearStartImageMask,
  inpaintArea = "mask",
  onInpaintAreaChange,
  archLabel = null,
  editing = false,
  onEditingChange,
  layoutBoxCount = 0,
  onOpenLayout,
}: PromptBarProps) {
  const promptEmpty = !prompt.trim()
  // Any generate on the lane (running, paused or waiting): a new one queues behind it.
  const generating = lane.state !== "idle"
  const running = lane.state === "running"
  // Escape cancels only the generate holding the lane, never ones still waiting.
  const cancellable =
    Boolean(onCancelGenerate) && (running || lane.state === "paused")
  const hintId = useId()
  const percent =
    running && lane.step != null && lane.max != null
      ? Math.min(100, (lane.step / Math.max(lane.max, 1)) * 100)
      : 0
  const aspectMeta =
    ASPECT_RATIOS.find((a) => a.id === aspectId) ?? ASPECT_RATIOS[0]
  const [pulseEpoch, setPulseEpoch] = useState(0)
  const [expose, setExpose] = useState(false)
  const [pending, setPending] = useState(false)
  const [liveMessage, setLiveMessage] = useState("")
  const [libraryOpen, setLibraryOpen] = useState(false)
  const [dropping, setDropping] = useState(false)
  const takesDrop = Boolean(onStartImageFile) && canGenerate

  function onDragOver(e: DragEvent<HTMLDivElement>) {
    if (!takesDrop || !dragHasFiles(e)) return
    e.preventDefault()
    e.dataTransfer.dropEffect = "copy"
    if (!dropping) setDropping(true)
  }

  function onDragLeave(e: DragEvent<HTMLDivElement>) {
    // Moving onto a child of the bar is not leaving it.
    if (!e.currentTarget.contains(e.relatedTarget as Node | null)) {
      setDropping(false)
    }
  }

  function onDrop(e: DragEvent<HTMLDivElement>) {
    if (!takesDrop || !dragHasFiles(e)) return
    e.preventDefault()
    setDropping(false)
    const file = e.dataTransfer.files?.[0]
    if (file) onStartImageFile?.(file)
  }

  // Like a drop on the bar: an image pasted into the prompt (with no text to
  // type) becomes the start image. The host reads the clipboard itself, so a
  // file copied in the file manager works too.
  const pastePromptImage =
    takesDrop && onPasteStartImage ? onPasteStartImage : null
  function onPromptPaste(e: ClipboardEvent<HTMLTextAreaElement>) {
    if (!pastePromptImage || !pasteHasImageOnly(e)) return
    e.preventDefault()
    pastePromptImage()
  }

  if (queuePulseToken !== pulseEpoch) {
    setPulseEpoch(queuePulseToken)
    if (queuePulseToken > 0) {
      setExpose(true)
      setLiveMessage(
        batchCount > 1
          ? `${batchCount} images added to the queue`
          : "Image added to the queue"
      )
    }
  }

  useEffect(() => {
    if (queuePulseToken <= 0) return
    const clearFlash = window.setTimeout(() => setExpose(false), 450)
    const clearLive = window.setTimeout(() => setLiveMessage(""), 1200)
    return () => {
      window.clearTimeout(clearFlash)
      window.clearTimeout(clearLive)
    }
  }, [queuePulseToken])

  // The button and Ctrl+Enter share this, so a held key can't submit twice.
  function generate() {
    if (!canGenerate || pending) return
    setPending(true)
    // Generate reports its own failures; this only re-enables the button.
    Promise.resolve(onGenerate()).then(
      () => setPending(false),
      () => setPending(false)
    )
  }

  function onKeyDown(e: KeyboardEvent<HTMLDivElement>) {
    if (e.defaultPrevented || e.nativeEvent.isComposing) return
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault()
      generate()
      return
    }
    // Only from the prompt fields: Escape in the size popover closes it.
    if (
      e.key === "Escape" &&
      cancellable &&
      e.target instanceof HTMLTextAreaElement
    ) {
      e.preventDefault()
      // Cancel reports its own failure.
      Promise.resolve(onCancelGenerate?.()).catch(() => {})
    }
  }

  return (
    <div className="pointer-events-none relative z-40 shrink-0 px-4 pt-1 pb-5 md:px-8">
      <div aria-live="polite" className="sr-only">
        {liveMessage}
      </div>
      <p id={hintId} className="sr-only">
        {cancellable
          ? "Ctrl+Enter generates. Escape cancels the image being made."
          : "Ctrl+Enter generates."}
      </p>
      {/* eslint-disable-next-line jsx-a11y/no-static-element-interactions -- catches Ctrl+Enter / Escape bubbling up from the prompt fields, and image files dropped to start from */}
      <div
        className={cn(
          "pointer-events-auto relative mx-auto max-w-3xl overflow-hidden rounded-3xl border border-border bg-card shadow-2xl ring-ring/24 backdrop-blur-xl transition-shadow has-[textarea:focus-visible]:border-ring has-[textarea:focus-visible]:ring-[3px]",
          dropping && "border-dashed border-primary/70 ring-[3px]"
        )}
        onKeyDown={onKeyDown}
        onDragEnter={onDragOver}
        onDragOver={onDragOver}
        onDragLeave={onDragLeave}
        onDrop={onDrop}
      >
        {dropping ? (
          <div
            role="status"
            className="pointer-events-none absolute inset-0 z-10 flex items-center justify-center bg-background/70 px-4 text-center text-sm font-medium"
          >
            Drop to start from this image
          </div>
        ) : null}
        <div className="bg-background/50 px-4 pt-3.5 pb-3 md:px-5">
          <textarea
            aria-label="Prompt"
            aria-describedby={hintId}
            aria-keyshortcuts={
              cancellable ? "Control+Enter Escape" : "Control+Enter"
            }
            value={prompt}
            onChange={(e) => onPromptChange(e.target.value)}
            onPaste={onPromptPaste}
            placeholder={
              !canGenerate
                ? `${studioLabel} generation is not available yet.`
                : editing && startImageSrc
                  ? "Say what to change, like “make the sky purple”."
                  : "Describe the image you want to create."
            }
            disabled={!canGenerate}
            rows={1}
            className={cn(
              "field-sizing-content max-h-40 min-h-11 w-full resize-none overflow-y-auto bg-transparent text-base leading-relaxed text-foreground outline-none placeholder:text-muted-foreground/80 disabled:opacity-60",
              "[scrollbar-width:thin] [scrollbar-color:color-mix(in_oklab,var(--foreground)_20%,transparent)_transparent]",
              "[&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar]:bg-transparent",
              "[&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-foreground/20",
              "[&::-webkit-scrollbar-track]:bg-transparent"
            )}
          />
          {showNegative ? (
            <textarea
              aria-label="Negative prompt"
              aria-describedby={hintId}
              aria-keyshortcuts={
                cancellable ? "Control+Enter Escape" : "Control+Enter"
              }
              value={negativePrompt}
              onChange={(e) => onNegativeChange(e.target.value)}
              placeholder="Negative prompt - what to avoid"
              disabled={!canGenerate}
              rows={2}
              className={cn(
                "mt-2 min-h-10 w-full resize-none overflow-y-auto border-t border-border bg-transparent pt-2 text-sm leading-relaxed text-foreground outline-none placeholder:text-muted-foreground/80 disabled:opacity-60",
                "[scrollbar-width:thin] [scrollbar-color:color-mix(in_oklab,var(--foreground)_20%,transparent)_transparent]",
                "[&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar]:bg-transparent",
                "[&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-foreground/20",
                "[&::-webkit-scrollbar-track]:bg-transparent"
              )}
            />
          ) : null}
        </div>
        {/* A 1px divider at rest; it thickens while a generate runs and fills by
            sampler step. Paused or waiting jobs show no frozen fill. It is only
            a progressbar while a generate is on the lane; at rest it is decor. */}
        <div
          className={cn(
            "relative w-full bg-foreground/8 transition-[height] duration-300 ease-out",
            running ? "h-1" : "h-px"
          )}
          {...(generating
            ? {
                role: "progressbar",
                "aria-valuemin": 0,
                "aria-valuemax": (running && lane.max) || 100,
                "aria-valuenow": running ? (lane.step ?? 0) : undefined,
                "aria-valuetext": lane.message ?? undefined,
                "aria-label": "Generation progress",
              }
            : { "aria-hidden": true })}
        >
          {running ? (
            <div
              className="absolute inset-y-0 left-0 bg-primary transition-[width] duration-300 ease-out"
              style={{ width: `${percent}%` }}
            />
          ) : null}
        </div>
        <div className="flex flex-wrap items-center gap-2 px-3 py-3 md:px-4">
          <Button
            type="button"
            size="sm"
            variant="secondary"
            className="rounded-full"
            onClick={onOpenBlueprintPicker}
            disabled={!canGenerate}
          >
            <LayersIcon className="size-3.5 text-primary" />
            <span className="max-w-[10rem] truncate">
              {blueprintName ?? "Choose blueprint"}
            </span>
            <ChevronDownIcon className="size-3.5 opacity-60" />
          </Button>

          {hasSizeControls ? (
            <Popover>
              <PopoverTrigger
                render={
                  <Button
                    type="button"
                    size="sm"
                    variant="secondary"
                    className="rounded-full"
                  />
                }
              >
                <RatioIcon className="size-3.5" />
                <span className="tabular-nums">
                  {aspectMeta.label}
                  <span className="text-muted-foreground"> · {sizeLabel}</span>
                </span>
                <ChevronDownIcon className="size-3.5 opacity-60" />
              </PopoverTrigger>
              <PopoverPopup
                align="start"
                side="top"
                sideOffset={8}
                className="w-[20.5rem]"
              >
                <div className="flex flex-col gap-4">
                  <div className="flex items-end justify-between gap-3">
                    <div className="min-w-0">
                      <p className="font-mono text-xl leading-none font-medium tracking-tight tabular-nums">
                        {sizeLabel}
                      </p>
                      <p className="mt-1.5 text-2xs text-muted-foreground">
                        {aspectMeta.name}
                      </p>
                    </div>
                    <div
                      className="mb-0.5 flex size-10 shrink-0 items-center justify-center rounded-md border border-border/80 bg-muted/40"
                      aria-hidden
                    >
                      <span
                        className="rounded-[2px] border border-primary bg-primary/15"
                        style={aspectFrameStyle(aspectMeta)}
                      />
                    </div>
                  </div>

                  <div className="grid grid-cols-4 gap-1.5">
                    {ASPECT_RATIOS.map((aspect) => {
                      const selected = aspect.id === aspectId
                      return (
                        <WithTooltip key={aspect.id} label={aspect.name}>
                          <button
                            type="button"
                            aria-pressed={selected}
                            onClick={() => onApplySize(aspect.id, sideLength)}
                            className={cn(
                              "flex flex-col items-center gap-1.5 rounded-lg border px-1 py-2 transition-colors",
                              selected
                                ? "border-primary/50 bg-primary/10 text-foreground"
                                : "border-transparent bg-muted/35 text-muted-foreground hover:bg-muted/55 hover:text-foreground"
                            )}
                          >
                            <span className="flex h-4 items-center justify-center">
                              <span
                                className={cn(
                                  "rounded-[1.5px] border",
                                  selected
                                    ? "border-primary bg-primary/20"
                                    : "border-current/50 bg-transparent"
                                )}
                                style={aspectFrameStyle(aspect)}
                              />
                            </span>
                            <span className="text-3xs font-medium tracking-tight">
                              {aspect.label}
                            </span>
                          </button>
                        </WithTooltip>
                      )
                    })}
                  </div>

                  <div className="flex flex-col gap-2.5 border-t border-border/60 pt-3">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-2xs font-medium text-muted-foreground">
                        Size
                      </span>
                      <span className="font-mono text-xs text-foreground tabular-nums">
                        {sideLength}
                      </span>
                    </div>
                    <div className="flex flex-wrap gap-1">
                      {SIDE_LENGTH_PRESETS.map((preset) => {
                        const selected = sideLength === preset
                        return (
                          <button
                            key={preset}
                            type="button"
                            aria-pressed={selected}
                            onClick={() => onApplySize(aspectId, preset)}
                            className={cn(
                              "rounded-md px-2 py-1 font-mono text-2xs tabular-nums transition-colors",
                              selected
                                ? "bg-primary text-primary-foreground"
                                : "bg-muted/45 text-muted-foreground hover:bg-muted/70 hover:text-foreground"
                            )}
                          >
                            {preset}
                          </button>
                        )
                      })}
                    </div>
                    <Slider
                      aria-label="Size"
                      min={SIDE_LENGTH_MIN}
                      max={SIDE_LENGTH_MAX}
                      step={SIDE_LENGTH_STEP}
                      value={[sideLength]}
                      onValueChange={(value) => {
                        const next = Array.isArray(value) ? value[0] : value
                        if (typeof next === "number") {
                          onApplySize(aspectId, next)
                        }
                      }}
                    />
                  </div>
                </div>
              </PopoverPopup>
            </Popover>
          ) : null}

          {onBatchCountChange ? (
            <Popover>
              <PopoverTrigger
                render={
                  <Button
                    type="button"
                    size="sm"
                    variant="secondary"
                    className="rounded-full"
                    disabled={!canGenerate}
                    aria-label={`Images per Generate: ${batchCount}`}
                  />
                }
              >
                <CopyIcon className="size-3.5" />
                <span className="tabular-nums">×{batchCount}</span>
                <ChevronDownIcon className="size-3.5 opacity-60" />
              </PopoverTrigger>
              <PopoverPopup
                align="start"
                side="top"
                sideOffset={8}
                className="w-[15rem]"
              >
                <div className="flex flex-col gap-3">
                  <div>
                    <p className="text-sm font-medium">Images per Generate</p>
                    <p className="mt-1 text-2xs text-muted-foreground">
                      Each image gets its own random seed (or the next seeds
                      after a fixed one), so any of them can be made again.
                    </p>
                  </div>
                  <div
                    role="group"
                    aria-label="Images per Generate"
                    className="grid grid-cols-4 gap-1"
                  >
                    {BATCH_COUNTS.map((count) => {
                      const selected = count === batchCount
                      return (
                        <button
                          key={count}
                          type="button"
                          aria-pressed={selected}
                          onClick={() => onBatchCountChange(count)}
                          className={cn(
                            "rounded-md py-1.5 font-mono text-xs tabular-nums transition-colors",
                            selected
                              ? "bg-primary text-primary-foreground"
                              : "bg-muted/45 text-muted-foreground hover:bg-muted/70 hover:text-foreground"
                          )}
                        >
                          {count}
                        </button>
                      )
                    })}
                  </div>
                </div>
              </PopoverPopup>
            </Popover>
          ) : null}

          {onStartImageFile ? (
            <StartImageControl
              src={startImageSrc}
              strength={varyStrength}
              disabled={!canGenerate}
              onStrengthChange={(n) => onVaryStrengthChange?.(n)}
              onFile={onStartImageFile}
              onPasteImage={onPasteStartImage}
              onClear={() => onClearStartImage?.()}
              onImageSize={onStartImageSize}
              mode={varyMode}
              onEditMask={onEditStartImageMask}
              onClearMask={onClearStartImageMask}
              inpaintArea={inpaintArea}
              onInpaintAreaChange={onInpaintAreaChange}
              archLabel={archLabel}
              editing={editing}
              onEditingChange={onEditingChange}
            />
          ) : null}

          {onOpenLayout ? (
            <WithTooltip label="Place things where you draw boxes">
              <Button
                type="button"
                size="sm"
                variant="secondary"
                className="rounded-full"
                disabled={!canGenerate}
                onClick={onOpenLayout}
                aria-label={
                  layoutBoxCount > 0
                    ? `Layout: ${formatLayoutCount(layoutBoxCount)}`
                    : "Layout"
                }
              >
                <LayoutTemplateIcon
                  className={cn(
                    "size-3.5",
                    layoutBoxCount > 0 && "text-primary"
                  )}
                />
                <span>Layout</span>
                {layoutBoxCount > 0 ? (
                  <span className="text-muted-foreground tabular-nums">
                    · {layoutBoxCount}
                  </span>
                ) : null}
              </Button>
            </WithTooltip>
          ) : null}

          <div className="ms-auto flex items-center gap-2">
            {onUsePrompt ? (
              <Popover open={libraryOpen} onOpenChange={setLibraryOpen}>
                <PopoverTrigger
                  render={
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      className="rounded-full"
                      disabled={!canGenerate}
                      aria-label="Prompts"
                    />
                  }
                >
                  <LibraryIcon className="size-3.5" />
                  <span className="hidden sm:inline">Prompts</span>
                </PopoverTrigger>
                <PopoverPopup
                  align="end"
                  side="top"
                  sideOffset={8}
                  className="w-[24rem] max-w-[calc(100vw-2rem)]"
                >
                  {/* Mounted only while open, so it reads the library fresh each time. */}
                  {libraryOpen ? (
                    <PromptLibrary
                      prompt={prompt}
                      negativePrompt={showNegative ? negativePrompt : ""}
                      onUse={(entry) => {
                        onUsePrompt(entry)
                        setLibraryOpen(false)
                      }}
                    />
                  ) : null}
                </PopoverPopup>
              </Popover>
            ) : null}
            <Popover>
              <PopoverTrigger
                render={
                  <Button
                    type="button"
                    size="sm"
                    variant="ghost"
                    className="rounded-full"
                    disabled={!canGenerate}
                    aria-label="Styles"
                  />
                }
              >
                <PaletteIcon className="size-3.5" />
                <span className="hidden sm:inline">Styles</span>
              </PopoverTrigger>
              <PopoverPopup
                align="end"
                side="top"
                sideOffset={8}
                className="w-[20rem] max-w-[calc(100vw-2rem)]"
              >
                <div className="flex flex-col gap-3">
                  <div>
                    <p className="text-sm font-medium">Styles</p>
                    <p className="mt-1 text-2xs text-muted-foreground">
                      A style adds its words to the end of the prompt. Click it
                      again to take them out.
                    </p>
                  </div>
                  <div
                    role="group"
                    aria-label="Styles"
                    className="flex flex-wrap gap-1.5"
                  >
                    {PROMPT_STYLES.map((style) => {
                      const on = hasStyle(prompt, style)
                      return (
                        <button
                          key={style.id}
                          type="button"
                          aria-pressed={on}
                          title={style.text}
                          onClick={() =>
                            onPromptChange(toggleStyle(prompt, style))
                          }
                          className={cn(
                            "rounded-full px-2.5 py-1 text-xs font-medium transition-colors",
                            on
                              ? "bg-primary text-primary-foreground"
                              : "bg-muted/45 text-muted-foreground hover:bg-muted/70 hover:text-foreground"
                          )}
                        >
                          {style.label}
                        </button>
                      )
                    })}
                  </div>
                  <p className="border-t border-border/60 pt-3 text-2xs text-muted-foreground">
                    Tip: write{" "}
                    <code className="font-mono text-foreground">
                      {"{red|blue|green}"}
                    </code>{" "}
                    in a prompt and each image picks one of the words.
                  </p>
                </div>
              </PopoverPopup>
            </Popover>
            {promptEmpty && onOpenImageToPrompt ? (
              <WithTooltip label="Image to Prompt">
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className="rounded-full"
                  onClick={onOpenImageToPrompt}
                  aria-label="Image to Prompt"
                >
                  <ImageIcon className="size-3.5" />
                  <span className="hidden sm:inline">From image</span>
                </Button>
              </WithTooltip>
            ) : null}
            {!promptEmpty && onOpenPromptEnhancer ? (
              <WithTooltip label="Enhance prompt">
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className="rounded-full"
                  onClick={onOpenPromptEnhancer}
                  aria-label="Enhance prompt"
                >
                  <WandSparklesIcon className="size-3.5" />
                  <span className="hidden sm:inline">Enhance</span>
                </Button>
              </WithTooltip>
            ) : null}
            <WithTooltip label="Shortcut: Ctrl+Enter">
              <Button
                type="button"
                size="lg"
                className={cn(
                  "rounded-full px-5 font-semibold transition-transform duration-150 ease-out active:scale-[0.97]",
                  expose && "animate-expose-flash",
                  pending && "scale-[0.98]"
                )}
                disabled={!canGenerate || pending}
                aria-keyshortcuts="Control+Enter"
                onClick={generate}
              >
                <SparklesIcon
                  className={cn(expose && "text-primary-foreground")}
                />
                {generating
                  ? batchCount > 1
                    ? `Add ${batchCount} to queue`
                    : "Add to queue"
                  : batchCount > 1
                    ? `Generate ${batchCount}`
                    : "Generate"}
              </Button>
            </WithTooltip>
          </div>
        </div>
      </div>
    </div>
  )
}

/** Subscribes to prompt state so keystrokes don't re-render MediaWorkspace. */
export function StudioPromptBar() {
  const canGenerate = useStudioSelector(selectCanGenerate)
  const studioLabel = useStudioSelector(selectStudioLabel)
  const hasNegativePrompt = useStudioSelector(selectHasNegativePrompt)
  const hasSizeControls = useStudioSelector(selectHasSizeControls)
  const sizeLabel = useStudioSelector(selectSizeLabel)
  const selected = useStudioSelector(selectSelected)
  const lane = useStudioSelector(selectGenerateLane)
  const prompt = useStudioStore(
    useShallow((s) => ({
      value: s.prompt,
      setPrompt: s.setPrompt,
      controlValues: s.controlValues,
      setControlValues: s.setControlValues,
      applyLibraryPrompt: s.applyLibraryPrompt,
      aspectId: s.aspectId,
      sideLength: s.sideLength,
      applySize: s.applySize,
      batchCount: s.batchCount,
      setBatchCount: s.setBatchCount,
      handleGenerate: s.handleGenerate,
      cancelGenerate: s.cancelGenerate,
      queuePulseToken: s.queuePulseToken,
      setPickerOpen: s.setPickerOpen,
      openImageToPrompt: s.openImageToPrompt,
      openPromptEnhancer: s.openPromptEnhancer,
      // Only images vary for now.
      canVary: s.studioTab === "image",
      startImage: s.startImage,
      varyStrength: s.varyStrength,
      setVaryStrength: s.setVaryStrength,
      setStartImage: s.setStartImage,
      fitSizeToStartImage: s.fitSizeToStartImage,
      handleStartImageFile: s.handleStartImageFile,
      handleStartImagePaste: s.handleStartImagePaste,
      setInpaintEditorOpen: s.setInpaintEditorOpen,
      setEditMode: s.setEditMode,
      layoutBoxes: s.layoutBoxes,
      setLayoutEditorOpen: s.setLayoutEditorOpen,
    }))
  )
  const canLayout = useStudioSelector(selectCanLayout)
  const startImage = prompt.canVary ? prompt.startImage : null
  const activeArch = useStudioSelector(selectActiveArch)
  const canEdit = useStudioSelector(selectCanEdit)
  const editing = useStudioSelector(selectEditing)
  // A Blueprint that only edits offers no Vary to switch to.
  const editOnly = useStudioSelector(
    (s) => selectActiveDetail(s)?.flowType?.trim() === "edit"
  )

  return (
    <PromptBar
      prompt={prompt.value}
      onPromptChange={prompt.setPrompt}
      showNegative={hasNegativePrompt}
      negativePrompt={String(prompt.controlValues.negative ?? "")}
      onNegativeChange={(value) =>
        prompt.setControlValues((prev) => ({
          ...prev,
          negative: value,
        }))
      }
      canGenerate={canGenerate}
      studioLabel={studioLabel}
      lane={lane}
      blueprintName={selected?.name ?? null}
      onOpenBlueprintPicker={() => prompt.setPickerOpen(true)}
      hasSizeControls={hasSizeControls}
      aspectId={prompt.aspectId}
      sideLength={prompt.sideLength}
      sizeLabel={sizeLabel}
      onApplySize={prompt.applySize}
      batchCount={prompt.batchCount}
      onBatchCountChange={prompt.setBatchCount}
      onGenerate={() => prompt.handleGenerate()}
      onCancelGenerate={prompt.cancelGenerate}
      queuePulseToken={prompt.queuePulseToken}
      onOpenImageToPrompt={() => prompt.openImageToPrompt()}
      onOpenPromptEnhancer={() =>
        prompt.openPromptEnhancer({ prompt: prompt.value })
      }
      onUsePrompt={prompt.applyLibraryPrompt}
      onStartImageFile={
        prompt.canVary
          ? (file) => void prompt.handleStartImageFile(file)
          : undefined
      }
      onPasteStartImage={
        prompt.canVary
          ? () => {
              // The paste shows its own failure.
              prompt.handleStartImagePaste().catch(() => {})
            }
          : undefined
      }
      startImageSrc={
        startImage ? gallerySrc(startImage.path, startImage.sourceId) : null
      }
      varyStrength={prompt.varyStrength}
      onVaryStrengthChange={prompt.setVaryStrength}
      onClearStartImage={() => prompt.setStartImage(null)}
      onStartImageSize={(width, height) => {
        if (startImage) {
          prompt.fitSizeToStartImage(startImage.path, width, height)
        }
      }}
      varyMode={startImage ? startImageMode(startImage) : "vary"}
      onEditStartImageMask={
        inpaintSupported(activeArch)
          ? () => prompt.setInpaintEditorOpen(true)
          : undefined
      }
      onClearStartImageMask={() => {
        if (startImage) {
          prompt.setStartImage({
            ...startImage,
            maskPath: null,
            outpaint: null,
          })
        }
      }}
      inpaintArea={asInpaintArea(startImage?.inpaintArea)}
      onInpaintAreaChange={(inpaintArea) => {
        if (startImage) prompt.setStartImage({ ...startImage, inpaintArea })
      }}
      archLabel={activeArch ? archDisplayName(activeArch) : null}
      editing={editing}
      onEditingChange={canEdit && !editOnly ? prompt.setEditMode : undefined}
      layoutBoxCount={labelledLayoutBoxes(prompt.layoutBoxes).length}
      onOpenLayout={
        canLayout ? () => prompt.setLayoutEditorOpen(true) : undefined
      }
    />
  )
}
