/** @vitest-environment jsdom */
import { afterEach, describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const { host } = vi.hoisted(() => ({
  host: { deleteGalleryItems: vi.fn(async (_ids: string[]) => {}) },
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({ deleteGalleryItems: host.deleteGalleryItems })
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

import {
  EDIT_PICTURE_TEXT,
  selectChatContinueFrom,
} from "@/components/studio/slices/chat"
import { useStudioStore } from "@/components/studio/store"
import { CHANGE_LIME } from "@/lib/chat/change-overlay"
import { pictureHandles } from "@/lib/chat/picture-handles"
import type { ChatMessageView, KeepUntouchedRecord } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import {
  makeBlueprint,
  makeChatAsset,
  makeChatMessageView,
  makeChatThread,
  makeChatThreadView,
  makeGalleryItem,
} from "@/test/fixtures"
import { Message } from "./message"
import { imageTabCanInpaint } from "./picture-actions"
import { CHANGE_LOST } from "./result-card"

const initial = useStudioStore.getState()

afterEach(() => {
  useStudioStore.setState(initial, true)
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  host.deleteGalleryItems.mockClear()
})

function renderMessage(view: ChatMessageView) {
  useStudioStore.setState({
    activeChatThreadId: "t1",
    chatThreadView: makeChatThreadView(makeChatThread({ id: "t1" }), [view]),
  })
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
    { id: "m1", content: "Made the raincoat red." },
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

/** Open the picture's ⋯ menu and return it. */
async function openMenu() {
  await userEvent.click(screen.getByRole("button", { name: "More actions" }))
  return screen.findByRole("menu")
}

/** The names of the menu's items (plain and checkbox), in order. */
function itemNames(menu: HTMLElement) {
  return Array.from(menu.querySelectorAll('[role^="menuitem"]')).map(
    (item) => item.textContent
  )
}

describe("result card", () => {
  it("shows one row of icon buttons under the picture, and no chip or explanation", async () => {
    renderMessage(editReply({ applied: true, changedFraction: 0.14 }))
    const row = screen.getByRole("group", { name: "Picture actions" })
    expect(
      within(row)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label"))
    ).toEqual(["Copy to clipboard", "Save as…", "Retry", "More actions"])
    // Icon buttons: no words on them.
    for (const button of within(row).getAllByRole("button")) {
      expect(button).toHaveTextContent("")
    }
    expect(screen.queryByText(/untouched areas/)).not.toBeInTheDocument()
    expect(screen.queryByText("What I did")).not.toBeInTheDocument()
    expect(screen.queryByText("Show reasoning")).not.toBeInTheDocument()
    await expectNoAxeViolations()
  })

  it("copies and saves the picture through the Gallery's actions", async () => {
    const handlers = {
      handleCopyGalleryImage: vi.fn(async () => {}),
      handleSaveGalleryItemAs: vi.fn(async () => {}),
    }
    useStudioStore.setState(handlers)
    renderMessage(editReply(null))
    await userEvent.click(
      screen.getByRole("button", { name: "Copy to clipboard" })
    )
    expect(handlers.handleCopyGalleryImage).toHaveBeenCalledWith("g2")
    await userEvent.click(screen.getByRole("button", { name: "Save as…" }))
    expect(handlers.handleSaveGalleryItemAs).toHaveBeenCalledWith("g2")
  })

  it("retries the reply from its picture row", async () => {
    const retryChatReply = vi.fn(async () => true)
    useStudioStore.setState({ retryChatReply })
    renderMessage(editReply(null))
    // Once: in the picture row, not again beside the message.
    expect(screen.getAllByRole("button", { name: "Retry" })).toHaveLength(1)
    await userEvent.click(screen.getByRole("button", { name: "Retry" }))
    expect(retryChatReply).toHaveBeenCalledWith("m1")
  })

  it("puts the rest in the ⋯ menu, through the Gallery's actions", async () => {
    const handlers = {
      handleReuseGallerySettings: vi.fn(),
      handleVaryGalleryImage: vi.fn(),
      handleInpaintGalleryImage: vi.fn(),
    }
    useStudioStore.setState({
      ...handlers,
      // The Image tab's Blueprint (z-image) can inpaint.
      blueprints: [makeBlueprint({ id: "zimg", arch: "z-image" })],
      selectedId: "zimg",
    })
    const view = editReply({ applied: true, changedFraction: 0.14 })
    const item = view.assets[0].galleryItem
    renderMessage(view)

    expect(itemNames(await openMenu())).toEqual([
      "Open in Image mode",
      "Vary",
      "Inpaint in Image mode",
      "Continue from here",
      "Show what changed",
      "Delete picture",
    ])
    await expectNoAxeViolations()
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Open in Image mode" })
    )
    expect(handlers.handleReuseGallerySettings).toHaveBeenCalledWith(item)

    await userEvent.click(
      within(await openMenu()).getByRole("menuitem", { name: "Vary" })
    )
    expect(handlers.handleVaryGalleryImage).toHaveBeenCalledWith(item)

    await userEvent.click(
      within(await openMenu()).getByRole("menuitem", {
        name: "Inpaint in Image mode",
      })
    )
    expect(handlers.handleInpaintGalleryImage).toHaveBeenCalledWith(item)
  })

  it("offers Show what changed only on an Edit that kept the untouched areas", async () => {
    const { unmount } = renderMessage(editReply(null))
    expect(itemNames(await openMenu())).not.toContain("Show what changed")
    await userEvent.keyboard("{Escape}")
    unmount()
    renderMessage(
      editReply({ applied: true, changedFraction: 0.2 }, { mask: false })
    )
    expect(itemNames(await openMenu())).not.toContain("Show what changed")
  })

  it("picks the picture to continue from, and takes it back", async () => {
    renderMessage(editReply(null))
    await userEvent.click(
      within(await openMenu()).getByRole("menuitemcheckbox", {
        name: "Continue from here",
      })
    )
    expect(selectChatContinueFrom(useStudioStore.getState())).toEqual({
      messageId: "m1",
      idx: 0,
    })
    const item = within(await openMenu()).getByRole("menuitemcheckbox", {
      name: "Continue from here",
    })
    expect(item).toHaveAttribute("aria-checked", "true")
    await userEvent.click(item)
    expect(selectChatContinueFrom(useStudioStore.getState())).toBeNull()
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
    expect(screen.queryByTestId("change-overlay")).not.toBeInTheDocument()

    await userEvent.click(
      within(await openMenu()).getByRole("menuitemcheckbox", {
        name: "Show what changed",
      })
    )
    const overlay = screen.getByTestId("change-overlay")
    // Over the picture, in the same box.
    expect(overlay.parentElement).toContainElement(
      screen.getByRole("img", { name: "Made in this chat" })
    )
    expect(overlay).toHaveAttribute("aria-hidden")
    await waitFor(() => expect(ctx.putImageData).toHaveBeenCalled())
    expect(Array.from(pixels.slice(20, 24))).toEqual([...CHANGE_LIME, 255])
    expect(Array.from(pixels.slice(0, 4))).toEqual([0, 0, 0, 0])

    const item = within(await openMenu()).getByRole("menuitemcheckbox", {
      name: "Show what changed",
    })
    expect(item).toHaveAttribute("aria-checked", "true")
    await userEvent.click(item)
    expect(screen.queryByTestId("change-overlay")).not.toBeInTheDocument()
  })

  it("says so when the mask can't be drawn", async () => {
    stubImage({ fail: true })
    renderMessage(editReply({ applied: true, changedFraction: 0.14 }))
    await userEvent.click(
      within(await openMenu()).getByRole("menuitemcheckbox", {
        name: "Show what changed",
      })
    )
    expect(await screen.findByText(CHANGE_LOST)).toBeInTheDocument()
    expect(screen.queryByTestId("change-overlay")).not.toBeInTheDocument()
  })

  it("deletes the picture only after the confirm", async () => {
    renderMessage(editReply(null))
    await userEvent.click(
      within(await openMenu()).getByRole("menuitem", { name: "Delete picture" })
    )
    const dialog = await screen.findByRole("alertdialog")
    expect(dialog).toHaveTextContent("Delete this picture?")
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" })
    )
    expect(host.deleteGalleryItems).not.toHaveBeenCalled()

    await userEvent.click(
      within(await openMenu()).getByRole("menuitem", { name: "Delete picture" })
    )
    await userEvent.click(
      within(await screen.findByRole("alertdialog")).getByRole("button", {
        name: "Delete",
      })
    )
    expect(host.deleteGalleryItems).toHaveBeenCalledWith(["g2"])
  })

  it("shows the placeholder, and only Retry, for a deleted picture", () => {
    renderMessage(
      makeChatMessageView({ id: "m1" }, [
        makeChatAsset({ galleryItem: null, deleted: true }),
      ])
    )
    expect(screen.getByText("This picture was deleted.")).toBeInTheDocument()
    const row = screen.getByRole("group", { name: "Picture actions" })
    expect(
      within(row)
        .getAllByRole("button")
        .map((b) => b.getAttribute("aria-label"))
    ).toEqual(["Retry"])
    expect(
      screen.queryByRole("button", { name: "Edit" })
    ).not.toBeInTheDocument()
  })
})

describe("Edit pill", () => {
  it("sits on the picture, shown on hover and on keyboard focus", async () => {
    renderMessage(editReply(null))
    const pill = screen.getByRole("button", { name: "Edit" })
    const picture = screen.getByRole("img", { name: "Made in this chat" })
    // On the picture's bottom-left corner, in the picture's own box.
    expect(pill.parentElement).toContainElement(picture)
    expect(pill).toHaveClass("absolute", "bottom-2", "left-2")
    // Hidden until the pointer is over the picture, or the keyboard is on it.
    expect(pill).toHaveClass(
      "opacity-0",
      "group-hover/picture:opacity-100",
      "group-focus-within/picture:opacity-100",
      "focus-visible:opacity-100"
    )
    expect(pill.parentElement).toHaveClass("group/picture")

    // The keyboard reaches it: the picture first, then its Edit pill.
    await userEvent.tab()
    expect(
      screen.getByRole("button", { name: "Show this picture large" })
    ).toHaveFocus()
    await userEvent.tab()
    expect(pill).toHaveFocus()
  })

  it("continues from the picture and starts the message for the user", async () => {
    renderMessage(editReply(null))
    await userEvent.click(screen.getByRole("button", { name: "Edit" }))
    const s = useStudioStore.getState()
    expect(selectChatContinueFrom(s)).toEqual({ messageId: "m1", idx: 0 })
    expect(s.chatComposerFill?.text).toBe(EDIT_PICTURE_TEXT)
  })
})

describe("imageTabCanInpaint", () => {
  it("says whether the Image tab's Blueprint can inpaint", () => {
    const zimg = makeBlueprint({ id: "zimg", arch: "z-image" })
    const unknown = makeBlueprint({ id: "odd", arch: "not-an-arch" })
    expect(imageTabCanInpaint([zimg], "zimg")).toBe(true)
    expect(imageTabCanInpaint([unknown, zimg], "odd")).toBe(false)
  })
})
