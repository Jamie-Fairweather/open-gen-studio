"use client"

import {
  BrushIcon,
  EraserIcon,
  FlipHorizontal2Icon,
  SquareDashedMousePointerIcon,
  Trash2Icon,
} from "lucide-react"
import {
  useEffect,
  useId,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
} from "react"
import { HostErrorDetails } from "@/components/shell/host-error-details"
import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogClose,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogPanel,
  DialogPopup,
  DialogTitle,
} from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Slider } from "@/components/ui/slider"
import { Spinner } from "@/components/ui/spinner"
import { Toggle } from "@/components/ui/toggle"
import { WithTooltip } from "@/components/ui/tooltip"
import { ControlModelDownloads } from "@/components/workspace/control-model-downloads"
import { explainError } from "@/lib/explain-error"
import { SELECT_QUERY_MAX_CHARS } from "@/lib/generated/bindings"
import type { ControlModelInfo } from "@/lib/host"
import {
  OUTPAINT_EDGE_FILLS,
  OUTPAINT_EDGE_FILL_LABEL,
  OUTPAINT_FEATHER_MAX,
  OUTPAINT_FEATHER_STEP,
  OUTPAINT_PAD_MAX,
  OUTPAINT_PAD_STEP,
  OUTPAINT_SIDES,
  addGreyToPaint,
  clampOutpaint,
  greyToPaint,
  hasPaint,
  invertPaint,
  maskCanvasSize,
  outpaintGrows,
  outpaintedSize,
  paintToGrey,
  type InpaintEdit,
  type Outpaint,
  type OutpaintRequest,
  type OutpaintSide,
  type PaintColor,
} from "@/lib/inpaint"
import { notifyError } from "@/lib/notify"
import { cn } from "@/lib/utils"

/** Colour of the strokes on screen. Only their alpha is the mask. */
const PAINT_COLOR: PaintColor = [244, 63, 94]

/** Brush sizes, as a share of the image's longest side (percent). */
const BRUSH_MIN = 1
const BRUSH_MAX = 25
const BRUSH_DEFAULT = 6

/** How the editor names each outpaint side. */
const SIDE_LABEL: Record<OutpaintSide, string> = {
  left: "Left",
  top: "Top",
  right: "Right",
  bottom: "Bottom",
}

/**
 * Select by name in the mask editor: type what to mask ("the dog") and the model
 * finds it; its mask is added to the strokes, to keep painting on.
 */
export type SelectByNameProps = {
  /** The model it runs (a catalog row); null while the catalog loads. */
  model: ControlModelInfo | null
  /** The model's download is queued or running. */
  modelBusy: boolean
  /** Download the model (it is needed once). */
  onInstallModel: () => void
  /** The status line of a Select by name that is running; null when none is. */
  running: string | null
  /** What the last one said when it found nothing or failed; null for nothing. */
  note: { kind: "not-found" | "error"; message: string } | null
  /**
   * A mask to add to the strokes (grey, white is selected), as the webview loads
   * it; null when there is none. Each mask is a new file, so a new src.
   */
  mask: string | null
  /** Select what `query` names. */
  onSelect: (query: string) => void
  /** Stop the Select by name that is running. */
  onCancel: () => void
  /** The editor added `mask` to its strokes, or couldn't load it: forget it. */
  onMaskTaken: () => void
}

type MaskEditorDialogProps = {
  /** The editor is open. */
  open: boolean
  onOpenChange: (open: boolean) => void
  /** The start image as the webview loads it. */
  src: string | null
  /** The mask painted before, as the webview loads it, to keep painting on. */
  maskSrc: string | null
  /** The outpaint set before; null grows nothing. */
  outpaint: OutpaintRequest | null
  /** Keep the mask and outpaint (the editor closes itself). */
  onApply: (edit: InpaintEdit) => void
  /** Select by name; left out where it isn't offered. */
  selectByName?: SelectByNameProps
}

type Point = { x: number; y: number }

/** The canvas's pixels as PNG bytes, or null when the browser can't encode them. */
async function canvasPng(
  grey: Uint8ClampedArray<ArrayBuffer>,
  width: number,
  height: number
): Promise<Uint8Array | null> {
  const out = document.createElement("canvas")
  out.width = width
  out.height = height
  const ctx = out.getContext("2d")
  if (!ctx) return null
  ctx.putImageData(new ImageData(grey, width, height), 0, 0)
  const blob = await new Promise<Blob | null>((resolve) =>
    out.toBlob(resolve, "image/png")
  )
  return blob ? new Uint8Array(await blob.arrayBuffer()) : null
}

/** One slider row of the editor: a label, its value, and the slider. */
function SliderRow({
  label,
  value,
  display,
  min,
  max,
  step,
  onChange,
}: {
  label: string
  value: number
  display: string
  min: number
  max: number
  step: number
  onChange: (value: number) => void
}) {
  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex items-center justify-between gap-2">
        <span className="text-2xs font-medium text-muted-foreground">
          {label}
        </span>
        <span className="font-mono text-xs text-foreground tabular-nums">
          {display}
        </span>
      </div>
      <Slider
        aria-label={label}
        min={min}
        max={max}
        step={step}
        value={[value]}
        onValueChange={(next) => {
          const n = Array.isArray(next) ? next[0] : next
          if (typeof n === "number") onChange(n)
        }}
      />
    </div>
  )
}

/**
 * The Select by name row: a phrase and Select (Cancel while it runs), its status,
 * what it found nothing for or why it failed, and the model's Download button
 * while the model isn't installed.
 */
function SelectByNameField({
  selectByName: s,
  disabled,
  lost,
}: {
  selectByName: SelectByNameProps
  /** The picture hasn't loaded, so there is nothing to select in yet. */
  disabled: boolean
  /** The last mask it made couldn't be loaded. */
  lost: boolean
}) {
  const inputId = useId()
  const [query, setQuery] = useState("")
  // Not listed yet: let the host say whether the model is there.
  const ready = s.model?.ready ?? true
  const running = s.running !== null
  const phrase = query.trim()

  return (
    <section
      aria-label="Select by name"
      className="flex flex-col gap-2 border-t border-border/60 pt-3"
    >
      <form
        className="flex items-end gap-1.5"
        onSubmit={(e) => {
          e.preventDefault()
          if (phrase && ready && !running && !disabled) s.onSelect(phrase)
        }}
      >
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <Label htmlFor={inputId} className="text-xs font-medium">
            Select by name
          </Label>
          <Input
            id={inputId}
            size="sm"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder='Name what to mask, like "the dog"'
            maxLength={SELECT_QUERY_MAX_CHARS}
            disabled={!ready || running || disabled}
          />
        </div>
        {running ? (
          <Button
            type="button"
            size="sm"
            variant="outline"
            // The dialog has its own Cancel: say which one this is.
            aria-label="Cancel Select by name"
            onClick={s.onCancel}
          >
            Cancel
          </Button>
        ) : (
          <Button
            type="submit"
            size="sm"
            variant="secondary"
            disabled={!ready || !phrase || disabled}
          >
            <SquareDashedMousePointerIcon className="size-3.5" />
            Select
          </Button>
        )}
      </form>
      {running ? (
        <p
          className="flex items-center gap-1.5 text-xs text-muted-foreground"
          role="status"
        >
          <Spinner className="size-3.5" />
          {s.running}
        </p>
      ) : null}
      {s.model && !s.model.ready ? (
        <div className="flex flex-col gap-1.5">
          <p className="text-2xs text-muted-foreground">
            Select by name needs a model that finds what you name. It downloads
            once.
          </p>
          <ControlModelDownloads
            models={[s.model]}
            busyIds={s.modelBusy ? [s.model.id] : []}
            onInstall={s.onInstallModel}
          />
        </div>
      ) : null}
      {!running && s.note?.kind === "not-found" ? (
        <p className="text-xs text-muted-foreground" role="status">
          {s.note.message}
        </p>
      ) : null}
      {!running && s.note?.kind === "error" ? (
        <HostErrorDetails
          error={explainError(s.note.message, "Couldn't select by name")}
        />
      ) : null}
      {lost ? (
        <p className="text-xs text-muted-foreground" role="status">
          The selection couldn&apos;t be loaded. Try Select again, or paint it.
        </p>
      ) : null}
    </section>
  )
}

/** The editor's content, mounted afresh each time it opens. */
function MaskEditor({
  src,
  maskSrc,
  outpaint: initialOutpaint,
  onApply,
  onOpenChange,
  selectByName,
}: Omit<MaskEditorDialogProps, "open" | "src"> & { src: string }) {
  const canvasRef = useRef<HTMLCanvasElement>(null)
  const last = useRef<Point | null>(null)
  const [natural, setNatural] = useState<{
    width: number
    height: number
  } | null>(null)
  const [tool, setTool] = useState<"brush" | "eraser">("brush")
  const [brush, setBrush] = useState(BRUSH_DEFAULT)
  const [outpaint, setOutpaint] = useState<Outpaint>(() =>
    clampOutpaint(initialOutpaint)
  )
  // The mask was touched (painted, erased, cleared, inverted) since it opened.
  const [changed, setChanged] = useState(false)
  const [painted, setPainted] = useState(false)
  const [maskLost, setMaskLost] = useState(false)
  const [busy, setBusy] = useState(false)

  const canvasSize = natural
    ? maskCanvasSize(natural.width, natural.height)
    : null
  const canvasWidth = canvasSize?.width ?? 0
  const canvasHeight = canvasSize?.height ?? 0

  // Size the canvas to the image, and put back the mask painted before.
  useEffect(() => {
    const canvas = canvasRef.current
    if (!canvas || canvasWidth === 0 || canvasHeight === 0) return
    canvas.width = canvasWidth
    canvas.height = canvasHeight
    if (!maskSrc) return
    let cancelled = false
    const img = new Image()
    // The asset protocol allows the app's origin, so the canvas stays readable.
    img.crossOrigin = "anonymous"
    img.onload = () => {
      if (cancelled) return
      const ctx = canvas.getContext("2d")
      if (!ctx) return
      try {
        ctx.drawImage(img, 0, 0, canvas.width, canvas.height)
        const data = ctx.getImageData(0, 0, canvas.width, canvas.height)
        greyToPaint(data.data, PAINT_COLOR)
        ctx.putImageData(data, 0, 0)
        setPainted(hasPaint(data.data))
      } catch {
        ctx.clearRect(0, 0, canvas.width, canvas.height)
        setMaskLost(true)
      }
    }
    img.onerror = () => {
      if (!cancelled) setMaskLost(true)
    }
    img.src = maskSrc
    return () => {
      cancelled = true
    }
  }, [canvasWidth, canvasHeight, maskSrc])

  const [selectionLost, setSelectionLost] = useState(false)
  const selectionSrc = selectByName?.mask ?? null
  const takeSelection = selectByName?.onMaskTaken

  // Add a mask Select by name made to the strokes (it never wipes what is painted),
  // once the canvas is sized, then hand it back.
  useEffect(() => {
    const canvas = canvasRef.current
    if (!selectionSrc || !canvas || canvasWidth === 0 || canvasHeight === 0) {
      return
    }
    let cancelled = false
    const img = new Image()
    // The asset protocol allows the app's origin, so the canvas stays readable.
    img.crossOrigin = "anonymous"
    img.onload = () => {
      if (cancelled) return
      const ctx = canvas.getContext("2d")
      const scratch = document.createElement("canvas")
      scratch.width = canvas.width
      scratch.height = canvas.height
      const scratchCtx = scratch.getContext("2d")
      try {
        if (!ctx || !scratchCtx) throw new Error("no canvas")
        scratchCtx.drawImage(img, 0, 0, scratch.width, scratch.height)
        const grey = scratchCtx.getImageData(
          0,
          0,
          scratch.width,
          scratch.height
        )
        const data = ctx.getImageData(0, 0, canvas.width, canvas.height)
        addGreyToPaint(data.data, grey.data, PAINT_COLOR)
        ctx.putImageData(data, 0, 0)
        setChanged(true)
        setPainted(hasPaint(data.data))
        setSelectionLost(false)
      } catch {
        setSelectionLost(true)
      }
      takeSelection?.()
    }
    img.onerror = () => {
      if (cancelled) return
      setSelectionLost(true)
      takeSelection?.()
    }
    img.src = selectionSrc
    return () => {
      cancelled = true
    }
  }, [canvasWidth, canvasHeight, selectionSrc, takeSelection])

  const context = () => canvasRef.current?.getContext("2d") ?? null

  /** Where a pointer is on the canvas, in canvas pixels. */
  const pointOf = (e: ReactPointerEvent<HTMLCanvasElement>): Point => {
    const canvas = e.currentTarget
    const rect = canvas.getBoundingClientRect()
    return {
      x: ((e.clientX - rect.left) * canvas.width) / (rect.width || 1),
      y: ((e.clientY - rect.top) * canvas.height) / (rect.height || 1),
    }
  }

  const stroke = (from: Point, to: Point) => {
    const canvas = canvasRef.current
    const ctx = context()
    if (!canvas || !ctx) return
    ctx.globalCompositeOperation =
      tool === "eraser" ? "destination-out" : "source-over"
    ctx.strokeStyle = `rgb(${PAINT_COLOR.join(" ")})`
    ctx.lineWidth = Math.max(
      1,
      (brush / 100) * Math.max(canvas.width, canvas.height)
    )
    ctx.lineCap = "round"
    ctx.lineJoin = "round"
    ctx.beginPath()
    ctx.moveTo(from.x, from.y)
    // A click with no move still leaves a dot.
    ctx.lineTo(to.x + (from.x === to.x && from.y === to.y ? 0.01 : 0), to.y)
    ctx.stroke()
    ctx.globalCompositeOperation = "source-over"
    setChanged(true)
    if (tool === "brush") setPainted(true)
  }

  const onPointerDown = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    if (e.button !== 0) return
    e.currentTarget.setPointerCapture?.(e.pointerId)
    const p = pointOf(e)
    last.current = p
    stroke(p, p)
  }

  const onPointerMove = (e: ReactPointerEvent<HTMLCanvasElement>) => {
    const from = last.current
    if (!from) return
    const p = pointOf(e)
    stroke(from, p)
    last.current = p
  }

  const endStroke = () => {
    last.current = null
    // An eraser stroke may have cleared the last of the paint.
    const canvas = canvasRef.current
    const ctx = context()
    if (tool === "eraser" && canvas && ctx) {
      setPainted(
        hasPaint(ctx.getImageData(0, 0, canvas.width, canvas.height).data)
      )
    }
  }

  const clear = () => {
    const canvas = canvasRef.current
    context()?.clearRect(0, 0, canvas?.width ?? 0, canvas?.height ?? 0)
    setChanged(true)
    setPainted(false)
  }

  const invert = () => {
    const canvas = canvasRef.current
    const ctx = context()
    if (!canvas || !ctx) return
    const data = ctx.getImageData(0, 0, canvas.width, canvas.height)
    invertPaint(data.data, PAINT_COLOR)
    ctx.putImageData(data, 0, 0)
    setChanged(true)
    setPainted(hasPaint(data.data))
  }

  const apply = async () => {
    const canvas = canvasRef.current
    let mask: Uint8Array | null | undefined
    if (changed && canvas) {
      const data = context()?.getImageData(0, 0, canvas.width, canvas.height)
      if (data && hasPaint(data.data)) {
        mask = await canvasPng(
          paintToGrey(data.data),
          canvas.width,
          canvas.height
        )
        // Painted, but not readable: never send "no mask" in its place.
        if (!mask) throw new Error("mask not encoded")
      } else {
        mask = null
      }
    }
    onApply({
      ...(mask === undefined ? {} : { mask }),
      outpaint: outpaintGrows(outpaint) ? outpaint : null,
      imageSize: natural,
    })
    onOpenChange(false)
  }

  const grown = natural
    ? outpaintedSize(natural.width, natural.height, outpaint)
    : null
  const share = (part: number, whole: number) => `${(part / whole) * 100}%`

  return (
    <>
      <DialogHeader>
        <DialogTitle>Inpaint and outpaint</DialogTitle>
        <DialogDescription>
          Paint over the part of the picture to change, or select it by name;
          the rest stays as it is. To make the picture bigger, extend the canvas
          on any side.
        </DialogDescription>
      </DialogHeader>
      <DialogPanel className="flex flex-col gap-4">
        {/* eslint-disable-next-line @next/next/no-img-element -- only reads the picture's size */}
        <img
          src={src}
          alt=""
          className="hidden"
          onLoad={(e) => {
            const im = e.currentTarget
            if (im.naturalWidth > 0 && im.naturalHeight > 0) {
              setNatural({ width: im.naturalWidth, height: im.naturalHeight })
            }
          }}
        />
        {natural && grown ? (
          <div
            className="relative mx-auto overflow-hidden rounded-lg border border-dashed border-border bg-muted/60"
            style={{
              aspectRatio: `${grown.width} / ${grown.height}`,
              width: `min(100%, calc(50vh * ${grown.width / grown.height}))`,
            }}
            data-testid="mask-editor-canvas-frame"
          >
            <div
              className="absolute"
              style={{
                left: share(outpaint.left, grown.width),
                top: share(outpaint.top, grown.height),
                width: share(natural.width, grown.width),
                height: share(natural.height, grown.height),
              }}
            >
              {/* eslint-disable-next-line @next/next/no-img-element */}
              <img
                src={src}
                alt="Start from this"
                draggable={false}
                className="size-full select-none"
              />
              <canvas
                ref={canvasRef}
                aria-label="Mask: paint over the part to change"
                className="absolute inset-0 size-full cursor-crosshair touch-none opacity-60"
                onPointerDown={onPointerDown}
                onPointerMove={onPointerMove}
                onPointerUp={endStroke}
                onPointerCancel={endStroke}
              />
            </div>
          </div>
        ) : (
          <p className="text-xs text-muted-foreground" role="status">
            Loading the picture…
          </p>
        )}
        {maskLost ? (
          <p className="text-xs text-muted-foreground" role="status">
            The mask painted before couldn&apos;t be loaded. Paint it again, or
            apply to keep it as it was.
          </p>
        ) : null}

        <div className="flex flex-wrap items-center gap-1.5">
          <Toggle
            size="sm"
            variant="outline"
            aria-label="Brush"
            pressed={tool === "brush"}
            onPressedChange={(pressed) => {
              if (pressed) setTool("brush")
            }}
          >
            <BrushIcon />
            Brush
          </Toggle>
          <Toggle
            size="sm"
            variant="outline"
            aria-label="Eraser"
            pressed={tool === "eraser"}
            onPressedChange={(pressed) => {
              if (pressed) setTool("eraser")
            }}
          >
            <EraserIcon />
            Eraser
          </Toggle>
          <WithTooltip label="Swap what is painted and what is not">
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={invert}
              disabled={!natural}
            >
              <FlipHorizontal2Icon className="size-3.5" />
              Invert
            </Button>
          </WithTooltip>
          <Button
            type="button"
            size="sm"
            variant="ghost"
            onClick={clear}
            disabled={!painted}
          >
            <Trash2Icon className="size-3.5" />
            Clear
          </Button>
        </div>
        <SliderRow
          label="Brush size"
          value={brush}
          display={`${brush}%`}
          min={BRUSH_MIN}
          max={BRUSH_MAX}
          step={1}
          onChange={setBrush}
        />
        {selectByName ? (
          <SelectByNameField
            selectByName={selectByName}
            disabled={!natural}
            lost={selectionLost}
          />
        ) : null}

        <fieldset className="flex flex-col gap-3 border-t border-border/60 pt-3">
          <legend className="sr-only">Extend the canvas</legend>
          <p className="text-xs font-medium">Extend the canvas</p>
          <div className="grid gap-3 sm:grid-cols-2">
            {OUTPAINT_SIDES.map((side) => (
              <SliderRow
                key={side}
                label={`Extend ${SIDE_LABEL[side].toLowerCase()}`}
                value={outpaint[side]}
                display={`${outpaint[side]} px`}
                min={0}
                max={OUTPAINT_PAD_MAX}
                step={OUTPAINT_PAD_STEP}
                onChange={(n) =>
                  setOutpaint((o) => clampOutpaint({ ...o, [side]: n }))
                }
              />
            ))}
          </div>
          <SliderRow
            label="Feathering"
            value={outpaint.feathering}
            display={`${outpaint.feathering} px`}
            min={0}
            max={OUTPAINT_FEATHER_MAX}
            step={OUTPAINT_FEATHER_STEP}
            onChange={(n) =>
              setOutpaint((o) => clampOutpaint({ ...o, feathering: n }))
            }
          />
          <p className="text-2xs text-muted-foreground">
            Feathering fades the new border into the picture, so the seam
            doesn&apos;t show.
          </p>
          <div className="flex flex-col gap-2">
            <span className="text-2xs font-medium text-muted-foreground">
              Edge fill
            </span>
            <div
              role="group"
              aria-label="Edge fill"
              className="grid grid-cols-2 gap-1"
            >
              {OUTPAINT_EDGE_FILLS.map((fill) => {
                const selected = fill === outpaint.edgeFill
                return (
                  <button
                    key={fill}
                    type="button"
                    aria-pressed={selected}
                    onClick={() =>
                      setOutpaint((o) =>
                        clampOutpaint({ ...o, edgeFill: fill })
                      )
                    }
                    className={cn(
                      "rounded-md py-1.5 text-xs transition-colors",
                      selected
                        ? "bg-primary text-primary-foreground"
                        : "bg-muted/45 text-muted-foreground hover:bg-muted/70 hover:text-foreground"
                    )}
                  >
                    {OUTPAINT_EDGE_FILL_LABEL[fill]}
                  </button>
                )
              })}
            </div>
            <p className="text-2xs text-muted-foreground">
              {outpaint.edgeFill === "plain"
                ? "The new border starts as flat grey, so the model paints it from scratch."
                : "The new border starts as the picture's edge mirrored, so it blends in more easily."}
            </p>
          </div>
        </fieldset>
      </DialogPanel>
      <DialogFooter>
        <DialogClose render={<Button variant="outline" />}>Cancel</DialogClose>
        <Button
          type="button"
          disabled={busy}
          onClick={() => {
            setBusy(true)
            apply()
              .catch(() =>
                notifyError(
                  "The mask couldn't be read from the editor. Try painting it again.",
                  "Couldn't apply the mask",
                  "inpaint-mask"
                )
              )
              .finally(() => setBusy(false))
          }}
        >
          Apply
        </Button>
      </DialogFooter>
    </>
  )
}

/**
 * The inpaint mask editor: paint (brush, eraser, size, clear, invert) over the
 * start image the part the next Generate repaints, or name it (Select by name,
 * when offered) and keep painting on what the model found, and extend its canvas
 * on any side with feathering (outpaint). Apply hands both back; the store saves
 * the mask and sends them with the Vary.
 */
export function MaskEditorDialog({
  open,
  onOpenChange,
  src,
  ...editor
}: MaskEditorDialogProps) {
  // Keep showing the last picture while the dialog animates closed, and start
  // the editor afresh each time it opens.
  const [prevOpen, setPrevOpen] = useState(open)
  const [opens, setOpens] = useState(0)
  const [shown, setShown] = useState(src)
  if (open !== prevOpen) {
    setPrevOpen(open)
    if (open) setOpens((n) => n + 1)
  }
  if (open && src !== shown) setShown(src)

  return (
    <Dialog open={open && src !== null} onOpenChange={onOpenChange}>
      <DialogPopup className="sm:max-w-2xl">
        {shown ? (
          <MaskEditor
            key={`${opens}:${shown}`}
            src={shown}
            onOpenChange={onOpenChange}
            {...editor}
          />
        ) : null}
      </DialogPopup>
    </Dialog>
  )
}
