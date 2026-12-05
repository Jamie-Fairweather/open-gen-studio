/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"
import { LAYOUT_BOXES_MAX, type LayoutBox } from "@/lib/layout"
import { LayoutEditorDialog } from "./layout-editor-dialog"

// The panel's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

const CAR: LayoutBox = {
  x: 0.1,
  y: 0.5,
  width: 0.4,
  height: 0.25,
  label: "a red car",
}

function renderEditor(
  props: Partial<Parameters<typeof LayoutEditorDialog>[0]> = {}
) {
  const onApply = vi.fn()
  const onOpenChange = vi.fn()
  const utils = render(
    <LayoutEditorDialog
      open
      onOpenChange={onOpenChange}
      boxes={[]}
      width={2000}
      height={1000}
      onApply={onApply}
      {...props}
    />
  )
  return { ...utils, onApply, onOpenChange }
}

/**
 * The canvas, laid out at 200 x 100 pixels (jsdom lays out nothing), so a
 * pointer at (20, 50) is at a tenth of its width and half its height.
 */
async function canvas() {
  await screen.findByRole("dialog", { name: "Layout" })
  const el = screen.getByTestId("layout-canvas")
  vi.spyOn(el, "getBoundingClientRect").mockReturnValue({
    left: 0,
    top: 0,
    right: 200,
    bottom: 100,
    width: 200,
    height: 100,
    x: 0,
    y: 0,
    toJSON: () => ({}),
  })
  return el
}

/** Drag from one point on `el` to another, in canvas pixels. */
function drag(
  el: Element,
  from: [number, number],
  to: [number, number],
  target: Element = el
) {
  fireEvent.pointerDown(target, {
    clientX: from[0],
    clientY: from[1],
    pointerId: 1,
  })
  fireEvent.pointerMove(el, { clientX: to[0], clientY: to[1], pointerId: 1 })
  fireEvent.pointerUp(el, { pointerId: 1 })
}

describe("LayoutEditorDialog", () => {
  it("draws a box where the pointer drags, asks for its label and hands it back", async () => {
    const { onApply, onOpenChange } = renderEditor()
    const el = await canvas()
    expect(el).toHaveStyle({ aspectRatio: "2000 / 1000" })
    expect(screen.getByText(/No boxes yet/)).toBeInTheDocument()

    drag(el, [100, 80], [20, 50])
    const label = screen.getByRole("textbox", { name: "Box 1 label" })
    await waitFor(() => expect(label).toHaveFocus())
    expect(screen.getByText(/A box with no label is left out/)).toBeVisible()
    await userEvent.type(label, "a red car")
    expect(
      screen.getByRole("button", { name: "Box 1: a red car" })
    ).toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply).toHaveBeenCalledWith([
      { x: 0.1, y: 0.5, width: 0.4, height: 0.3, label: "a red car" },
    ])
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it("draws nothing for a click on the bare canvas", async () => {
    renderEditor()
    const el = await canvas()
    drag(el, [50, 50], [50, 50])
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument()
  })

  it("moves a box by dragging it and resizes it by a corner", async () => {
    const { onApply } = renderEditor({ boxes: [CAR] })
    const el = await canvas()
    const box = screen.getByRole("button", { name: "Box 1: a red car" })

    // Half a box right and up a tenth.
    drag(el, [40, 60], [60, 50], box)
    expect(box).toHaveAttribute("aria-pressed", "true")
    expect(box).toHaveStyle({ left: "20%", top: "40%" })

    // The bottom-right corner, out to the canvas's edge.
    const corner = box.querySelector('[data-corner="se"]')!
    drag(el, [120, 65], [250, 90], corner)
    expect(box).toHaveStyle({ width: "80%", height: "50%" })

    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply).toHaveBeenCalledWith([
      { x: 0.2, y: 0.4, width: 0.8, height: 0.5, label: "a red car" },
    ])
  })

  it("moves with the arrow keys, grows with Shift and deletes with Delete", async () => {
    const { onApply } = renderEditor({
      boxes: [CAR, { ...CAR, label: "a dog" }],
    })
    await canvas()
    const box = screen.getByRole("button", { name: "Box 1: a red car" })
    box.focus()
    await userEvent.keyboard("{ArrowRight}{ArrowDown}")
    await userEvent.keyboard("{Shift>}{ArrowLeft}{/Shift}")
    expect(box).toHaveStyle({ left: "11%", top: "51%", width: "39%" })

    screen.getByRole("button", { name: "Box 2: a dog" }).focus()
    await userEvent.keyboard("{Delete}")
    expect(
      screen.queryByRole("button", { name: "Box 2: a dog" })
    ).not.toBeInTheDocument()

    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply).toHaveBeenCalledWith([
      { x: 0.11, y: 0.51, width: 0.39, height: 0.25, label: "a red car" },
    ])
  })

  it("deletes a box from its row, and clears them all", async () => {
    const { onApply } = renderEditor({
      boxes: [CAR, { ...CAR, label: "a dog" }],
    })
    await canvas()
    await userEvent.click(screen.getByRole("button", { name: "Delete box 1" }))
    expect(screen.getByRole("textbox", { name: "Box 1 label" })).toHaveValue(
      "a dog"
    )
    await userEvent.click(screen.getByRole("button", { name: "Clear all" }))
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))
    expect(onApply).toHaveBeenCalledWith([])
  })

  it("draws no more boxes than a layout takes", async () => {
    const full = Array.from({ length: LAYOUT_BOXES_MAX }, (_, i) => ({
      ...CAR,
      label: `thing ${i + 1}`,
    }))
    renderEditor({ boxes: full })
    const el = await canvas()
    drag(el, [0, 0], [10, 10])
    expect(screen.getAllByRole("textbox")).toHaveLength(LAYOUT_BOXES_MAX)
    expect(
      screen.getByText(/That's the most a layout takes/)
    ).toBeInTheDocument()
  })

  it("keeps nothing on Cancel, and starts from the saved boxes when opened again", async () => {
    const { onApply, onOpenChange, rerender } = renderEditor({ boxes: [CAR] })
    await canvas()
    await userEvent.click(screen.getByRole("button", { name: "Delete box 1" }))
    await userEvent.click(screen.getByRole("button", { name: "Cancel" }))
    expect(onApply).not.toHaveBeenCalled()
    expect(onOpenChange).toHaveBeenCalledWith(false, expect.anything())

    const props = {
      onOpenChange,
      boxes: [CAR],
      width: 2000,
      height: 1000,
      onApply,
    }
    rerender(<LayoutEditorDialog open={false} {...props} />)
    rerender(<LayoutEditorDialog open {...props} />)
    expect(
      await screen.findByRole("textbox", { name: "Box 1 label" })
    ).toHaveValue("a red car")
  })

  it("draws over the start image when it has one", async () => {
    renderEditor({ backgroundSrc: "asset://start.png" })
    await canvas()
    expect(document.querySelector('img[src="asset://start.png"]')).toBeTruthy()
  })

  it("has no axe violations", async () => {
    renderEditor({ boxes: [CAR, { ...CAR, label: "" }] })
    await canvas()
    await expectNoAxeViolations()
  })
})
