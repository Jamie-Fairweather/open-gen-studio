import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeJob } = await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => true),
    selectMaskByName: vi.fn(async () =>
      makeJob({ id: "sel1", kind: "select-mask" })
    ),
    removeBackground: vi.fn(async () =>
      makeJob({ id: "cut1", kind: "remove-background" })
    ),
    cancelJob: vi.fn(async (id: string) =>
      makeJob({ id, kind: "select-mask", status: "cancelled" })
    ),
    discardTempToolImage: vi.fn(async () => {}),
    listControlModels: vi.fn(async (): Promise<unknown[]> => []),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host as never)
})

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

vi.mock("./session-persist", () => ({
  flushPersistImageSession: vi.fn(),
  schedulePersistImageSession: vi.fn(),
}))

import type { JobProgress } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notify, notifyInfo } from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import { makeControlModel, makeGalleryItem, makeJob } from "@/test/fixtures"

const MODEL = makeControlModel({
  id: "wevisone-vl-4b",
  name: "WeVisOne-VL 4B",
  kind: "segmentation",
  family: null,
  controlTypes: [],
  filename: null,
  ready: true,
})

const PICTURE = "C:/data/prompt-tools/upload_1.png"

/** A store with the mask editor open over a start image, and the model listed. */
function editorStore(model = MODEL) {
  const store = createTestStudioStore()
  store.setState({
    startImage: { path: PICTURE, sourceId: null, fitted: true },
    inpaintEditorOpen: true,
    controlModelsCatalog: [makeControlModel(), model],
    jobQueue: [],
  })
  return store
}

function progress(partial: Partial<JobProgress>): JobProgress {
  return {
    jobId: "sel1",
    kind: "select-mask",
    stage: "run",
    message: "",
    step: null,
    max: null,
    previewPath: null,
    text: null,
    result: null,
    maskPath: null,
    ...partial,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
})

describe("Select by name", () => {
  it("masks what the phrase names in the start image, for the editor to take", async () => {
    const store = editorStore()
    await store.getState().handleSelectByName("  the dog ")
    expect(host.selectMaskByName).toHaveBeenCalledWith(PICTURE, "the dog")
    expect(store.getState().selectMask).toMatchObject({
      jobId: "sel1",
      query: "the dog",
      status: "Waiting in queue…",
    })

    store
      .getState()
      .handleSelectMaskProgress(
        progress({ stage: "run", message: "Selecting…" })
      )
    expect(store.getState().selectMask?.status).toBe("Selecting…")

    store.getState().handleSelectMaskProgress(
      progress({
        stage: "done",
        message: "Selected",
        maskPath: "C:/data/prompt-tools/upload_mask.png",
      })
    )
    expect(store.getState().selectMask).toBeNull()
    expect(store.getState().selectedMask).toEqual({
      path: "C:/data/prompt-tools/upload_mask.png",
      imagePath: PICTURE,
      query: "the dog",
    })

    // The editor added it to its strokes: the upload goes.
    store.getState().takeSelectedMask()
    expect(store.getState().selectedMask).toBeNull()
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_mask.png"
    )
  })

  it("says what it couldn't find, as an answer rather than a failure", async () => {
    const store = editorStore()
    await store.getState().handleSelectByName("the unicorn")
    store.getState().handleSelectMaskProgress(
      progress({
        stage: "done",
        message: 'Couldn\'t find "the unicorn". Try other words.',
      })
    )
    expect(store.getState().selectedMask).toBeNull()
    expect(store.getState().selectMaskNote).toEqual({
      kind: "not-found",
      message: 'Couldn\'t find "the unicorn". Try other words.',
    })
    // A new try clears it.
    await store.getState().handleSelectByName("the horse")
    expect(store.getState().selectMaskNote).toBeNull()
  })

  it("keeps a failure for the editor to explain", async () => {
    const store = editorStore()
    await store.getState().handleSelectByName("the dog")
    store
      .getState()
      .handleSelectMaskProgress(
        progress({ stage: "error", message: "ComfyUI exited unexpectedly" })
      )
    expect(store.getState().selectMask).toBeNull()
    expect(store.getState().selectMaskNote).toEqual({
      kind: "error",
      message: "ComfyUI exited unexpectedly",
    })
  })

  it("takes a result that beat the answer to its request", async () => {
    const store = editorStore()
    let answer: (job: { id: string }) => void = () => {}
    host.selectMaskByName.mockImplementationOnce(
      () => new Promise((resolve) => (answer = resolve as never))
    )
    const asked = store.getState().handleSelectByName("the dog")
    store.getState().handleSelectMaskProgress(
      progress({
        stage: "done",
        maskPath: "C:/data/prompt-tools/upload_early.png",
      })
    )
    expect(store.getState().selectedMask).toBeNull()
    answer({ id: "sel1" })
    await asked
    expect(store.getState().selectedMask?.path).toBe(
      "C:/data/prompt-tools/upload_early.png"
    )
  })

  it("cancels when the editor closes, and lets go of a mask that lands after", async () => {
    const store = editorStore()
    await store.getState().handleSelectByName("the dog")
    store.getState().setInpaintEditorOpen(false)
    expect(host.cancelJob).toHaveBeenCalledWith("sel1")
    expect(store.getState().selectMask).toBeNull()

    store.getState().handleSelectMaskProgress(
      progress({
        stage: "done",
        maskPath: "C:/data/prompt-tools/upload_late.png",
      })
    )
    expect(store.getState().selectedMask).toBeNull()
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_late.png"
    )
  })

  it("cancels a job whose request was still on its way when it was stopped", async () => {
    const store = editorStore()
    let answer: (job: { id: string }) => void = () => {}
    host.selectMaskByName.mockImplementationOnce(
      () => new Promise((resolve) => (answer = resolve as never))
    )
    const asked = store.getState().handleSelectByName("the dog")
    store.getState().resetSelectByName()
    answer({ id: "sel9" })
    await asked
    expect(host.cancelJob).toHaveBeenCalledWith("sel9")
    expect(store.getState().selectMask).toBeNull()
  })

  it("lets go of a given-up job's mask that arrived while the next request was on its way", async () => {
    const store = editorStore()
    // The first select is cancelled once it has its job.
    host.selectMaskByName.mockResolvedValueOnce(
      makeJob({ id: "old", kind: "select-mask" })
    )
    await store.getState().handleSelectByName("the dog")
    store.getState().resetSelectByName()

    let answer: (job: { id: string }) => void = () => {}
    host.selectMaskByName.mockImplementationOnce(
      () => new Promise((resolve) => (answer = resolve as never))
    )
    const asked = store.getState().handleSelectByName("the cat")
    // The old job finished anyway before the new request answered.
    store.getState().handleSelectMaskProgress(
      progress({
        jobId: "old",
        stage: "done",
        maskPath: "C:/data/prompt-tools/upload_old.png",
      })
    )
    answer({ id: "new" })
    await asked
    expect(store.getState().selectMask?.jobId).toBe("new")
    expect(store.getState().selectedMask).toBeNull()
    expect(host.discardTempToolImage).toHaveBeenCalledWith(
      "C:/data/prompt-tools/upload_old.png"
    )
  })

  it("never discards a finished chat select-mask, which the chat's inpaint reads next", async () => {
    const chat = { threadId: "t1", messageId: "m1" }
    const chatMask = (jobId: string, maskPath: string) =>
      progress({ jobId, stage: "done", maskPath, chat })

    // No Select by name of its own: a chat mask used to count as a given-up job's.
    const idle = editorStore()
    idle
      .getState()
      .handleSelectMaskProgress(
        chatMask("chat1", "C:/data/prompt-tools/upload_chat1.png")
      )

    // One of its own on its way: a chat mask held as unclaimed was dropped once it answered.
    const asking = editorStore()
    let answer: (job: { id: string }) => void = () => {}
    host.selectMaskByName.mockImplementationOnce(
      () => new Promise((resolve) => (answer = resolve as never))
    )
    const asked = asking.getState().handleSelectByName("the dog")
    asking
      .getState()
      .handleSelectMaskProgress(
        chatMask("chat2", "C:/data/prompt-tools/upload_chat2.png")
      )
    answer({ id: "sel1" })
    await asked

    expect(host.discardTempToolImage).not.toHaveBeenCalled()
    expect(idle.getState().selectedMask).toBeNull()
    expect(asking.getState().selectedMask).toBeNull()
    expect(asking.getState().selectMask?.jobId).toBe("sel1")
  })

  it("drops what it found when the start image changes", async () => {
    const store = editorStore()
    await store.getState().handleSelectByName("the dog")
    store.getState().setStartImage({
      path: "C:/gallery/owl.png",
      sourceId: "g2",
      fitted: false,
    })
    expect(host.cancelJob).toHaveBeenCalledWith("sel1")
    expect(store.getState().selectMask).toBeNull()
  })

  it("offers the model's download instead of asking while it isn't installed", async () => {
    const store = editorStore({ ...MODEL, ready: false })
    await store.getState().handleSelectByName("the dog")
    expect(host.selectMaskByName).not.toHaveBeenCalled()
    expect(notify).toHaveBeenCalledWith(
      expect.objectContaining({
        title: "Download the model first",
        action: expect.objectContaining({ label: "Download" }),
      })
    )
  })

  it("does nothing for an empty phrase, without a picture, or while one runs", async () => {
    const store = editorStore()
    await store.getState().handleSelectByName("   ")
    expect(host.selectMaskByName).not.toHaveBeenCalled()

    await store.getState().handleSelectByName("the dog")
    await store.getState().handleSelectByName("the cat")
    expect(host.selectMaskByName).toHaveBeenCalledTimes(1)

    store.setState({ startImage: null, selectMask: null })
    await store.getState().handleSelectByName("the dog")
    expect(host.selectMaskByName).toHaveBeenCalledTimes(1)
  })

  it("says why when the host refuses", async () => {
    const store = editorStore()
    host.selectMaskByName.mockRejectedValueOnce(
      new Error("Select by name needs WeVisOne-VL 4B. Download it first.")
    )
    await store.getState().handleSelectByName("the dog")
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't select by name"
    )
    expect(store.getState().selectMask).toBeNull()
  })
})

describe("Remove background", () => {
  const item = makeGalleryItem({ id: "g1", path: "C:/gallery/fox.png" })

  it("queues it for the image and follows it live on an idle lane", async () => {
    const store = editorStore()
    const clearLivePreview = vi.fn()
    store.setState({ followLive: false, clearLivePreview })
    await store.getState().handleRemoveBackground(item)
    expect(host.removeBackground).toHaveBeenCalledWith("g1")
    expect(store.getState().followLive).toBe(true)
    expect(store.getState().stageView).toBe("single")
    expect(clearLivePreview).toHaveBeenCalled()
    expect(store.getState().lastQueuedJobId).toBe("cut1")
  })

  it("offers the model's download first while it isn't installed", async () => {
    const store = editorStore({ ...MODEL, ready: false })
    await store.getState().handleRemoveBackground(item)
    expect(host.removeBackground).not.toHaveBeenCalled()
    const offer = vi.mocked(notify).mock.calls[0][0]
    expect(offer.description).toContain("WeVisOne-VL 4B")
    // Download installs the catalog row.
    const install = vi.fn(async () => {})
    store.setState({ beginControlModelInstall: install })
    offer.action?.onClick()
    expect(install).toHaveBeenCalledWith("wevisone-vl-4b")
  })

  it("lists the catalog first when it hasn't been yet", async () => {
    const store = createTestStudioStore()
    store.setState({ controlModelsCatalog: null, jobQueue: [] })
    host.listControlModels.mockResolvedValueOnce([{ ...MODEL, ready: false }])
    await store.getState().handleRemoveBackground(item)
    expect(host.listControlModels).toHaveBeenCalled()
    expect(host.removeBackground).not.toHaveBeenCalled()
  })

  it("says why when the host refuses", async () => {
    const store = editorStore()
    host.removeBackground.mockRejectedValueOnce(new Error("Only images"))
    await store.getState().handleRemoveBackground(item)
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't remove the background",
      { id: "remove-background" }
    )
  })

  it("needs the desktop app", async () => {
    host.isTauri.mockReturnValueOnce(false)
    const store = editorStore()
    await store.getState().handleRemoveBackground(item)
    expect(host.removeBackground).not.toHaveBeenCalled()
    expect(notifyInfo).toHaveBeenCalledWith(
      "Desktop app only",
      "Remove background needs the desktop app.",
      "remove-background"
    )
  })
})
