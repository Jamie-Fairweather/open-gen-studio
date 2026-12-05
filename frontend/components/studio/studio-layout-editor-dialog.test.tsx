import { beforeEach, describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({ gallerySrc: (p: string) => `asset://${p}` })
})

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => {
    const actual =
      await importOriginal<
        typeof import("@/components/studio/slices/session-persist")
      >()
    return {
      ...actual,
      bindSessionPersist: vi.fn(),
      schedulePersistImageSession: vi.fn(),
    }
  }
)

// The dialog's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

import { useStudioStore } from "@/components/studio/store"
import { schedulePersistImageSession } from "@/components/studio/slices/session-persist"
import type { BlueprintDetail } from "@/lib/host"
import type { LayoutBox } from "@/lib/layout"
import { StudioLayoutEditorDialog } from "./studio-layout-editor-dialog"

const CAR: LayoutBox = {
  x: 0.1,
  y: 0.5,
  width: 0.4,
  height: 0.25,
  label: "a red car",
}

/** The Image tab on a Blueprint of `arch`, with the editor open over `CAR`. */
function onBlueprint(arch: string) {
  useStudioStore.setState({
    studioTab: "image",
    blueprints: [{ id: "bp", name: "BP", category: "image", arch } as never],
    selectedId: "bp",
    detail: { id: "bp", arch, controls: [] } as unknown as BlueprintDetail,
    controlValues: { width: 1344, height: 768 },
    layoutBoxes: [CAR],
    layoutEditorOpen: true,
    startImage: null,
  })
}

describe("StudioLayoutEditorDialog", () => {
  beforeEach(() => vi.mocked(schedulePersistImageSession).mockClear())

  it("edits the store's boxes on a canvas of the image's shape, and Apply saves them", async () => {
    onBlueprint("flux3")
    render(<StudioLayoutEditorDialog />)
    await screen.findByRole("dialog", { name: "Layout" })
    expect(screen.getByTestId("layout-canvas")).toHaveStyle({
      aspectRatio: "1344 / 768",
    })

    const label = screen.getByRole("textbox", { name: "Box 1 label" })
    await userEvent.clear(label)
    await userEvent.type(label, "a blue van")
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))

    const { layoutBoxes, layoutEditorOpen } = useStudioStore.getState()
    expect(layoutEditorOpen).toBe(false)
    expect(layoutBoxes).toEqual([{ ...CAR, label: "a blue van" }])
    // Saved with the session.
    expect(schedulePersistImageSession).toHaveBeenCalled()
  })

  it("draws over the start image of a Vary or an edit, not over an outpaint", async () => {
    onBlueprint("flux3")
    useStudioStore.setState({
      startImage: {
        path: "C:/gallery/street.png",
        sourceId: "g1",
        fitted: true,
      },
    })
    const r = render(<StudioLayoutEditorDialog />)
    await screen.findByRole("dialog", { name: "Layout" })
    expect(
      document.querySelector('img[src="asset://C:/gallery/street.png"]')
    ).toBeTruthy()
    r.unmount()

    useStudioStore.setState({
      startImage: {
        path: "C:/gallery/street.png",
        sourceId: "g1",
        fitted: true,
        outpaint: { left: 256, top: 0, right: 0, bottom: 0 },
      },
    })
    render(<StudioLayoutEditorDialog />)
    await screen.findByRole("dialog", { name: "Layout" })
    expect(document.querySelector("img")).toBeNull()
  })

  it("stays shut on a Blueprint that reads no layout", () => {
    onBlueprint("sdxl")
    render(<StudioLayoutEditorDialog />)
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument()
  })
})
