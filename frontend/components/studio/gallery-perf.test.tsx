/** @vitest-environment jsdom */
/**
 * Gallery performance with 5,000 images: the real store, selectors, gallery rail
 * and lightbox, with only the unrelated panels stubbed out. Counts are the real
 * check (no re-parsing, no tile re-renders); the timing budget is a loose backstop.
 */
import { beforeEach, describe, expect, it, vi } from "vitest"
import { act, fireEvent, render, screen } from "@testing-library/react"
import type { GalleryItem } from "@/lib/host"

const convertFileSrc = vi.hoisted(() => vi.fn((p: string) => `asset://${p}`))
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc,
  invoke: vi.fn(async () => null),
}))

vi.mock(
  "@/components/studio/slices/session-persist",
  async (importOriginal) => ({
    ...(await importOriginal<
      typeof import("@/components/studio/slices/session-persist")
    >()),
    bindSessionPersist: vi.fn(),
    flushPersistImageSession: vi.fn(),
    schedulePersistImageSession: vi.fn(),
  })
)

vi.mock("@/components/workspace", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@/components/workspace")>()),
  AdvancedControls: () => null,
  AdvancedPanel: () => null,
  StudioPromptBar: () => null,
}))

vi.mock("@/components/studio/media-stage", () => ({
  MediaStage: (props: { onOpenLightbox: () => void }) => (
    <button type="button" onClick={props.onOpenLightbox}>
      open stage
    </button>
  ),
}))

import { useStudioStore } from "@/components/studio/store"
import { NO_GALLERY_PAGING } from "@/lib/gallery-pages"
import { MediaWorkspace } from "./media-workspace"

const COUNT = 5000

/** Newest first; every 5th is a video, so the Image tab filters too. */
function bigGallery(): GalleryItem[] {
  return Array.from({ length: COUNT }, (_, i) => ({
    id: `g${i}`,
    jobId: null,
    path: `C:/gallery/g${i}.png`,
    thumbnailPath: `C:/gallery/thumb-g${i}.webp`,
    thumbnailRev: 0,
    metadataJson: JSON.stringify({
      blueprintId: "bp1",
      category: i % 5 === 4 ? "video" : "image",
      prompt: `a photo of thing ${i}`,
      values: { seed: i + 1, width: 1024, height: 1024, steps: 8 },
    }),
    createdAt: COUNT - i,
    favorite: false,
    category: i % 5 === 4 ? "video" : "image",
  }))
}

/** Tile renders since the last clear: each tile render asks for its thumbnail URL. */
function tileRenders() {
  return convertFileSrc.mock.calls.filter(([p]) => p.includes("thumb-")).length
}

describe("gallery with 5,000 images", () => {
  beforeEach(() => {
    useStudioStore.setState({
      studioTab: "image",
      galleryOpen: true,
      gallery: bigGallery(),
      galleryLoaded: true,
      galleryPaging: NO_GALLERY_PAGING,
      selectedGalleryId: null,
      followLive: true,
      livePreviewSrc: null,
      pendingPreviewSrc: null,
      prompt: "",
    })
  })

  it("mounts a window of tiles, not thousands", () => {
    const { container } = render(<MediaWorkspace />)
    const tiles = container.querySelectorAll("button[data-cell-index]")
    expect(tiles.length).toBeGreaterThan(0)
    expect(tiles.length).toBeLessThan(60)
    expect(screen.getByText("Image Gallery • 4000")).toBeInTheDocument()
  })

  it("types without re-parsing metadata or re-rendering tiles", () => {
    render(<MediaWorkspace />)
    const parse = vi.spyOn(JSON, "parse")
    convertFileSrc.mockClear()
    try {
      const keystrokes = 200
      const started = performance.now()
      for (let i = 1; i <= keystrokes; i++) {
        act(() => {
          useStudioStore.getState().setPrompt("a cat ".repeat(i))
        })
      }
      const perKeystroke = (performance.now() - started) / keystrokes

      expect(parse).not.toHaveBeenCalled()
      expect(tileRenders()).toBe(0)
      // Well inside one frame; before the fix each keystroke parsed every row
      // several times over.
      expect(perKeystroke).toBeLessThan(16)
    } finally {
      parse.mockRestore()
    }
  })

  it("streams preview frames without re-rendering tiles or resetting the lightbox zoom", async () => {
    render(<MediaWorkspace />)
    act(() => {
      useStudioStore.getState().queueLivePreview("C:/tmp/preview.png")
    })
    fireEvent.click(screen.getByText("open stage"))
    const zoomIn = await screen.findByRole("button", { name: "Zoom in" })
    fireEvent.click(zoomIn)
    const zoomed = screen.getByText(/^\d+%$/).textContent
    expect(zoomed).not.toBe("100%")

    const parse = vi.spyOn(JSON, "parse")
    convertFileSrc.mockClear()
    try {
      for (let frame = 0; frame < 30; frame++) {
        act(() => {
          // Each frame lands as a new `?t=` URL; alternate paths so every one differs.
          useStudioStore
            .getState()
            .queueLivePreview(`C:/tmp/preview-${frame}.png`)
          useStudioStore
            .getState()
            .promotePendingPreview(useStudioStore.getState().pendingPreviewSrc!)
        })
      }
      expect(tileRenders()).toBe(0)
      expect(parse).not.toHaveBeenCalled()
    } finally {
      parse.mockRestore()
    }
    // Same lightbox, same zoom, now showing the newest frame.
    expect(screen.getByText(/^\d+%$/).textContent).toBe(zoomed)
    expect(
      screen.getByRole("img", { name: "Generated image" })
    ).toHaveAttribute("src", expect.stringContaining("preview-29.png"))
  })
})
