/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock()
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

import { useStudioStore } from "@/components/studio/store"
import { CHANGE_LIME } from "@/lib/chat/change-overlay"
import { pictureHandles } from "@/lib/chat/picture-handles"
import type { ChatMessageView, KeepUntouchedRecord } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeBlueprint,
  makeChatAsset,
  makeChatMessageView,
  makeGalleryItem,
} from "@/test/fixtures"
import { Message } from "./message"
import { CHANGE_LOST, imageHandOffs } from "./result-card"

const initial = useStudioStore.getState()

afterEach(() => {
  useStudioStore.setState(initial, true)
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function renderMessage(view: ChatMessageView) {
  return render(
    <main>
      <Message view={view} handles={pictureHandles([view])} />
    </main>
  )
}

/** An Edit's reply: its picture `g2` with `keepUntouched`, and (by default) its change mask. */
function editReply(
  keepUntouched: KeepUntouchedRecord | null,
  { mask = true }: { mask?: boolean } = {}
): ChatMessageView {
  const picture = makeChatAsset({
    idx: 0,
    galleryItem: makeGalleryItem({
      id: "g2",
      path: "C:/gallery/g2.png",
      metadataJson: JSON.stringify({ blueprintId: "klein", keepUntouched }),
    }),
  })
  const changeMask = makeChatAsset({
    idx: 1,
    role: "change_mask",
    galleryItem: null,
    path: "C:/chat/change_mask.png",
    metaJson: JSON.stringify({ galleryItemId: "g2" }),
  })
  return makeChatMessageView(
    { content: "Made the raincoat red." },
    mask ? [picture, changeMask] : [picture]
  )
}

/** An `Image` that loads (or fails) as soon as its src is set. */
function stubImage({ fail = false } = {}) {
  class FakeImage {
    onload: (() => void) | null = null
    onerror: (() => void) | null = null
    crossOrigin = ""
    naturalWidth = 4
    naturalHeight = 4
    set src(_src: string) {
      queueMicrotask(() => (fail ? this.onerror?.() : this.onload?.()))
    }
  }
  vi.stubGlobal("Image", FakeImage)
}

describe("result card", () => {
  it("shows how much an Edit changed on its chip", async () => {
    renderMessage(editReply({ applied: true, changedFraction: 0.14 }))
    expect(
      screen.getByText("Kept untouched areas · 14% changed")
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Show what changed" })
    ).toHaveAttribute("aria-pressed", "false")
    await expectNoAxeViolations()
  })

  it("shows why the pass skipped, with nothing to toggle", () => {
    renderMessage(
      editReply({ applied: false, skippedReason: "the picture moved" })
    )
    expect(
      screen.getByText("Didn't keep untouched areas · the picture moved")
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Show what changed" })
    ).not.toBeInTheDocument()
  })

  it("shows no chip on a picture no pass ran on, nor a toggle without a mask", () => {
    const { unmount } = renderMessage(editReply(null))
    expect(screen.queryByText(/untouched areas/)).not.toBeInTheDocument()
    unmount()
    renderMessage(
      editReply({ applied: true, changedFraction: 0.2 }, { mask: false })
    )
    expect(
      screen.getByText("Kept untouched areas · 20% changed")
    ).toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: "Show what changed" })
    ).not.toBeInTheDocument()
  })

  it("toggles the outline of what changed, drawn from the saved mask", async () => {
    stubImage()
    // A 4×4 mask whose middle 2×2 changed.
    const pixels = new Uint8ClampedArray(4 * 4 * 4)
    for (let y = 0; y < 4; y++) {
      for (let x = 0; x < 4; x++) {
        const v = x >= 1 && x <= 2 && y >= 1 && y <= 2 ? 255 : 0
        pixels.set([v, v, v, 255], (y * 4 + x) * 4)
      }
    }
    const ctx = {
      drawImage: vi.fn(),
      getImageData: vi.fn(() => ({ data: pixels })),
      putImageData: vi.fn(),
      clearRect: vi.fn(),
    }
    vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(
      ctx as unknown as CanvasRenderingContext2D
    )
    renderMessage(editReply({ applied: true, changedFraction: 0.14 }))
    const toggle = screen.getByRole("button", { name: "Show what changed" })
    expect(screen.queryByTestId("change-overlay")).not.toBeInTheDocument()

    await userEvent.click(toggle)
    expect(toggle).toHaveAttribute("aria-pressed", "true")
    const overlay = screen.getByTestId("change-overlay")
    // Over the picture, in the same box.
    expect(overlay.parentElement).toContainElement(
      screen.getByRole("img", { name: "Made in this chat" })
    )
    expect(overlay).toHaveAttribute("aria-hidden")
    await waitFor(() => expect(ctx.putImageData).toHaveBeenCalled())
    expect(Array.from(pixels.slice(20, 24))).toEqual([...CHANGE_LIME, 255])
    expect(Array.from(pixels.slice(0, 4))).toEqual([0, 0, 0, 0])
    await expectNoAxeViolations()

    await userEvent.click(toggle)
    expect(toggle).toHaveAttribute("aria-pressed", "false")
    expect(screen.queryByTestId("change-overlay")).not.toBeInTheDocument()
  })

  it("says so when the mask can't be drawn", async () => {
    stubImage({ fail: true })
    renderMessage(editReply({ applied: true, changedFraction: 0.14 }))
    await userEvent.click(
      screen.getByRole("button", { name: "Show what changed" })
    )
    expect(await screen.findByText(CHANGE_LOST)).toBeInTheDocument()
    expect(screen.queryByTestId("change-overlay")).not.toBeInTheDocument()
  })

  it("shows the placeholder, and no chip or hand-offs, for a deleted picture", () => {
    renderMessage(
      makeChatMessageView({}, [
        makeChatAsset({ galleryItem: null, deleted: true }),
      ])
    )
    expect(screen.getByText("This picture was deleted.")).toBeInTheDocument()
    expect(
      screen.queryByRole("group", { name: "Use in Image mode" })
    ).not.toBeInTheDocument()
    expect(screen.queryByText(/untouched areas/)).not.toBeInTheDocument()
  })

  it("hands the picture to Image mode through the Gallery's actions", async () => {
    const handlers = {
      handleReuseGallerySettings: vi.fn(),
      handleEditGalleryImage: vi.fn(),
      handleVaryGalleryImage: vi.fn(),
      handleInpaintGalleryImage: vi.fn(),
    }
    useStudioStore.setState({
      ...handlers,
      // The Image tab's Blueprint (z-image) can inpaint but not edit; klein made the
      // picture and can edit.
      blueprints: [
        makeBlueprint({ id: "zimg", arch: "z-image" }),
        makeBlueprint({ id: "klein", arch: "flux2" }),
      ],
      selectedId: "zimg",
    })
    const view = editReply({ applied: true, changedFraction: 0.14 })
    const item = view.assets[0].galleryItem
    renderMessage(view)
    const group = screen.getByRole("group", { name: "Use in Image mode" })
    expect(group).toBeInTheDocument()

    await userEvent.click(
      screen.getByRole("button", { name: "Open in Image mode" })
    )
    expect(handlers.handleReuseGallerySettings).toHaveBeenCalledWith(item)
    await userEvent.click(screen.getByRole("button", { name: "Edit" }))
    expect(handlers.handleEditGalleryImage).toHaveBeenCalledWith(item, "klein")
    await userEvent.click(screen.getByRole("button", { name: "Vary" }))
    expect(handlers.handleVaryGalleryImage).toHaveBeenCalledWith(item)
    await userEvent.click(screen.getByRole("button", { name: "Inpaint" }))
    expect(handlers.handleInpaintGalleryImage).toHaveBeenCalledWith(item)
    await expectNoAxeViolations()
  })
})

describe("imageHandOffs", () => {
  const item = makeGalleryItem({
    metadataJson: JSON.stringify({ blueprintId: "klein" }),
  })
  const zimg = makeBlueprint({ id: "zimg", arch: "z-image" })
  const klein = makeBlueprint({ id: "klein", arch: "flux2" })
  const klein9 = makeBlueprint({ id: "klein9", arch: "flux2" })

  it("keeps the Image tab's Blueprint for Edit when it can edit", () => {
    expect(imageHandOffs([zimg, klein9, klein], "klein9", item).edit).toEqual(
      {}
    )
  })

  it("picks the Blueprint that made the picture, else the first that can edit", () => {
    expect(imageHandOffs([zimg, klein9, klein], "zimg", item).edit).toEqual({
      blueprintId: "klein",
    })
    expect(imageHandOffs([zimg, klein9], "zimg", item).edit).toEqual({
      blueprintId: "klein9",
    })
  })

  it("offers no Edit when nothing installed can edit", () => {
    expect(imageHandOffs([zimg], "zimg", item).edit).toBeNull()
    expect(
      imageHandOffs([zimg, { ...klein, modelsReady: 0 }], "zimg", item).edit
    ).toBeNull()
  })

  it("offers Inpaint only when the Image tab's Blueprint can", () => {
    const unknown = makeBlueprint({ id: "odd", arch: "not-an-arch" })
    expect(imageHandOffs([zimg], "zimg", item).canInpaint).toBe(true)
    expect(imageHandOffs([unknown, zimg], "odd", item).canInpaint).toBe(false)
  })
})
