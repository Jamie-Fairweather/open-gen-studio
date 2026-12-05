import { beforeEach, describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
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
    return { ...actual, bindSessionPersist: vi.fn() }
  }
)

// A range input stands in for the coss Slider, which jsdom can't drag.
vi.mock("@/components/ui/slider", () => ({
  Slider: ({
    onValueChange,
    "aria-label": label,
    value,
  }: {
    onValueChange?: (v: number[]) => void
    "aria-label"?: string
    value?: number[]
  }) => (
    <input
      type="range"
      aria-label={label}
      max={4096}
      value={value?.[0] ?? 0}
      onChange={(e) => onValueChange?.([Number(e.target.value)])}
    />
  ),
}))

// The dialog's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

import { useStudioStore } from "@/components/studio/store"
import { selectMaskByName } from "@/lib/host"
import type { StartImage } from "@/lib/vary"
import { makeControlModel } from "@/test/fixtures"
import { StudioMaskEditorDialog } from "./studio-mask-editor-dialog"

const start: StartImage = {
  path: "C:/gallery/fox.png",
  sourceId: "g1",
  fitted: true,
  maskPath: "C:/data/prompt-tools/upload_mask.png",
  outpaint: null,
}

describe("StudioMaskEditorDialog", () => {
  beforeEach(() => {
    useStudioStore.setState({ startImage: start, inpaintEditorOpen: true })
  })

  it("edits the store's start image, and Apply keeps its mask with the new outpaint", async () => {
    render(<StudioMaskEditorDialog />)
    await screen.findByRole("dialog", { name: "Inpaint and outpaint" })
    expect(document.querySelector("img.hidden")).toHaveAttribute(
      "src",
      "asset://C:/gallery/fox.png"
    )

    fireEvent.change(screen.getByLabelText("Extend right"), {
      target: { value: "256" },
    })
    await userEvent.click(screen.getByRole("button", { name: "Apply" }))

    const { startImage, inpaintEditorOpen } = useStudioStore.getState()
    expect(inpaintEditorOpen).toBe(false)
    // The mask wasn't touched, so the one painted before stays.
    expect(startImage?.maskPath).toBe(start.maskPath)
    expect(startImage?.outpaint).toMatchObject({ right: 256 })
  })

  it("opens nothing while there is no start image", () => {
    useStudioStore.setState({ startImage: null, inpaintEditorOpen: true })
    render(<StudioMaskEditorDialog />)
    expect(screen.queryByRole("dialog")).toBeNull()
  })
})

const MODEL = makeControlModel({
  id: "wevisone-vl-4b",
  name: "WeVisOne-VL 4B",
  kind: "segmentation",
  family: null,
  controlTypes: [],
  filename: null,
  ready: true,
})

describe("StudioMaskEditorDialog: Select by name", () => {
  beforeEach(() => {
    vi.mocked(selectMaskByName).mockClear()
    useStudioStore.setState({
      startImage: start,
      inpaintEditorOpen: true,
      controlModelsCatalog: [MODEL],
      selectMask: null,
      selectMaskNote: null,
      selectedMask: null,
    })
  })

  it("asks the host to select in the start image", async () => {
    render(<StudioMaskEditorDialog />)
    await screen.findByRole("dialog", { name: "Inpaint and outpaint" })
    // Nothing to select in until the picture has loaded.
    const sizer = document.querySelector("img.hidden") as HTMLImageElement
    Object.defineProperty(sizer, "naturalWidth", { value: 8 })
    Object.defineProperty(sizer, "naturalHeight", { value: 4 })
    fireEvent.load(sizer)
    await userEvent.type(
      screen.getByRole("textbox", { name: "Select by name" }),
      "the dog"
    )
    await userEvent.click(screen.getByRole("button", { name: /^Select$/ }))
    expect(selectMaskByName).toHaveBeenCalledWith(start.path, "the dog")
    expect(useStudioStore.getState().selectMask?.query).toBe("the dog")
  })

  it("offers the model's download while it isn't installed", async () => {
    const install = vi.fn(async () => {})
    useStudioStore.setState({
      controlModelsCatalog: [{ ...MODEL, ready: false }],
      beginControlModelInstall: install,
    })
    render(<StudioMaskEditorDialog />)
    await userEvent.click(
      await screen.findByRole("button", { name: "Download WeVisOne-VL 4B" })
    )
    expect(install).toHaveBeenCalledWith("wevisone-vl-4b")
  })

  it("lists the catalog when it opens before the catalog was listed", async () => {
    const load = vi.fn(async () => {})
    useStudioStore.setState({
      controlModelsCatalog: null,
      loadControlModels: load,
    })
    render(<StudioMaskEditorDialog />)
    await screen.findByRole("dialog", { name: "Inpaint and outpaint" })
    expect(load).toHaveBeenCalled()
  })

  it("lets go of a mask made for another picture", async () => {
    const take = vi.fn()
    useStudioStore.setState({
      selectedMask: {
        path: "C:/data/prompt-tools/upload_sel.png",
        imagePath: "C:/gallery/owl.png",
        query: "the owl",
      },
      takeSelectedMask: take,
    })
    render(<StudioMaskEditorDialog />)
    await screen.findByRole("dialog", { name: "Inpaint and outpaint" })
    expect(take).toHaveBeenCalled()
  })
})
