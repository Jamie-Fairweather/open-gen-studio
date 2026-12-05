import { beforeEach, describe, expect, it, vi } from "vitest"

const host = await vi.hoisted(async () => {
  const { makeJob } = await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => false),
    cancelJob: vi.fn(async (id: string) =>
      makeJob({ id, status: "cancelled" })
    ),
    runImageToPrompt: vi.fn(async () => makeJob({ id: "tip1" })),
    runPromptEnhance: vi.fn(async () => makeJob({ id: "pe1" })),
  }
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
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
  flushPersistToolsSession: vi.fn(),
  schedulePersistToolsSession: vi.fn(),
}))

import { discardTempToolImage, type Job, type JobProgress } from "@/lib/host"
import { notifyHostError } from "@/lib/host-error"
import { notify, notifyError, notifyInfo, notifySuccess } from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import {
  makeBlueprint,
  makeBlueprintDetail,
  makeJob,
  makePromptToolsModels,
} from "@/test/fixtures"
import { IMAGE_TO_PROMPT_MAX_IMAGES } from "@/lib/prompt-tools"
import { emptyStructuredFields } from "./tools"

beforeEach(() => {
  vi.clearAllMocks()
  host.isTauri.mockReturnValue(false)
})

type Store = ReturnType<typeof createTestStudioStore>

/** A Prompt Tools `jobs://progress` event. */
function toolEvent(
  jobId: string,
  stage: JobProgress["stage"],
  extra: Partial<JobProgress> = {}
): JobProgress {
  return { jobId, kind: "prompt-tools", stage, message: "", ...extra }
}

/** A run call that returns only when the test says so. */
function deferredJob() {
  let resolve!: (job: Job) => void
  let reject!: (e: unknown) => void
  const promise = new Promise<Job>((res, rej) => {
    resolve = res
    reject = rej
  })
  return { promise, resolve, reject }
}

const STRUCTURED_REPLY = [
  "Medium: flash snapshot",
  "Subject: a woman with a black bob",
  "Pose: facing camera, hand raised",
  "Clothing: red bomber jacket",
  "Composition: drums in front, she stands behind them",
  "Camera: medium shot, eye level",
  'Text: "LOUD" sticker',
].join("\n")

function finishImageToPrompt(
  store: Store,
  format: "structured" | "json" | "graphicDesign" | "general",
  text: string
) {
  store.setState({
    imageToPrompt: {
      ...store.getState().imageToPrompt,
      busy: true,
      jobId: "tip-sections",
      format,
    },
  })
  store
    .getState()
    .handleToolJobProgress(
      toolEvent("tip-sections", "done", { result: resultOf(text) })
    )
  return store.getState().imageToPrompt
}

function resultOf(prompt: string, negative: string | null = null) {
  return { prompt, negative, provider: "qwenvl", format: "", target: "" }
}

describe("Image-to-Prompt sections", () => {
  it("keeps every Structured section in the text that is copied and sent", () => {
    const store = createTestStudioStore()
    const done = finishImageToPrompt(store, "structured", STRUCTURED_REPLY)
    expect(done.result).toBe(STRUCTURED_REPLY)
    expect(done.fields).toMatchObject({
      Pose: "facing camera, hand raised",
      Clothing: "red bomber jacket",
      Composition: "drums in front, she stands behind them",
      Text: '"LOUD" sticker',
    })

    store.getState().editImageToPromptField("Subject", "a man with a beard")
    const edited = store.getState().imageToPrompt
    expect(edited.fields?.Subject).toBe("a man with a beard")
    expect(edited.result).toContain("Subject: a man with a beard")
    for (const line of STRUCTURED_REPLY.split("\n").filter(
      (l) => !l.startsWith("Subject:")
    )) {
      expect(edited.result).toContain(line)
    }
  })

  it("keeps the raw text when Structured output only partly parses", () => {
    const store = createTestStudioStore()
    const text = `Here is the breakdown:\n${STRUCTURED_REPLY}`
    const done = finishImageToPrompt(store, "structured", text)
    expect(done.fields).toBeNull()
    expect(done.result).toBe(text)
    store.getState().editImageToPromptField("Subject", "ignored")
    expect(store.getState().imageToPrompt.result).toBe(text)
  })

  it("JSON edits rewrite the JSON, including camera_shot", () => {
    const store = createTestStudioStore()
    const raw = JSON.stringify({
      subject: "a fox",
      camera_shot: "wide shot",
      colors: ["orange", "white"],
      negative_suggestions: ["blur"],
    })
    const done = finishImageToPrompt(store, "json", raw)
    expect(done.fields).toMatchObject({
      Subject: "a fox",
      Camera: "wide shot",
      Colors: "orange, white",
    })
    store.getState().editImageToPromptField("Camera", "close-up")
    expect(JSON.parse(store.getState().imageToPrompt.result)).toEqual({
      subject: "a fox",
      camera_shot: "close-up",
      colors: ["orange", "white"],
      negative_suggestions: ["blur"],
    })
  })

  it("Graphic design and General are plain text, so edits to them are what is sent", () => {
    const store = createTestStudioStore()
    const text = "Style: bold Swiss poster\nLayout: three-column grid"
    const done = finishImageToPrompt(store, "graphicDesign", text)
    expect(done.fields).toBeNull()
    expect(done.result).toBe(text)
    expect(finishImageToPrompt(store, "general", "plain").fields).toBeNull()
  })
})

describe("Prompt Tools job events", () => {
  function busyWith(store: Store, tip: string | null, pe: string | null) {
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        busy: true,
        jobId: tip,
      },
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: true,
        jobId: pe,
      },
    })
  }

  it("sends each event only to the tool whose job it is", () => {
    const store = createTestStudioStore()
    busyWith(store, "tip-a", "pe-a")
    const s = store.getState()

    s.handleToolJobProgress(
      toolEvent("pe-a", "run", { message: "Enhancing prompt…" })
    )
    expect(store.getState().promptEnhance.status).toBe("Enhancing prompt…")
    expect(store.getState().imageToPrompt.status).toBeNull()

    s.handleToolJobProgress(
      toolEvent("tip-a", "start", { message: "Starting runtime…" })
    )
    expect(store.getState().imageToPrompt.status).toBe("Starting runtime…")
    expect(store.getState().promptEnhance.status).toBe("Enhancing prompt…")

    s.handleToolJobProgress(
      toolEvent("pe-a", "done", {
        result: resultOf("a long prompt", "blurry, low quality"),
      })
    )
    expect(store.getState().promptEnhance).toMatchObject({
      busy: false,
      jobId: null,
      result: "a long prompt",
      negative: "blurry, low quality",
    })
    expect(notifySuccess).toHaveBeenCalledWith("Enhanced prompt ready")
    // The other tool is still running its own job.
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: true,
      jobId: "tip-a",
      result: "",
    })

    s.handleToolJobProgress(toolEvent("tip-a", "error", { message: "boom" }))
    expect(notifyHostError).toHaveBeenCalledWith("boom", "Prompt tool failed")
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: false,
      jobId: null,
      error: "boom",
    })
    expect(store.getState().promptEnhance.result).toBe("a long prompt")
  })

  it("ignores events of jobs no tool started", () => {
    const store = createTestStudioStore()
    const before = store.getState()
    before.handleToolJobProgress(toolEvent("stranger", "done"))
    before.handleToolJobProgress(toolEvent("stranger", "error"))
    expect(store.getState().imageToPrompt).toBe(before.imageToPrompt)
    expect(store.getState().promptEnhance).toBe(before.promptEnhance)
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("an empty result is an error, and a cancel goes back to idle", () => {
    const store = createTestStudioStore()
    busyWith(store, "tip-e", "pe-c")
    store.getState().handleToolJobProgress(toolEvent("tip-e", "done"))
    expect(store.getState().imageToPrompt.error).toBe("No prompt returned")
    expect(notifyError).toHaveBeenCalledWith("No prompt returned")
    store.getState().handleToolJobProgress(toolEvent("pe-c", "cancelled"))
    expect(store.getState().promptEnhance).toMatchObject({
      busy: false,
      jobId: null,
      error: null,
      status: null,
    })
  })

  it("moves the tool's bar with each token count, and drops it once the model is done", () => {
    const store = createTestStudioStore()
    busyWith(store, "tip-p", "pe-p")
    const s = store.getState()

    s.handleToolJobProgress(
      toolEvent("pe-p", "step", {
        message: "Thinking before answering…",
        step: 12,
        max: 4096,
      })
    )
    expect(store.getState().promptEnhance).toMatchObject({
      status: "Thinking before answering…",
      progress: { step: 12, max: 4096 },
    })
    // Only the tool whose job it is.
    expect(store.getState().imageToPrompt.progress).toBeNull()

    s.handleToolJobProgress(
      toolEvent("pe-p", "step", {
        message: "Thinking before answering…",
        step: 301,
        max: 4096,
      })
    )
    expect(store.getState().promptEnhance.progress).toEqual({
      step: 301,
      max: 4096,
    })

    // The model stopped well short of 4096: the next line takes the bar away.
    s.handleToolJobProgress(
      toolEvent("pe-p", "run", { message: "Freeing tool models from VRAM…" })
    )
    expect(store.getState().promptEnhance).toMatchObject({
      status: "Freeing tool models from VRAM…",
      progress: null,
    })

    s.handleToolJobProgress(
      toolEvent("pe-p", "step", {
        message: "Enhancing prompt…",
        step: 5,
        max: 1024,
      })
    )
    s.handleToolJobProgress(
      toolEvent("pe-p", "done", { result: resultOf("a fox") })
    )
    expect(store.getState().promptEnhance).toMatchObject({
      busy: false,
      progress: null,
    })
  })

  it("keeps the bar still while Cancel is pending", async () => {
    const store = createTestStudioStore()
    busyWith(store, "tip-c", null)
    store
      .getState()
      .handleToolJobProgress(
        toolEvent("tip-c", "step", { message: "Running…", step: 3, max: 1024 })
      )
    await store.getState().cancelImageToPromptTool()
    store
      .getState()
      .handleToolJobProgress(
        toolEvent("tip-c", "step", { message: "Running…", step: 9, max: 1024 })
      )
    expect(store.getState().imageToPrompt).toMatchObject({
      status: "Cancelling…",
      progress: { step: 3, max: 1024 },
    })
  })

  it("keeps the reasoning beside the result, apart from what is copied and sent", () => {
    const store = createTestStudioStore()
    busyWith(store, "tip-r", "pe-r")
    const s = store.getState()

    s.handleToolJobProgress(
      toolEvent("pe-r", "done", {
        result: resultOf("A red fox in snow."),
        reasoning: "\nThe user wants a fox; snow adds contrast.\n",
      })
    )
    expect(store.getState().promptEnhance).toMatchObject({
      result: "A red fox in snow.",
      reasoning: "The user wants a fox; snow adds contrast.",
    })

    // Thinking off: no reasoning, and a blank one counts as none.
    s.handleToolJobProgress(
      toolEvent("tip-r", "done", {
        result: resultOf("A cat."),
        reasoning: "  ",
      })
    )
    expect(store.getState().imageToPrompt).toMatchObject({
      result: "A cat.",
      reasoning: null,
    })
  })

  it("clears the last reasoning when a new run starts", async () => {
    host.isTauri.mockReturnValue(true)
    const store = createTestStudioStore()
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        input: "a fox",
        result: "old prompt",
        reasoning: "old reasoning",
      },
    })
    await store.getState().runPromptEnhanceTool()
    expect(store.getState().promptEnhance).toMatchObject({
      busy: true,
      reasoning: null,
      progress: null,
    })
  })

  it("keeps events that arrive before the run call returns, and replays them", async () => {
    host.isTauri.mockReturnValue(true)
    const run = deferredJob()
    host.runPromptEnhance.mockReturnValueOnce(run.promise)
    const store = createTestStudioStore()
    store.getState().patchPromptEnhance({ input: "a cat" })

    const pending = store.getState().runPromptEnhanceTool()
    // The worker failed the job before its id reached the screen.
    store
      .getState()
      .handleToolJobProgress(
        toolEvent("pe-early", "error", { message: "boom" })
      )
    expect(store.getState().promptEnhance.busy).toBe(true)

    run.resolve(makeJob({ id: "pe-early", kind: "prompt-tools" }))
    await pending
    expect(store.getState().promptEnhance).toMatchObject({
      busy: false,
      jobId: null,
      error: "boom",
    })
    expect(notifyHostError).toHaveBeenCalledWith("boom", "Enhance failed")
  })

  it("does not hand one tool's early events to the other tool", async () => {
    host.isTauri.mockReturnValue(true)
    const enhance = deferredJob()
    const caption = deferredJob()
    host.runPromptEnhance.mockReturnValueOnce(enhance.promise)
    host.runImageToPrompt.mockReturnValueOnce(caption.promise)
    const store = createTestStudioStore()
    store.getState().patchPromptEnhance({ input: "a cat" })
    store.getState().patchImageToPrompt({ imagePaths: ["/i.png"] })

    const runs = [
      store.getState().runPromptEnhanceTool(),
      store.getState().runImageToPromptTool(),
    ]
    store
      .getState()
      .handleToolJobProgress(
        toolEvent("tip-x", "run", { message: "Running image→prompt…" })
      )
    store
      .getState()
      .handleToolJobProgress(
        toolEvent("pe-x", "run", { message: "Enhancing prompt…" })
      )
    caption.resolve(makeJob({ id: "tip-x", kind: "prompt-tools" }))
    enhance.resolve(makeJob({ id: "pe-x", kind: "prompt-tools" }))
    await Promise.all(runs)

    expect(store.getState().imageToPrompt).toMatchObject({
      jobId: "tip-x",
      status: "Running image→prompt…",
    })
    expect(store.getState().promptEnhance).toMatchObject({
      jobId: "pe-x",
      status: "Enhancing prompt…",
    })
  })
})

describe("Prompt Tools cancel", () => {
  it("can cancel before the run call returns; the cancel goes out with the id", async () => {
    host.isTauri.mockReturnValue(true)
    const run = deferredJob()
    host.runImageToPrompt.mockReturnValueOnce(run.promise)
    const store = createTestStudioStore()
    store.getState().patchImageToPrompt({ imagePaths: ["/i.png"] })

    const pending = store.getState().runImageToPromptTool()
    await store.getState().cancelImageToPromptTool()
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: true,
      cancelling: true,
      status: "Cancelling…",
    })
    expect(host.cancelJob).not.toHaveBeenCalled()

    run.resolve(makeJob({ id: "tip-c", kind: "prompt-tools" }))
    await pending
    expect(host.cancelJob).toHaveBeenCalledWith("tip-c")
    // Host progress lines don't hide that Cancel is on its way.
    store
      .getState()
      .handleToolJobProgress(toolEvent("tip-c", "run", { message: "Running" }))
    expect(store.getState().imageToPrompt.status).toBe("Cancelling…")

    store.getState().handleToolJobProgress(toolEvent("tip-c", "cancelled"))
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: false,
      cancelling: false,
      jobId: null,
    })
  })

  it("a failed cancel is reported and Cancel can be pressed again", async () => {
    host.cancelJob.mockRejectedValueOnce(new Error("lane is busy"))
    const store = createTestStudioStore()
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: true,
        jobId: "pe-f",
        status: "Enhancing prompt…",
      },
    })
    await store.getState().cancelPromptEnhanceTool()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Couldn't cancel"
    )
    expect(store.getState().promptEnhance).toMatchObject({
      busy: true,
      cancelling: false,
      jobId: "pe-f",
    })

    await store.getState().cancelPromptEnhanceTool()
    expect(host.cancelJob).toHaveBeenLastCalledWith("pe-f")
    expect(store.getState().promptEnhance.cancelling).toBe(true)
  })

  it("does nothing when no job is running", async () => {
    const store = createTestStudioStore()
    await store.getState().cancelImageToPromptTool()
    await store.getState().cancelPromptEnhanceTool()
    expect(host.cancelJob).not.toHaveBeenCalled()
  })
})

describe("seedPromptEnhance (studio Enhance)", () => {
  it("never cancels or wipes a running enhance", () => {
    const store = createTestStudioStore()
    const running = {
      ...store.getState().promptEnhance,
      input: "old idea",
      busy: true,
      jobId: "pe-run",
      status: "Enhancing prompt…",
    }
    store.setState({ promptEnhance: running })
    store.getState().seedPromptEnhance("new idea")
    expect(host.cancelJob).not.toHaveBeenCalled()
    expect(store.getState().promptEnhance).toEqual(running)
    expect(notifyInfo).toHaveBeenCalledWith(
      "An enhance is already running",
      expect.any(String),
      "tools-enhance-busy"
    )
  })

  it("starts fresh, and Undo brings back the draft it cleared", () => {
    const store = createTestStudioStore()
    const draft = {
      ...store.getState().promptEnhance,
      input: "my draft",
      result: "my enhanced draft",
      negative: "blurry",
    }
    store.setState({ promptEnhance: draft })
    store.getState().seedPromptEnhance("  from studio  ")
    expect(store.getState().promptEnhance).toMatchObject({
      input: "from studio",
      result: "",
      negative: null,
    })

    const toast = vi.mocked(notify).mock.calls.at(-1)![0]
    expect(toast).toMatchObject({ title: "Prompt Enhancer started fresh" })
    toast.action!.onClick()
    expect(store.getState().promptEnhance).toEqual(draft)
  })

  it("offers no Undo when nothing was lost", () => {
    const store = createTestStudioStore()
    store.getState().seedPromptEnhance("hello")
    store.getState().seedPromptEnhance("hello")
    expect(notify).not.toHaveBeenCalled()
  })

  it("leaves the target on Auto, which the host maps from the active Blueprint", () => {
    const store = createTestStudioStore()
    store.setState({
      studioTab: "image",
      detail: makeBlueprintDetail({ id: "bp1", arch: "sdxl" }),
      selectedId: "bp1",
      blueprints: [makeBlueprint({ id: "bp1", category: "image" })],
      promptEnhance: { ...store.getState().promptEnhance, target: "flux" },
    })
    store.getState().seedPromptEnhance("x")
    expect(store.getState().promptEnhance.target).toBe("auto")
    store.setState({ detail: null, selectedId: null, blueprints: [] })
    store.getState().seedPromptEnhance("y")
    expect(store.getState().promptEnhance.target).toBe("auto")
  })

  it("keeps Think first, which is how to run and not part of the draft", () => {
    const store = createTestStudioStore()
    store.getState().patchPromptEnhance({ input: "old", thinking: true })
    store.getState().seedPromptEnhance("new idea")
    expect(store.getState().promptEnhance).toMatchObject({
      input: "new idea",
      thinking: true,
    })
  })
})

describe("setImageToPromptImage", () => {
  it("makes the new image the only one and lets go of the ones it replaces", () => {
    const store = createTestStudioStore()
    expect(store.getState().setImageToPromptImage("/up/upload_1.png")).toBe(
      true
    )
    expect(store.getState().imageToPrompt.imagePaths).toEqual([
      "/up/upload_1.png",
    ])
    expect(discardTempToolImage).not.toHaveBeenCalled()
    store.getState().addImageToPromptImages(["/up/upload_2.png"])
    // A hand-off from the gallery starts fresh: both uploads are let go.
    store.getState().setImageToPromptImage("/gallery/a.png")
    expect(discardTempToolImage).toHaveBeenCalledWith("/up/upload_1.png")
    expect(discardTempToolImage).toHaveBeenCalledWith("/up/upload_2.png")
    expect(store.getState().imageToPrompt.imagePaths).toEqual([
      "/gallery/a.png",
    ])
    store.getState().setImageToPromptImage(null)
    expect(discardTempToolImage).toHaveBeenCalledWith("/gallery/a.png")
    expect(store.getState().imageToPrompt.imagePaths).toEqual([])
  })

  it("is refused while a run is active, and lets go of the image that came in", () => {
    const store = createTestStudioStore()
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        imagePaths: ["/running.png"],
        busy: true,
      },
    })
    expect(store.getState().setImageToPromptImage("/up/upload_late.png")).toBe(
      false
    )
    expect(store.getState().setImageToPromptImage(null)).toBe(false)
    expect(store.getState().imageToPrompt.imagePaths).toEqual(["/running.png"])
    expect(discardTempToolImage).toHaveBeenCalledTimes(1)
    expect(discardTempToolImage).toHaveBeenCalledWith("/up/upload_late.png")
  })
})

describe("Image to Prompt image sets", () => {
  it("adds images in order, skips repeats, and removes one with its upload", () => {
    const store = createTestStudioStore()
    expect(
      store.getState().addImageToPromptImages(["/up/upload_1.png", "/g/a.png"])
    ).toBe(2)
    expect(store.getState().addImageToPromptImages(["/g/a.png"])).toBe(0)
    expect(store.getState().imageToPrompt.imagePaths).toEqual([
      "/up/upload_1.png",
      "/g/a.png",
    ])
    expect(store.getState().removeImageToPromptImage("/up/upload_1.png")).toBe(
      true
    )
    expect(store.getState().imageToPrompt.imagePaths).toEqual(["/g/a.png"])
    expect(discardTempToolImage).toHaveBeenCalledWith("/up/upload_1.png")
  })

  it("takes up to the cap and lets go of the uploads past it", () => {
    const store = createTestStudioStore()
    const six = Array.from(
      { length: IMAGE_TO_PROMPT_MAX_IMAGES },
      (_, i) => `/g/${i}.png`
    )
    expect(store.getState().addImageToPromptImages(six)).toBe(6)
    expect(store.getState().imageToPrompt.error).toBeNull()
    expect(store.getState().addImageToPromptImages(["/up/upload_7.png"])).toBe(
      0
    )
    expect(store.getState().imageToPrompt.imagePaths).toEqual(six)
    expect(discardTempToolImage).toHaveBeenCalledWith("/up/upload_7.png")
    expect(store.getState().imageToPrompt.error).toMatch(/up to 6 images/)
  })

  it("can't change while a run reads the images", () => {
    const store = createTestStudioStore()
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        imagePaths: ["/a.png", "/b.png"],
        busy: true,
      },
    })
    expect(store.getState().addImageToPromptImages(["/up/upload_x.png"])).toBe(
      0
    )
    expect(store.getState().removeImageToPromptImage("/a.png")).toBe(false)
    expect(store.getState().imageToPrompt.imagePaths).toEqual([
      "/a.png",
      "/b.png",
    ])
    expect(discardTempToolImage).toHaveBeenCalledTimes(1)
    expect(discardTempToolImage).toHaveBeenCalledWith("/up/upload_x.png")
  })

  it("sends every image in order with the mode", async () => {
    host.isTauri.mockReturnValue(true)
    const store = createTestStudioStore()
    store.getState().addImageToPromptImages(["/a.png", "/b.png", "/c.png"])
    store.getState().patchImageToPrompt({ imageMode: "each" })
    await store.getState().runImageToPromptTool()
    expect(host.runImageToPrompt).toHaveBeenLastCalledWith(
      expect.objectContaining({
        imagePaths: ["/a.png", "/b.png", "/c.png"],
        mode: "each",
      })
    )
  })

  it("splits a set's result into sections only in Common style", () => {
    const structured = "Subject: varies\nLighting: hard flash"
    for (const [imageMode, split] of [
      ["common", true],
      ["each", false],
      ["difference", false],
    ] as const) {
      const store = createTestStudioStore()
      store.setState({
        imageToPrompt: {
          ...store.getState().imageToPrompt,
          jobId: "tip-set",
          imagePaths: ["/a.png", "/b.png"],
          imageMode,
          format: "structured",
        },
      })
      store.getState().restoreToolJobs([
        makeJob({
          id: "tip-set",
          kind: "prompt-tools",
          status: "completed",
          paramsJson: JSON.stringify({
            imagePaths: ["/a.png", "/b.png"],
            result: resultOf(structured, null),
          }),
        }),
      ])
      const { fields, result } = store.getState().imageToPrompt
      expect(result).toBe(structured)
      if (split) expect(fields).toMatchObject({ Lighting: "hard flash" })
      else expect(fields).toBeNull()
    }
  })
})

describe("Prompt Tools runs", () => {
  it("send the active Image Blueprint's arch from /tools", async () => {
    host.isTauri.mockReturnValue(true)
    const store = createTestStudioStore()
    store.setState({
      studioTab: "tools",
      blueprints: [
        makeBlueprint({ id: "vid", category: "video", arch: "flux" }),
        makeBlueprint({ id: "img", category: "image", arch: "sdxl" }),
      ],
      selectedId: "img",
      detail: makeBlueprintDetail({ id: "img", arch: "sdxl" }),
    })
    store.getState().patchPromptEnhance({ input: "a cat" })
    await store.getState().runPromptEnhanceTool()
    expect(host.runPromptEnhance).toHaveBeenCalledWith(
      expect.objectContaining({ arch: "sdxl", target: "auto" })
    )

    // Detail still loading: the Blueprint row's arch is used, never a Flux guess.
    store.setState({
      detail: null,
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        imagePaths: ["/i.png"],
      },
    })
    await store.getState().runImageToPromptTool()
    expect(host.runImageToPrompt).toHaveBeenCalledWith(
      expect.objectContaining({ arch: "sdxl" })
    )
  })

  it("name the active model, or none before the models were checked", async () => {
    host.isTauri.mockReturnValue(true)
    const both = makePromptToolsModels({
      installed: ["qwen3.5-9b", "qwen3.5-4b"],
      active: "qwen3.5-9b",
    })
    const store = createTestStudioStore()
    store.getState().patchPromptEnhance({ input: "a cat" })
    // Not checked yet: the host runs its own active model.
    await store.getState().runPromptEnhanceTool()
    expect(host.runPromptEnhance).toHaveBeenLastCalledWith(
      expect.objectContaining({ model: null })
    )

    store.setState({
      promptToolsModels: both,
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        imagePaths: ["/i.png"],
      },
    })
    await store.getState().runImageToPromptTool()
    expect(host.runImageToPrompt).toHaveBeenLastCalledWith(
      expect.objectContaining({ model: "qwen3.5-9b" })
    )

    const other = createTestStudioStore()
    other.setState({ promptToolsModels: both })
    other.getState().patchPromptEnhance({ input: "a dog" })
    await other.getState().runPromptEnhanceTool()
    expect(host.runPromptEnhance).toHaveBeenLastCalledWith(
      expect.objectContaining({ prompt: "a dog", model: "qwen3.5-9b" })
    )
  })

  it("send each tool's own Think first choice, off by default", async () => {
    host.isTauri.mockReturnValue(true)
    const store = createTestStudioStore()
    store.getState().patchPromptEnhance({ input: "a cat" })
    store.getState().patchImageToPrompt({ imagePaths: ["/i.png"] })
    await store.getState().runPromptEnhanceTool()
    await store.getState().runImageToPromptTool()
    expect(host.runPromptEnhance).toHaveBeenLastCalledWith(
      expect.objectContaining({ thinking: false })
    )
    expect(host.runImageToPrompt).toHaveBeenLastCalledWith(
      expect.objectContaining({ thinking: false })
    )

    const other = createTestStudioStore()
    other.getState().patchPromptEnhance({ input: "a dog", thinking: true })
    other.getState().patchImageToPrompt({ imagePaths: ["/j.png"] })
    await other.getState().runPromptEnhanceTool()
    await other.getState().runImageToPromptTool()
    expect(host.runPromptEnhance).toHaveBeenLastCalledWith(
      expect.objectContaining({ prompt: "a dog", thinking: true })
    )
    expect(host.runImageToPrompt).toHaveBeenLastCalledWith(
      expect.objectContaining({ imagePaths: ["/j.png"], thinking: false })
    )

    const third = createTestStudioStore()
    third
      .getState()
      .patchImageToPrompt({ imagePaths: ["/k.png"], thinking: true })
    await third.getState().runImageToPromptTool()
    expect(host.runImageToPrompt).toHaveBeenLastCalledWith(
      expect.objectContaining({ imagePaths: ["/k.png"], thinking: true })
    )
  })

  it("check their input and the desktop app, and report a failed run call", async () => {
    expect(emptyStructuredFields()).toBeTruthy()
    const store = createTestStudioStore()

    await store.getState().runImageToPromptTool()
    expect(store.getState().imageToPrompt.error).toBe("Choose an image first.")
    store.getState().patchImageToPrompt({ imagePaths: ["/i.png"], error: null })
    await store.getState().runImageToPromptTool()
    expect(store.getState().imageToPrompt.error).toContain("desktop")

    await store.getState().runPromptEnhanceTool()
    expect(store.getState().promptEnhance.error).toBe(
      "Enter a prompt to enhance."
    )
    store.getState().patchPromptEnhance({ input: "x", error: null })
    await store.getState().runPromptEnhanceTool()
    expect(store.getState().promptEnhance.error).toContain("desktop")

    host.isTauri.mockReturnValue(true)
    host.runImageToPrompt.mockRejectedValueOnce("plain-fail")
    await store.getState().runImageToPromptTool()
    expect(notifyHostError).toHaveBeenCalledWith(
      "plain-fail",
      "Prompt tool failed"
    )
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: false,
      error: "plain-fail",
    })

    host.runPromptEnhance.mockRejectedValueOnce(new Error("fail"))
    await store.getState().runPromptEnhanceTool()
    expect(notifyHostError).toHaveBeenCalledWith(
      expect.any(Error),
      "Enhance failed"
    )

    await store.getState().runPromptEnhanceTool()
    expect(store.getState().promptEnhance).toMatchObject({
      busy: true,
      jobId: "pe1",
      status: "Waiting in queue…",
    })
    // Already running: a second press does not queue another job.
    await store.getState().runPromptEnhanceTool()
    expect(host.runPromptEnhance).toHaveBeenCalledTimes(2)
  })
})

describe("restoreToolJobs (after a restart)", () => {
  function waitingOn(store: Store, tip: string | null, pe: string | null) {
    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, jobId: tip },
      promptEnhance: { ...store.getState().promptEnhance, jobId: pe },
    })
  }

  it("shows a job still in the queue as running again", () => {
    const store = createTestStudioStore()
    waitingOn(store, "tip-q", "pe-p")
    store
      .getState()
      .restoreToolJobs([
        makeJob({ id: "tip-q", kind: "prompt-tools", status: "queued" }),
        makeJob({ id: "pe-p", kind: "prompt-tools", status: "paused" }),
      ])
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: true,
      jobId: "tip-q",
      status: "Waiting in queue…",
    })
    expect(store.getState().promptEnhance).toMatchObject({
      busy: true,
      status: "Paused",
    })
    // Its later events still reach the panel.
    store
      .getState()
      .handleToolJobProgress(
        toolEvent("tip-q", "done", { result: resultOf("caption") })
      )
    expect(store.getState().imageToPrompt.result).toBe("caption")
  })

  it("says a running job with Think first on is thinking", () => {
    const store = createTestStudioStore()
    waitingOn(store, "tip-r", "pe-r")
    store.getState().patchImageToPrompt({ thinking: true })
    store
      .getState()
      .restoreToolJobs([
        makeJob({ id: "tip-r", kind: "prompt-tools", status: "running" }),
        makeJob({ id: "pe-r", kind: "prompt-tools", status: "running" }),
      ])
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: true,
      status: "Thinking before answering…",
    })
    expect(store.getState().promptEnhance).toMatchObject({
      busy: true,
      status: "Running…",
    })
  })

  it("shows the result or error of a job that ended while nobody listened", () => {
    const store = createTestStudioStore()
    waitingOn(store, "tip-done", "pe-failed")
    store.getState().restoreToolJobs([
      makeJob({
        id: "tip-done",
        kind: "prompt-tools",
        status: "completed",
        paramsJson: JSON.stringify({
          imagePaths: ["/i.png"],
          result: resultOf("a red fox", "blurry"),
        }),
      }),
      makeJob({
        id: "pe-failed",
        kind: "prompt-tools",
        status: "failed",
        error: "ComfyUI stopped",
      }),
    ])
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: false,
      jobId: null,
      result: "a red fox",
      negative: "blurry",
    })
    expect(store.getState().promptEnhance).toMatchObject({
      busy: false,
      jobId: null,
      error: "ComfyUI stopped",
    })
  })

  it("lets go of a job that is gone, cancelled, or not a Prompt Tools job", () => {
    const store = createTestStudioStore()
    waitingOn(store, "tip-gone", "pe-cancelled")
    store.getState().restoreToolJobs([
      makeJob({
        id: "pe-cancelled",
        kind: "prompt-tools",
        status: "cancelled",
      }),
    ])
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: false,
      jobId: null,
    })
    expect(store.getState().promptEnhance).toMatchObject({
      busy: false,
      jobId: null,
      error: null,
    })

    waitingOn(store, "gen", null)
    store
      .getState()
      .restoreToolJobs([
        makeJob({ id: "gen", kind: "generate", status: "queued" }),
      ])
    expect(store.getState().imageToPrompt.jobId).toBeNull()
  })

  it("does not undo an ending that arrived before the job list", () => {
    const store = createTestStudioStore()
    waitingOn(store, "tip-race", null)
    store
      .getState()
      .handleToolJobProgress(
        toolEvent("tip-race", "done", { result: resultOf("fresh") })
      )
    store
      .getState()
      .restoreToolJobs([
        makeJob({ id: "tip-race", kind: "prompt-tools", status: "running" }),
      ])
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: false,
      jobId: null,
      result: "fresh",
    })
  })

  it("leaves alone a run started while the job list was loading", () => {
    const store = createTestStudioStore()
    // The panel already started a new run and claimed its job, which the older job
    // list does not have.
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        busy: true,
        jobId: "tip-new",
        status: "Waiting in queue…",
      },
    })
    store.getState().restoreToolJobs([])
    expect(store.getState().imageToPrompt).toMatchObject({
      busy: true,
      jobId: "tip-new",
      status: "Waiting in queue…",
    })
  })
})
