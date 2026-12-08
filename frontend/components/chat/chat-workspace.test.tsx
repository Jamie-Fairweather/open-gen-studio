/** @vitest-environment jsdom */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { GalleryItem } from "@/lib/host"

vi.mock("@/lib/host", async (importOriginal) => {
  const { createHostMock } = await import("@/test/mocks/host")
  // The real recipe reader: tiles and the viewer name pictures by their prompts.
  const { parseGalleryRecipe } =
    await importOriginal<typeof import("@/lib/host")>()
  return createHostMock({ parseGalleryRecipe })
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

// The conversation has its own tests; this page test is about the gallery over it.
vi.mock("./conversation", () => ({ Conversation: () => <div /> }))
vi.mock("./chat-model-gate", () => ({ ChatEditNote: () => null }))

// The viewer's ScrollArea waits on animations jsdom does not have.
Element.prototype.getAnimations ??= () => []

import { useStudioStore } from "@/components/studio/store"
import { makeGalleryItem } from "@/test/fixtures"
import { ChatWorkspace } from "./chat-workspace"

const initial = useStudioStore.getState()

/** Three Gallery pictures, newest first, as the store lists them. */
const pictures: GalleryItem[] = ["a fox", "a hen", "a cat"].map((prompt, i) =>
  makeGalleryItem({
    id: `g${i}`,
    path: `C:/gallery/g${i}.png`,
    metadataJson: JSON.stringify({ prompt }),
    createdAt: 100 - i,
  })
)

/** The full-screen gallery. Found by its slot: under the viewer it leaves the a11y tree. */
function gallery() {
  const el = document.querySelector<HTMLElement>(
    '[data-slot="fullscreen-gallery"]'
  )
  if (!el) throw new Error("The full-screen gallery is not open")
  return el
}

/** The tile of the picture with this prompt. */
const tile = (prompt: string) =>
  within(gallery()).getByRole("button", { name: `Image: ${prompt}` })

const viewer = () => screen.findByRole("dialog", { name: "Image viewer" })
const queryViewer = () => screen.queryByRole("dialog", { name: "Image viewer" })

/** The picture the viewer shows, by its prompt. */
const shown = (prompt: string) =>
  within(screen.getByRole("dialog", { name: "Image viewer" })).getByRole(
    "img",
    { name: prompt }
  )

/** Chat with its Gallery button pressed. */
async function openGallery() {
  render(<ChatWorkspace />)
  await userEvent.click(screen.getByRole("button", { name: /Gallery/ }))
  return gallery()
}

beforeEach(() => {
  useStudioStore.setState(initial, true)
  useStudioStore.setState({
    studioTab: "chat",
    chatThreadsLoaded: true,
    gallery: pictures,
  })
})

afterEach(() => {
  useStudioStore.setState(initial, true)
})

describe("Chat's full-screen gallery", () => {
  it("opens a picture large, steps through the gallery, and Esc comes back to its tile", async () => {
    await openGallery()
    await userEvent.click(tile("a fox"))
    const dialog = await viewer()
    expect(shown("a fox")).toHaveAttribute("src", "asset://C:/gallery/g0.png")
    // Chat keeps to the picture: how it was made is Image mode's.
    expect(
      within(dialog).queryByRole("button", { name: "Image info" })
    ).toBeNull()

    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    fireEvent.keyDown(dialog, { key: "ArrowRight" })
    expect(shown("a cat")).toBeInTheDocument()
    fireEvent.keyDown(dialog, { key: "ArrowLeft" })
    expect(shown("a hen")).toBeInTheDocument()

    act(() => dialog.focus())
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(queryViewer()).toBeNull())
    await waitFor(() => expect(tile("a hen")).toHaveFocus())
    await userEvent.keyboard("{Escape}")
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
  })

  it("deletes the picture shown (with Undo) and moves on to the next", async () => {
    await openGallery()
    await userEvent.click(tile("a hen"))
    const dialog = await viewer()
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Delete image" })
    )
    expect(useStudioStore.getState().gallery.map((x) => x.id)).toEqual([
      "g0",
      "g2",
    ])
    expect(shown("a cat")).toBeInTheDocument()
  })

  it("hands a picture to Image mode the way the tile menu does, and steps aside", async () => {
    const reuse = vi.fn()
    useStudioStore.setState({ handleReuseGallerySettings: reuse })
    await openGallery()
    await userEvent.click(tile("a cat"))
    const dialog = await viewer()
    fireEvent.click(
      within(dialog).getByRole("button", { name: "Reuse all settings" })
    )
    expect(reuse).toHaveBeenCalledWith(pictures[2])
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull())
  })
})
