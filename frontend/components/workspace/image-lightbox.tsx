"use client"

import { Dialog as DialogPrimitive } from "@base-ui/react/dialog"
import {
  BrushIcon,
  ChevronLeftIcon,
  ChevronRightIcon,
  ClipboardIcon,
  DownloadIcon,
  FolderOpenIcon,
  ImageIcon,
  InfoIcon,
  MinusIcon,
  PencilIcon,
  PlusIcon,
  RotateCcwIcon,
  ScalingIcon,
  ScissorsIcon,
  ScanIcon,
  ShuffleIcon,
  SlidersHorizontalIcon,
  Trash2Icon,
  TypeIcon,
  XIcon,
} from "lucide-react"
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type ComponentProps,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
} from "react"
import { Button } from "@/components/ui/button"
import { Menu, MenuPopup, MenuTrigger } from "@/components/ui/menu"
import { WithTooltip } from "@/components/ui/tooltip"
import type { ImageInfo } from "@/lib/image-info"
import { cn } from "@/lib/utils"
import {
  ALL_IMAGE_ACTIONS,
  EDIT_ELSEWHERE,
  EditBlueprintItems,
  INPAINT_UNAVAILABLE,
  controlUnavailable,
  type ImageActionSupport,
} from "./image-actions"
import { ImageInfoPanel } from "./image-info-panel"

/** View zoom: 1 = fit-to-viewport. Pixel % = fitScale * viewZoom * 100. */
const MIN_VIEW_ZOOM = 1
/** Cap at 800% of native image pixels. */
const MAX_PIXEL_ZOOM = 8
const PIXEL_ZOOM_FACTOR = 1.12

type ImageLightboxProps = {
  open: boolean
  onOpenChange: (open: boolean) => void
  src: string | null
  alt?: string
  /**
   * What is shown (an image id, or "live"). A new key resets zoom and pan; a new
   * `src` with the same key keeps them, so streamed live frames don't.
   */
  viewKey?: string | null
  onImageToPrompt?: () => void
  /** Show the previous image (Left arrow). Omit at the start of the gallery. */
  onPrevious?: () => void
  /** Show the next image (Right arrow). Omit at the end of the gallery. */
  onNext?: () => void
  /** Delete the image shown (Delete key); the caller owns the Undo toast. */
  onDelete?: () => void
  /** What made the image shown, for the info panel (I key). Omit for a live frame. */
  info?: ImageInfo | null
  /** Load the image's prompt into the prompt bar, then close the viewer. */
  onReusePrompt?: () => void
  /** Load all of the image's settings, then close the viewer. */
  onReuseSettings?: () => void
  /** Close the viewer and offer to upscale or refine the image shown. */
  onUpscale?: () => void
  /**
   * Save a copy of the image shown with only its subject kept (a see-through
   * background), then close the viewer.
   */
  onRemoveBackground?: () => void
  /** Start the next Generate from the image shown (Vary), then close the viewer. */
  onVary?: () => void
  /** Steer the next Generate with the image shown (ControlNet), then close the viewer. */
  onUseAsControl?: () => void
  /** Inpaint or outpaint the image shown: start from it and open the mask editor. */
  onInpaint?: () => void
  /**
   * Edit the image shown (start from it in Edit mode), then close the viewer. With
   * `blueprintId`, switch to that edit-capable Blueprint first.
   */
  onEdit?: (blueprintId?: string) => void
  /** Offer to install a Blueprint that can edit, when none is installed. */
  onInstallEditBlueprint?: () => void
  /** What the active Blueprint can do; unsaid, every action is open. */
  imageActions?: ImageActionSupport
  /** Copy the image shown to the clipboard. */
  onCopy?: () => void
  /** Save the image shown under a name and folder the user chooses. */
  onSaveAs?: () => void
  /** Show the image shown in the file manager. */
  onReveal?: () => void
  /**
   * Show gallery image `id` in the viewer: the one the image shown was upscaled or
   * varied from (the info panel's "Made from" link).
   */
  onShowSource?: (id: string) => void
  /**
   * Where focus goes when the viewer closes (Base UI's `finalFocus`). Unsaid, it goes
   * back to what had it before the viewer opened.
   */
  finalFocus?: ComponentProps<typeof DialogPrimitive.Popup>["finalFocus"]
}

type Size = { w: number; h: number }

/** Thin rule between toolbar groups. */
function ToolbarDivider() {
  return <span aria-hidden className="mx-0.5 h-5 w-px bg-border/70" />
}

/** A round icon button in the bottom toolbar, with its tooltip. */
function ToolbarButton({
  label,
  tooltip = label,
  disabled,
  onClick,
  children,
}: {
  label: string
  tooltip?: string
  disabled?: boolean
  onClick: () => void
  children: ReactNode
}) {
  return (
    <WithTooltip label={tooltip}>
      <Button
        type="button"
        size="icon-sm"
        variant="ghost"
        className="size-9 rounded-full"
        aria-label={label}
        disabled={disabled}
        onClick={onClick}
      >
        {children}
      </Button>
    </WithTooltip>
  )
}

function fitScaleFor(viewport: Size, natural: Size): number {
  if (natural.w <= 0 || natural.h <= 0 || viewport.w <= 0 || viewport.h <= 0) {
    return 1
  }
  // Same as max-w/h-full object-contain: never upscales past 1:1 CSS pixels.
  return Math.min(1, viewport.w / natural.w, viewport.h / natural.h)
}

function clamp(n: number, min: number, max: number) {
  return Math.min(max, Math.max(min, n))
}

/**
 * Inspect overlay with pixel-zoom (fit = 1×, cap 800% native). Wheel/drag operate in image pixels, not CSS scale alone.
 * Arrow keys step through the gallery and Delete deletes, when the caller passes those actions; the
 * toolbar offers the same actions, in the same groups, as the gallery tile's menu (Create, Prompt,
 * File), and an info panel (I) shows what made the image.
 * A new `src` keeps zoom and pan (live preview frames stream in); a new `viewKey` resets them.
 */
export function ImageLightbox({
  open,
  onOpenChange,
  src,
  alt = "Generated image",
  viewKey = null,
  onImageToPrompt,
  onPrevious,
  onNext,
  onDelete,
  info = null,
  onReusePrompt,
  onReuseSettings,
  onUpscale,
  onRemoveBackground,
  onVary,
  onUseAsControl,
  onInpaint,
  onEdit,
  onInstallEditBlueprint,
  imageActions = ALL_IMAGE_ACTIONS,
  onCopy,
  onSaveAs,
  onReveal,
  onShowSource,
  finalFocus,
}: ImageLightboxProps) {
  // Shown by default so "what made this?" is never hidden; I or the button hides it.
  const [infoOpen, setInfoOpen] = useState(true)
  // viewZoom 1 = fitted; pixelZoom = fitScale * viewZoom
  const [viewZoom, setViewZoom] = useState(1)
  const [pan, setPan] = useState({ x: 0, y: 0 })
  const [natural, setNatural] = useState<Size | null>(null)
  const [viewportSize, setViewportSize] = useState<Size>({ w: 0, h: 0 })
  const [dragging, setDragging] = useState(false)
  // Another image (not another frame of the same one): start again from fit.
  const [shownKey, setShownKey] = useState(viewKey)
  if (shownKey !== viewKey) {
    setShownKey(viewKey)
    setViewZoom(1)
    setPan({ x: 0, y: 0 })
    setNatural(null)
  }

  const viewZoomRef = useRef(viewZoom)
  const panRef = useRef(pan)
  const naturalRef = useRef(natural)
  const viewportSizeRef = useRef(viewportSize)
  const viewportRef = useRef<HTMLDivElement>(null)
  const dragRef = useRef<{
    pointerId: number
    startX: number
    startY: number
    originX: number
    originY: number
  } | null>(null)

  useEffect(() => {
    viewZoomRef.current = viewZoom
  }, [viewZoom])
  useEffect(() => {
    panRef.current = pan
  }, [pan])
  useEffect(() => {
    naturalRef.current = natural
  }, [natural])
  useEffect(() => {
    viewportSizeRef.current = viewportSize
  }, [viewportSize])

  const measureViewport = useCallback(() => {
    const el = viewportRef.current
    if (!el) return
    const next = { w: el.clientWidth, h: el.clientHeight }
    setViewportSize(next)
    viewportSizeRef.current = next
  }, [])

  useEffect(() => {
    if (!open) return
    measureViewport()
    const el = viewportRef.current
    if (!el || typeof ResizeObserver === "undefined") return
    const ro = new ResizeObserver(() => measureViewport())
    ro.observe(el)
    return () => ro.disconnect()
  }, [open, measureViewport])

  const fitScale = natural ? fitScaleFor(viewportSize, natural) : 1
  const maxViewZoom = MAX_PIXEL_ZOOM / Math.max(fitScale, 0.0001)

  const pixelZoom = fitScale * viewZoom
  const zoomLabel = `${Math.round(pixelZoom * 100)}%`

  function resetView() {
    setViewZoom(1)
    setPan({ x: 0, y: 0 })
  }

  function setViewZoomAround(
    nextViewZoom: number,
    clientX: number,
    clientY: number
  ) {
    const viewport = viewportRef.current
    const nat = naturalRef.current
    const vp = viewportSizeRef.current
    const fs = nat ? fitScaleFor(vp, nat) : 1
    const maxZ = MAX_PIXEL_ZOOM / Math.max(fs, 0.0001)
    const prevZ = viewZoomRef.current
    const z = clamp(nextViewZoom, MIN_VIEW_ZOOM, maxZ)

    if (!viewport || z <= MIN_VIEW_ZOOM) {
      setViewZoom(z)
      setPan({ x: 0, y: 0 })
      return
    }

    const rect = viewport.getBoundingClientRect()
    const cx = clientX - rect.left - rect.width / 2
    const cy = clientY - rect.top - rect.height / 2
    const prev = panRef.current
    const scale = z / prevZ
    setViewZoom(z)
    setPan({
      x: cx - (cx - prev.x) * scale,
      y: cy - (cy - prev.y) * scale,
    })
  }

  function nudgePixelZoom(direction: 1 | -1) {
    const viewport = viewportRef.current
    const nat = naturalRef.current
    const vp = viewportSizeRef.current
    const fs = nat ? fitScaleFor(vp, nat) : 1
    const factor = direction > 0 ? PIXEL_ZOOM_FACTOR : 1 / PIXEL_ZOOM_FACTOR
    const nextPixel = clamp(
      fs * viewZoomRef.current * factor,
      fs * MIN_VIEW_ZOOM,
      MAX_PIXEL_ZOOM
    )
    const nextView = nextPixel / Math.max(fs, 0.0001)
    if (!viewport?.isConnected) {
      setViewZoom(nextView)
      if (nextView <= MIN_VIEW_ZOOM) setPan({ x: 0, y: 0 })
      return
    }
    const rect = viewport.getBoundingClientRect()
    setViewZoomAround(
      nextView,
      rect.left + rect.width / 2,
      rect.top + rect.height / 2
    )
  }

  // Capture wheel on the document while open so portal timing / focus can't miss it.
  useEffect(() => {
    if (!open) return
    const onWheel = (e: WheelEvent) => {
      const root = document.querySelector('[data-slot="image-lightbox"]')
      if (!root || !(e.target instanceof Node) || !root.contains(e.target)) {
        return
      }
      // The info panel scrolls; it must not zoom the image.
      if (
        e.target instanceof Element &&
        e.target.closest('[data-slot="image-info-panel"]')
      ) {
        return
      }
      e.preventDefault()
      e.stopPropagation()
      const direction: 1 | -1 = e.deltaY < 0 ? 1 : -1
      const nat = naturalRef.current
      const vp = viewportSizeRef.current
      const fs = nat ? fitScaleFor(vp, nat) : 1
      const factor = direction > 0 ? PIXEL_ZOOM_FACTOR : 1 / PIXEL_ZOOM_FACTOR
      const nextPixel = clamp(
        fs * viewZoomRef.current * factor,
        fs * MIN_VIEW_ZOOM,
        MAX_PIXEL_ZOOM
      )
      const nextView = nextPixel / Math.max(fs, 0.0001)
      setViewZoomAround(nextView, e.clientX, e.clientY)
    }
    document.addEventListener("wheel", onWheel, {
      passive: false,
      capture: true,
    })
    return () =>
      document.removeEventListener("wheel", onWheel, { capture: true })
  }, [open])

  function onPointerDown(e: ReactPointerEvent<HTMLDivElement>) {
    if (viewZoomRef.current <= MIN_VIEW_ZOOM || e.button !== 0) return
    e.currentTarget.setPointerCapture(e.pointerId)
    dragRef.current = {
      pointerId: e.pointerId,
      startX: e.clientX,
      startY: e.clientY,
      originX: panRef.current.x,
      originY: panRef.current.y,
    }
    setDragging(true)
  }

  function onPointerMove(e: ReactPointerEvent<HTMLDivElement>) {
    const drag = dragRef.current
    if (!drag || drag.pointerId !== e.pointerId) return
    setPan({
      x: drag.originX + (e.clientX - drag.startX),
      y: drag.originY + (e.clientY - drag.startY),
    })
  }

  function endDrag(e: ReactPointerEvent<HTMLDivElement>) {
    const drag = dragRef.current
    if (!drag || drag.pointerId !== e.pointerId) return
    dragRef.current = null
    setDragging(false)
    try {
      e.currentTarget.releasePointerCapture(e.pointerId)
    } catch {
      // already released
    }
  }

  function onDoubleClick(e: ReactPointerEvent<HTMLDivElement>) {
    const nat = naturalRef.current
    const vp = viewportSizeRef.current
    const fs = nat ? fitScaleFor(vp, nat) : 1
    // Toggle fit <-> 100% native pixels.
    if (viewZoomRef.current > MIN_VIEW_ZOOM + 0.001) {
      resetView()
      return
    }
    const oneToOne = 1 / Math.max(fs, 0.0001)
    setViewZoomAround(oneToOne, e.clientX, e.clientY)
  }

  function onKeyDown(e: ReactKeyboardEvent<HTMLDivElement>) {
    if (e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return
    // Keys in a portalled popup (the Edit menu) bubble here through React: Delete
    // there must not delete the image, nor arrows step to another.
    if (!e.currentTarget.contains(e.target as Node)) return
    const action =
      e.key === "ArrowLeft"
        ? onPrevious
        : e.key === "ArrowRight"
          ? onNext
          : e.key === "Delete" || e.key === "Backspace"
            ? onDelete
            : (e.key === "i" || e.key === "I") && info
              ? () => setInfoOpen((open) => !open)
              : undefined
    if (!action) return
    e.preventDefault()
    action()
  }

  if (!src) return null

  const canPan = viewZoom > MIN_VIEW_ZOOM
  const atFit = viewZoom <= MIN_VIEW_ZOOM + 0.001 && pan.x === 0 && pan.y === 0
  const atMaxPixel = pixelZoom >= MAX_PIXEL_ZOOM - 0.001
  const showInfo = info !== null && infoOpen
  // The groups match the gallery tile's menu: Create, Prompt, File.
  const hasCreate = Boolean(
    onVary ||
    onEdit ||
    onInpaint ||
    onUpscale ||
    onRemoveBackground ||
    onUseAsControl
  )
  const hasPrompt = Boolean(onReusePrompt || onReuseSettings || onImageToPrompt)
  const hasFile = Boolean(onCopy || onSaveAs || onReveal)

  /** Run a hand-off action (its result lands in the Studio), then close. */
  function handOff(action: () => void) {
    action()
    onOpenChange(false)
  }

  return (
    <DialogPrimitive.Root open={open} onOpenChange={onOpenChange}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Backdrop
          // Base UI leaves out a nested dialog's backdrop by default. The viewer opens over
          // the full-screen gallery (itself a dialog), so force it, or the grid shows through.
          forceRender
          className="fixed inset-x-0 top-(--titlebar-height) bottom-0 z-50 bg-background/92 transition-opacity duration-200 data-ending-style:opacity-0 data-starting-style:opacity-0 supports-backdrop-filter:backdrop-blur-sm"
          data-slot="image-lightbox-backdrop"
        />
        <DialogPrimitive.Popup
          className="fixed inset-x-0 top-(--titlebar-height) bottom-0 z-50 flex outline-none"
          data-slot="image-lightbox"
          finalFocus={finalFocus}
          onKeyDown={onKeyDown}
        >
          <DialogPrimitive.Title className="sr-only">
            Image viewer
          </DialogPrimitive.Title>
          <DialogPrimitive.Description className="sr-only">
            Scroll to zoom by image pixels, drag to pan when zoomed. Left and
            right arrows show the previous and next image, Delete deletes it,
            and I shows or hides the image info. Escape or Close to exit.
          </DialogPrimitive.Description>

          <div className="relative h-full min-w-0 flex-1">
            <div
              ref={viewportRef}
              className={cn(
                "relative flex size-full items-center justify-center overflow-hidden",
                canPan
                  ? dragging
                    ? "cursor-grabbing"
                    : "cursor-grab"
                  : "cursor-zoom-in"
              )}
              onPointerDown={onPointerDown}
              onPointerMove={onPointerMove}
              onPointerUp={endDrag}
              onPointerCancel={endDrag}
              onDoubleClick={onDoubleClick}
            >
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img
                src={src}
                alt={alt}
                draggable={false}
                onLoad={(e) => {
                  const im = e.currentTarget
                  if (im.naturalWidth > 0 && im.naturalHeight > 0) {
                    const size = { w: im.naturalWidth, h: im.naturalHeight }
                    setNatural(size)
                    naturalRef.current = size
                    measureViewport()
                  }
                }}
                className={cn(
                  "max-h-full max-w-full object-contain will-change-transform select-none",
                  !dragging &&
                    "motion-safe:transition-transform motion-safe:duration-150 motion-safe:ease-out"
                )}
                style={{
                  transform: `translate(${pan.x}px, ${pan.y}px) scale(${viewZoom})`,
                }}
              />
            </div>

            <div className="pointer-events-none absolute inset-x-0 top-0 flex items-start justify-end p-3 sm:p-4">
              <WithTooltip label="Close (Esc)">
                <DialogPrimitive.Close
                  render={
                    <Button
                      type="button"
                      size="icon"
                      variant="secondary"
                      className="pointer-events-auto size-10 rounded-full border border-border/60 bg-card/80 shadow-lg backdrop-blur-md"
                      aria-label="Close image viewer"
                    />
                  }
                >
                  <XIcon className="size-4" />
                </DialogPrimitive.Close>
              </WithTooltip>
            </div>

            {onPrevious ? (
              <div className="pointer-events-none absolute inset-y-0 start-0 flex items-center p-3 sm:p-4">
                <WithTooltip label="Previous image (Left arrow)" side="right">
                  <Button
                    type="button"
                    size="icon"
                    variant="secondary"
                    className="pointer-events-auto size-10 rounded-full border border-border/60 bg-card/80 shadow-lg backdrop-blur-md"
                    aria-label="Previous image"
                    aria-keyshortcuts="ArrowLeft"
                    onClick={onPrevious}
                  >
                    <ChevronLeftIcon className="size-4" />
                  </Button>
                </WithTooltip>
              </div>
            ) : null}
            {onNext ? (
              <div className="pointer-events-none absolute inset-y-0 end-0 flex items-center p-3 sm:p-4">
                <WithTooltip label="Next image (Right arrow)" side="left">
                  <Button
                    type="button"
                    size="icon"
                    variant="secondary"
                    className="pointer-events-auto size-10 rounded-full border border-border/60 bg-card/80 shadow-lg backdrop-blur-md"
                    aria-label="Next image"
                    aria-keyshortcuts="ArrowRight"
                    onClick={onNext}
                  >
                    <ChevronRightIcon className="size-4" />
                  </Button>
                </WithTooltip>
              </div>
            ) : null}

            <div className="pointer-events-none absolute inset-x-0 bottom-0 flex justify-center p-3 sm:p-5">
              <div className="pointer-events-auto flex max-w-full flex-wrap items-center justify-center gap-1 rounded-3xl border border-border/60 bg-card/85 p-1 shadow-lg backdrop-blur-md">
                {onVary ? (
                  <ToolbarButton
                    label="Vary"
                    tooltip="Vary: start from this image"
                    onClick={() => handOff(onVary)}
                  >
                    <ShuffleIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onEdit && imageActions.canEdit ? (
                  <ToolbarButton
                    label="Edit"
                    tooltip="Edit: say what to change"
                    onClick={() => handOff(onEdit)}
                  >
                    <PencilIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onEdit && !imageActions.canEdit ? (
                  <Menu>
                    <WithTooltip label={EDIT_ELSEWHERE}>
                      <MenuTrigger
                        render={
                          <Button
                            type="button"
                            size="icon-sm"
                            variant="ghost"
                            className="size-9 rounded-full"
                            aria-label="Edit"
                          />
                        }
                      >
                        <PencilIcon className="size-4" />
                      </MenuTrigger>
                    </WithTooltip>
                    <MenuPopup side="top">
                      <EditBlueprintItems
                        blueprints={imageActions.editBlueprints}
                        onPick={(id) => handOff(() => onEdit(id))}
                        onInstall={
                          onInstallEditBlueprint
                            ? () => handOff(onInstallEditBlueprint)
                            : undefined
                        }
                      />
                    </MenuPopup>
                  </Menu>
                ) : null}
                {onInpaint ? (
                  <ToolbarButton
                    label="Inpaint or outpaint"
                    tooltip={
                      imageActions.canInpaint
                        ? "Inpaint or outpaint: paint what to change"
                        : INPAINT_UNAVAILABLE
                    }
                    disabled={!imageActions.canInpaint}
                    onClick={() => handOff(onInpaint)}
                  >
                    <BrushIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onUpscale ? (
                  <ToolbarButton
                    label="Upscale or refine"
                    onClick={() => handOff(onUpscale)}
                  >
                    <ScalingIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onRemoveBackground ? (
                  <ToolbarButton
                    label="Remove background"
                    onClick={() => handOff(onRemoveBackground)}
                  >
                    <ScissorsIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onUseAsControl ? (
                  <ToolbarButton
                    label="Use as control image"
                    tooltip={
                      imageActions.canUseAsControl
                        ? "Use as control image (ControlNet)"
                        : controlUnavailable()
                    }
                    disabled={!imageActions.canUseAsControl}
                    onClick={() => handOff(onUseAsControl)}
                  >
                    <ScanIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {hasCreate && hasPrompt ? <ToolbarDivider /> : null}
                {onReusePrompt ? (
                  <ToolbarButton
                    label="Reuse prompt"
                    onClick={() => handOff(onReusePrompt)}
                  >
                    <TypeIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onReuseSettings ? (
                  <ToolbarButton
                    label="Reuse all settings"
                    onClick={() => handOff(onReuseSettings)}
                  >
                    <SlidersHorizontalIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onImageToPrompt ? (
                  <ToolbarButton
                    label="Image to Prompt"
                    onClick={() => handOff(onImageToPrompt)}
                  >
                    <ImageIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {(hasCreate || hasPrompt) && hasFile ? (
                  <ToolbarDivider />
                ) : null}
                {/* File actions keep the viewer open. */}
                {onCopy ? (
                  <ToolbarButton label="Copy to clipboard" onClick={onCopy}>
                    <ClipboardIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onSaveAs ? (
                  <ToolbarButton
                    label="Save as"
                    tooltip="Save as…"
                    onClick={onSaveAs}
                  >
                    <DownloadIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {onReveal ? (
                  <ToolbarButton label="Show in Explorer" onClick={onReveal}>
                    <FolderOpenIcon className="size-4" />
                  </ToolbarButton>
                ) : null}
                {hasCreate || hasPrompt || hasFile ? <ToolbarDivider /> : null}
                <WithTooltip label="Zoom out">
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    className="size-9 rounded-full"
                    aria-label="Zoom out"
                    disabled={atFit}
                    onClick={() => nudgePixelZoom(-1)}
                  >
                    <MinusIcon className="size-4" />
                  </Button>
                </WithTooltip>
                <WithTooltip label="Zoom relative to image pixels (100% = 1:1)">
                  <span className="min-w-14 px-1 text-center font-mono text-xs text-foreground tabular-nums">
                    {zoomLabel}
                  </span>
                </WithTooltip>
                <WithTooltip label="Zoom in">
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    className="size-9 rounded-full"
                    aria-label="Zoom in"
                    disabled={atMaxPixel || viewZoom >= maxViewZoom - 0.001}
                    onClick={() => nudgePixelZoom(1)}
                  >
                    <PlusIcon className="size-4" />
                  </Button>
                </WithTooltip>
                <WithTooltip label="Fit to screen">
                  <Button
                    type="button"
                    size="icon-sm"
                    variant="ghost"
                    className="size-9 rounded-full"
                    aria-label="Fit to screen"
                    disabled={atFit}
                    onClick={resetView}
                  >
                    <RotateCcwIcon className="size-3.5" />
                  </Button>
                </WithTooltip>
                {info || onDelete ? <ToolbarDivider /> : null}
                {info ? (
                  <WithTooltip
                    label={showInfo ? "Hide info (I)" : "Show info (I)"}
                  >
                    <Button
                      type="button"
                      size="icon-sm"
                      variant="ghost"
                      className="size-9 rounded-full aria-pressed:bg-accent"
                      aria-label="Image info"
                      aria-pressed={showInfo}
                      aria-keyshortcuts="I"
                      onClick={() => setInfoOpen((open) => !open)}
                    >
                      <InfoIcon className="size-4" />
                    </Button>
                  </WithTooltip>
                ) : null}
                {onDelete ? (
                  <WithTooltip label="Delete (Delete key)">
                    <Button
                      type="button"
                      size="icon-sm"
                      variant="ghost"
                      className="size-9 rounded-full text-destructive-foreground hover:bg-destructive/16"
                      aria-label="Delete image"
                      aria-keyshortcuts="Delete"
                      onClick={onDelete}
                    >
                      <Trash2Icon className="size-4" />
                    </Button>
                  </WithTooltip>
                ) : null}
              </div>
            </div>
          </div>

          {showInfo ? (
            <ImageInfoPanel
              info={info}
              savedSize={natural}
              onShowSource={onShowSource}
            />
          ) : null}
        </DialogPrimitive.Popup>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}
