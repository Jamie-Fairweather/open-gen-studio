import { describe, expect, it, vi } from "vitest"
import type { GalleryItem, GenerateBatch, JobQueueItem } from "@/lib/host"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeGalleryItem } from "@/test/fixtures"
import {
  selectShowVariationsGrid,
  selectStageBatch,
  selectStageBatchSlots,
} from "./select-batch"

vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (p: string) => p,
}))

const batch = (id: string, index: number, count = 4): GenerateBatch => ({
  id,
  index,
  count,
})

/** A saved image of a batch (or a single image when `own` is null). */
function image(id: string, own: GenerateBatch | null): GalleryItem {
  return makeGalleryItem({
    id,
    path: `C:/gallery/${id}.png`,
    metadataJson: JSON.stringify({
      category: "image",
      prompt: "fox",
      values: { seed: 7 },
      batch: own,
    }),
  })
}

function job(
  jobId: string,
  status: JobQueueItem["status"],
  own: GenerateBatch | null
): JobQueueItem {
  return {
    jobId,
    kind: "generate",
    label: "BP",
    status,
    stopping: null,
    prompt: null,
    meta: null,
    batch: own,
  }
}

function store(state: Record<string, unknown>) {
  const s = createTestStudioStore()
  s.setState(state)
  return s.getState()
}

describe("select-batch", () => {
  it("shows no grid for a single image", () => {
    const s = store({
      followLive: false,
      gallery: [image("a", null)],
      selectedGalleryId: "a",
      stageView: "grid",
    })
    expect(selectStageBatch(s)).toBeNull()
    expect(selectStageBatchSlots(s)).toEqual([])
    expect(selectShowVariationsGrid(s)).toBe(false)
  })

  it("lays out the browsed image's batch, with where each missing image is", () => {
    const first = image("a", batch("b1", 0))
    const third = image("c", batch("b1", 2))
    const s = store({
      followLive: false,
      gallery: [third, image("other", batch("b2", 0)), first],
      selectedGalleryId: "c",
      jobQueue: [job("j4", "queued", batch("b1", 3))],
    })
    expect(selectStageBatch(s)).toEqual(batch("b1", 2))
    // Index 1 ended without an image (failed or cancelled).
    expect(selectStageBatchSlots(s)).toEqual([first, "empty", third, "queued"])
    expect(selectShowVariationsGrid(s)).toBe(false)
    expect(selectShowVariationsGrid({ ...s, stageView: "grid" })).toBe(true)
  })

  it("follows the batch of the generate holding the lane while following live", () => {
    const first = image("a", batch("b1", 0, 3))
    const s = store({
      followLive: true,
      gallery: [image("old", batch("b0", 0, 2)), first],
      selectedGalleryId: "old",
      jobQueue: [
        job("j2", "running", batch("b1", 1, 3)),
        job("j3", "queued", batch("b1", 2, 3)),
      ],
    })
    expect(selectStageBatch(s)?.id).toBe("b1")
    expect(selectStageBatchSlots(s)).toEqual([first, "live", "queued"])

    const paused = store({
      followLive: true,
      jobQueue: [job("j2", "paused", batch("b1", 1, 3))],
    })
    expect(selectStageBatchSlots(paused)).toEqual(["empty", "paused", "empty"])
  })

  it("never follows the batch of a chat step holding the lane", () => {
    const s = store({
      followLive: true,
      gallery: [image("a", batch("b1", 0))],
      selectedGalleryId: "a",
      jobQueue: [
        {
          ...job("c1", "running", batch("chat-b", 1, 3)),
          chat: { threadId: "t1", messageId: "m1" },
        },
      ],
    })
    // The image on stage decides, as with no generate on the lane.
    expect(selectStageBatch(s)).toEqual(batch("b1", 0))
  })

  it("shows no grid while following a single image, whatever is selected", () => {
    const s = store({
      followLive: true,
      gallery: [image("a", batch("b1", 0))],
      selectedGalleryId: "a",
      jobQueue: [job("j9", "running", null)],
    })
    expect(selectStageBatch(s)).toBeNull()
    // With no generate on the lane, the image on stage decides.
    const idle = store({
      followLive: true,
      gallery: [image("a", batch("b1", 0))],
      selectedGalleryId: "a",
      jobQueue: [],
    })
    expect(selectStageBatch(idle)?.id).toBe("b1")
  })

  it("returns the same rows for the same state, so the grid does not re-render", () => {
    const s = store({
      followLive: false,
      gallery: [image("a", batch("b1", 0, 2))],
      selectedGalleryId: "a",
    })
    const [one] = selectStageBatchSlots(s)
    const [again] = selectStageBatchSlots(s)
    expect(again).toBe(one)
  })
})
