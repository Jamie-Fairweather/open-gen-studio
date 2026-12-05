"use client"

import { Trash2Icon } from "lucide-react"
import {
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react"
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
import {
  LAYOUT_BOXES_MAX,
  LAYOUT_LABEL_MAX_CHARS,
  LAYOUT_NUDGE,
  boxFromDrag,
  growBox,
  moveBox,
  resizeBox,
  type LayoutBox,
  type LayoutCorner,
  type LayoutPoint,
} from "@/lib/layout"
import { cn } from "@/lib/utils"

type LayoutEditorDialogProps = {
  /** The editor is open. */
  open: boolean
  onOpenChange: (open: boolean) => void
  /** The boxes set before, to keep editing. */
  boxes: readonly LayoutBox[]
  /** The finished image's size: the canvas takes its shape. */
  width: number
  height: number
  /**
   * A picture to draw over (the start image of a Vary or an edit), as the
   * webview loads it; null draws on a blank canvas.
   */
  backgroundSrc?: string | null
  /** Keep the boxes (the editor closes itself). */
  onApply: (boxes: LayoutBox[]) => void
}

/** The corners a box is resized by, and where each sits. */
const CORNERS: readonly { corner: LayoutCorner; className: string }[] = [
  { corner: "nw", className: "-top-1.5 -left-1.5 cursor-nwse-resize" },
  { corner: "ne", className: "-top-1.5 -right-1.5 cursor-nesw-resize" },
  { corner: "sw", className: "-bottom-1.5 -left-1.5 cursor-nesw-resize" },
  { corner: "se", className: "-right-1.5 -bottom-1.5 cursor-nwse-resize" },
]

/** What a pointer held down on the canvas is doing. */
type Drag =
  | { kind: "draw"; from: LayoutPoint; to: LayoutPoint }
  | { kind: "move"; index: number; from: LayoutPoint; start: LayoutBox }
  | { kind: "resize"; index: number; corner: LayoutCorner; start: LayoutBox }

/** A share of a side as a CSS length. */
function pct(share: number): string {
  return `${share * 100}%`
}

/** What a box is called to people: its number, and its label when it has one. */
function boxName(index: number, box: LayoutBox): string {
  const label = box.label.trim()
  return label ? `Box ${index + 1}: ${label}` : `Box ${index + 1}, no label`
}

function LayoutEditor({
  boxes: initial,
  width,
  height,
  backgroundSrc = null,
  onApply,
  onOpenChange,
}: Omit<LayoutEditorDialogProps, "open">) {
  const [boxes, setBoxes] = useState<LayoutBox[]>(() => [...initial])
  const [selected, setSelected] = useState<number | null>(null)
  const [drag, setDrag] = useState<Drag | null>(null)
  const surfaceRef = useRef<HTMLDivElement>(null)
  const labelRefs = useRef<(HTMLInputElement | null)[]>([])
  const full = boxes.length >= LAYOUT_BOXES_MAX

  // Where a pointer is on the canvas, as shares of its width and height.
  const pointOf = (e: { clientX: number; clientY: number }): LayoutPoint => {
    const rect = surfaceRef.current?.getBoundingClientRect()
    if (!rect || rect.width <= 0 || rect.height <= 0) return { x: 0, y: 0 }
    return {
      x: (e.clientX - rect.left) / rect.width,
      y: (e.clientY - rect.top) / rect.height,
    }
  }

  const replace = (index: number, box: LayoutBox) =>
    setBoxes((prev) => prev.map((b, i) => (i === index ? box : b)))

  const remove = (index: number) => {
    setBoxes((prev) => prev.filter((_, i) => i !== index))
    setSelected(null)
  }

  const onPointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return
    const target = e.target as HTMLElement
    const corner = target.closest<HTMLElement>("[data-corner]")
    const boxEl = target.closest<HTMLElement>("[data-box]")
    const index = boxEl ? Number(boxEl.dataset.box) : null
    const point = pointOf(e)
    e.currentTarget.setPointerCapture?.(e.pointerId)
    if (index !== null && boxes[index]) {
      setSelected(index)
      setDrag(
        corner
          ? {
              kind: "resize",
              index,
              corner: corner.dataset.corner as LayoutCorner,
              start: boxes[index],
            }
          : { kind: "move", index, from: point, start: boxes[index] }
      )
      return
    }
    // A box is focused (for its keys) only by a click on it; drawing starts
    // on the bare canvas, unless every box is used.
    setSelected(null)
    if (!full) setDrag({ kind: "draw", from: point, to: point })
  }

  const onPointerMove = (e: ReactPointerEvent<HTMLDivElement>) => {
    if (!drag) return
    const point = pointOf(e)
    if (drag.kind === "draw") {
      setDrag({ ...drag, to: point })
    } else if (drag.kind === "move") {
      replace(
        drag.index,
        moveBox(drag.start, point.x - drag.from.x, point.y - drag.from.y)
      )
    } else {
      replace(drag.index, resizeBox(drag.start, drag.corner, point))
    }
  }

  const endDrag = () => {
    if (drag?.kind === "draw") {
      const box = boxFromDrag(drag.from, drag.to)
      if (box && !full) {
        const index = boxes.length
        setBoxes([...boxes, box])
        setSelected(index)
        // Say what goes in it next. The input mounts with this render.
        requestAnimationFrame(() => labelRefs.current[index]?.focus())
      }
    }
    setDrag(null)
  }

  // Arrow keys move the box, Shift+arrows resize it, Delete removes it.
  const onBoxKeyDown = (index: number, e: ReactKeyboardEvent) => {
    const box = boxes[index]
    if (!box) return
    if (e.key === "Delete" || e.key === "Backspace") {
      e.preventDefault()
      remove(index)
      return
    }
    const step: Record<string, [number, number]> = {
      ArrowLeft: [-LAYOUT_NUDGE, 0],
      ArrowRight: [LAYOUT_NUDGE, 0],
      ArrowUp: [0, -LAYOUT_NUDGE],
      ArrowDown: [0, LAYOUT_NUDGE],
    }
    const delta = step[e.key]
    if (!delta) return
    e.preventDefault()
    replace(
      index,
      e.shiftKey
        ? growBox(box, delta[0], delta[1])
        : moveBox(box, delta[0], delta[1])
    )
  }

  const drawn = drag?.kind === "draw" ? boxFromDrag(drag.from, drag.to) : null
  const unlabelled = boxes.filter((b) => !b.label.trim()).length

  return (
    <>
      <DialogHeader>
        <DialogTitle>Layout</DialogTitle>
        <DialogDescription>
          Drag on the canvas to draw a box, then say what goes in it. Drag a box
          to move it, or a corner to resize it. Draw the background first and
          the foreground last.
        </DialogDescription>
      </DialogHeader>
      <DialogPanel className="flex flex-col gap-4">
        {/* The drawing surface takes the pointer; every box on it is a button with keys of its own. */}
        <div
          ref={surfaceRef}
          data-testid="layout-canvas"
          className={cn(
            "relative mx-auto touch-none overflow-hidden rounded-lg border border-dashed border-border bg-muted/60 select-none",
            full ? "cursor-default" : "cursor-crosshair"
          )}
          style={{
            aspectRatio: `${width} / ${height}`,
            width: `min(100%, calc(min(50vh, 28rem) * ${width / height}))`,
          }}
          onPointerDown={onPointerDown}
          onPointerMove={onPointerMove}
          onPointerUp={endDrag}
          onPointerCancel={endDrag}
        >
          {backgroundSrc ? (
            // eslint-disable-next-line @next/next/no-img-element -- a local picture under the boxes
            <img
              src={backgroundSrc}
              alt=""
              draggable={false}
              className="pointer-events-none absolute inset-0 size-full object-cover opacity-50"
            />
          ) : null}
          {boxes.map((box, i) => (
            <button
              // Boxes have no ids: their place in the list is what they are.
              key={i}
              type="button"
              data-box={i}
              aria-label={boxName(i, box)}
              aria-pressed={selected === i}
              aria-keyshortcuts="ArrowLeft ArrowRight ArrowUp ArrowDown Shift+ArrowLeft Shift+ArrowRight Shift+ArrowUp Shift+ArrowDown Delete"
              onFocus={() => setSelected(i)}
              onKeyDown={(e) => onBoxKeyDown(i, e)}
              className={cn(
                "absolute cursor-move rounded-sm border-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-ring",
                selected === i
                  ? "border-primary bg-primary/20"
                  : "border-primary/70 bg-primary/10"
              )}
              style={{
                left: pct(box.x),
                top: pct(box.y),
                width: pct(box.width),
                height: pct(box.height),
              }}
            >
              <span className="absolute top-0 left-0 max-w-full truncate rounded-br-sm bg-primary px-1 text-3xs font-medium text-primary-foreground">
                {i + 1}
                {box.label.trim() ? ` ${box.label.trim()}` : ""}
              </span>
              {selected === i
                ? CORNERS.map(({ corner, className }) => (
                    <span
                      key={corner}
                      data-corner={corner}
                      aria-hidden
                      className={cn(
                        "absolute size-3 rounded-full border-2 border-primary bg-background",
                        className
                      )}
                    />
                  ))
                : null}
            </button>
          ))}
          {drawn ? (
            <div
              aria-hidden
              className="pointer-events-none absolute rounded-sm border-2 border-dashed border-primary bg-primary/10"
              style={{
                left: pct(drawn.x),
                top: pct(drawn.y),
                width: pct(drawn.width),
                height: pct(drawn.height),
              }}
            />
          ) : null}
        </div>

        {boxes.length === 0 ? (
          <p className="text-xs text-muted-foreground">
            No boxes yet. The prompt still says what the whole picture is.
          </p>
        ) : (
          <ol className="flex flex-col gap-1.5" aria-label="Boxes">
            {boxes.map((box, i) => (
              <li key={i} className="flex items-center gap-2">
                <span
                  className={cn(
                    "flex size-6 shrink-0 items-center justify-center rounded-md text-xs font-medium tabular-nums",
                    selected === i
                      ? "bg-primary text-primary-foreground"
                      : "bg-muted text-muted-foreground"
                  )}
                  aria-hidden
                >
                  {i + 1}
                </span>
                <Input
                  ref={(el: HTMLInputElement | null) => {
                    labelRefs.current[i] = el
                  }}
                  aria-label={`Box ${i + 1} label`}
                  placeholder="What goes here, like “a red car”"
                  value={box.label}
                  maxLength={LAYOUT_LABEL_MAX_CHARS}
                  onFocus={() => setSelected(i)}
                  onChange={(e) =>
                    replace(i, { ...box, label: e.target.value })
                  }
                  size="sm"
                  className="min-w-0 flex-1"
                />
                <Button
                  type="button"
                  size="icon-sm"
                  variant="ghost"
                  aria-label={`Delete box ${i + 1}`}
                  onClick={() => remove(i)}
                >
                  <Trash2Icon className="size-3.5" />
                </Button>
              </li>
            ))}
          </ol>
        )}
        <p className="text-2xs text-muted-foreground" role="status">
          {boxes.length} of {LAYOUT_BOXES_MAX} boxes.
          {full ? " That's the most a layout takes." : ""}
          {unlabelled > 0
            ? ` ${unlabelled === 1 ? "A box" : `${unlabelled} boxes`} with no label ${unlabelled === 1 ? "is" : "are"} left out.`
            : ""}{" "}
          Your prompt can name box 1 as{" "}
          <code className="font-mono text-foreground">{"<obj_1>"}</code>.
        </p>
      </DialogPanel>
      <DialogFooter>
        <Button
          type="button"
          variant="ghost"
          className="sm:me-auto"
          disabled={boxes.length === 0}
          onClick={() => {
            setBoxes([])
            setSelected(null)
          }}
        >
          Clear all
        </Button>
        <DialogClose render={<Button variant="outline" />}>Cancel</DialogClose>
        <Button
          type="button"
          onClick={() => {
            onApply(boxes)
            onOpenChange(false)
          }}
        >
          Apply
        </Button>
      </DialogFooter>
    </>
  )
}

/**
 * The layout editor: draw boxes on a canvas of the finished image's shape,
 * move, resize, label and delete them. Apply hands them back; Generate places
 * each labelled box's thing where it was drawn (on Blueprints that read a
 * layout).
 */
export function LayoutEditorDialog({
  open,
  onOpenChange,
  ...editor
}: LayoutEditorDialogProps) {
  // Start the editor afresh from the saved boxes each time it opens.
  const [prevOpen, setPrevOpen] = useState(open)
  const [opens, setOpens] = useState(0)
  if (open !== prevOpen) {
    setPrevOpen(open)
    if (open) setOpens((n) => n + 1)
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogPopup className="sm:max-w-2xl">
        <LayoutEditor key={opens} onOpenChange={onOpenChange} {...editor} />
      </DialogPopup>
    </Dialog>
  )
}
