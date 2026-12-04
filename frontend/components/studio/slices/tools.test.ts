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

import { notifyHostError } from "@/lib/host-error"
import { notifySuccess } from "@/lib/notify"
import { createTestStudioStore } from "@/test/create-test-store"
import { emptyStructuredFields } from "./tools"

beforeEach(() => vi.clearAllMocks())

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
  store: ReturnType<typeof createTestStudioStore>,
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
  store.getState().handleToolJobProgress({
    jobId: "tip-sections",
    stage: "done",
    text,
  } as never)
  return store.getState().imageToPrompt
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

  it("Graphic design is plain text, so edits to it are what is sent", () => {
    const store = createTestStudioStore()
    const text = "Style: bold Swiss poster\nLayout: three-column grid"
    const done = finishImageToPrompt(store, "graphicDesign", text)
    expect(done.fields).toBeNull()
    expect(done.result).toBe(text)
  })
})

describe("createToolsSlice", () => {
  it("patches, run/cancel, and progress handlers", async () => {
    expect(emptyStructuredFields()).toBeTruthy()

    const store = createTestStudioStore()
    const s = store.getState()
    s.patchImageToPrompt({ imagePath: "/i.png" })
    s.patchPromptEnhance({ input: "x" })
    s.setImageToPrompt((p) => ({ ...p, format: "json" }))
    s.setPromptEnhance((p) => ({ ...p, mode: "style" }))

    store.setState({
      detail: { id: "bp1", arch: "flux", controls: [] } as never,
      selectedId: "bp1",
      blueprints: [{ id: "bp1", category: "image" } as never],
    })
    s.seedPromptEnhance("  hello  ")
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: true,
        jobId: "old",
      },
    })
    store.getState().seedPromptEnhance("again")
    expect(host.cancelJob).toHaveBeenCalledWith("old")

    store.setState({
      detail: null,
      selectedId: null,
      blueprints: [],
    })
    store.getState().seedPromptEnhance("no arch")
    expect(store.getState().promptEnhance.target).toBe("auto")

    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, busy: true },
    })
    store.getState().handlePromptToolsStatus("s1")
    expect(store.getState().imageToPrompt.status).toBe("s1")
    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, busy: false },
      promptEnhance: { ...store.getState().promptEnhance, busy: true },
    })
    store.getState().handlePromptToolsStatus("s2")
    store.setState({
      promptEnhance: { ...store.getState().promptEnhance, busy: false },
    })
    store.getState().handlePromptToolsStatus("s3")

    expect(
      store.getState().handleToolJobProgress({ jobId: "nope" } as never)
    ).toBe(false)

    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        jobId: "tip1",
        format: "structured",
      },
    })
    store.getState().handleToolJobProgress({
      jobId: "tip1",
      stage: "run",
      message: "working",
    } as never)
    store.getState().handleToolJobProgress({
      jobId: "tip1",
      stage: "done",
      result: { prompt: "Subject: cat", negative: "n" },
    } as never)
    expect(notifySuccess).toHaveBeenCalled()

    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, jobId: "tip2" },
    })
    store.getState().handleToolJobProgress({
      jobId: "tip2",
      stage: "done",
    } as never)
    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, jobId: "tip3" },
    })
    store.getState().handleToolJobProgress({
      jobId: "tip3",
      stage: "error",
      message: "",
    } as never)
    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, jobId: "tip4" },
    })
    store.getState().handleToolJobProgress({
      jobId: "tip4",
      stage: "cancelled",
    } as never)

    store.setState({
      promptEnhance: { ...store.getState().promptEnhance, jobId: "pe1" },
    })
    store.getState().handleToolJobProgress({
      jobId: "pe1",
      stage: "run",
      message: "e",
    } as never)
    store.getState().handleToolJobProgress({
      jobId: "pe1",
      stage: "done",
      text: "enhanced",
    } as never)
    store.setState({
      promptEnhance: { ...store.getState().promptEnhance, jobId: "pe2" },
    })
    store.getState().handleToolJobProgress({
      jobId: "pe2",
      stage: "done",
    } as never)
    store.setState({
      promptEnhance: { ...store.getState().promptEnhance, jobId: "pe3" },
    })
    store.getState().handleToolJobProgress({
      jobId: "pe3",
      stage: "error",
    } as never)
    store.setState({
      promptEnhance: { ...store.getState().promptEnhance, jobId: "pe4" },
    })
    store.getState().handleToolJobProgress({
      jobId: "pe4",
      stage: "cancelled",
    } as never)

    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        busy: true,
        imagePath: "/i.png",
      },
    })
    await store.getState().runImageToPromptTool()
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        busy: false,
        imagePath: null,
      },
    })
    await store.getState().runImageToPromptTool()
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        imagePath: "/i.png",
        error: null,
      },
    })
    await store.getState().runImageToPromptTool()
    expect(store.getState().imageToPrompt.error).toContain("desktop")

    host.isTauri.mockReturnValue(true)
    await store.getState().runImageToPromptTool()
    host.runImageToPrompt.mockRejectedValueOnce(new Error("fail"))
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        busy: false,
        imagePath: "/i.png",
      },
    })
    await store.getState().runImageToPromptTool()
    expect(notifyHostError).toHaveBeenCalled()

    host.runImageToPrompt.mockRejectedValueOnce("plain-fail")
    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        busy: false,
        imagePath: "/i.png",
      },
    })
    await store.getState().runImageToPromptTool()
    expect(notifyHostError).toHaveBeenCalledWith(
      "plain-fail",
      "Prompt tool failed"
    )
    expect(store.getState().imageToPrompt.error).toBe("plain-fail")

    host.isTauri.mockReturnValue(false)
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: true,
        input: "x",
      },
    })
    await store.getState().runPromptEnhanceTool()
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: false,
        input: "  ",
      },
    })
    await store.getState().runPromptEnhanceTool()
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        input: "prompt",
      },
    })
    await store.getState().runPromptEnhanceTool()
    host.isTauri.mockReturnValue(true)
    await store.getState().runPromptEnhanceTool()
    host.runPromptEnhance.mockRejectedValueOnce(new Error("fail"))
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: false,
        input: "prompt",
      },
    })
    await store.getState().runPromptEnhanceTool()
    host.runPromptEnhance.mockRejectedValueOnce("x")
    store.setState({
      promptEnhance: {
        ...store.getState().promptEnhance,
        busy: false,
        input: "prompt",
      },
    })
    await store.getState().runPromptEnhanceTool()

    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, jobId: "c1" },
      promptEnhance: { ...store.getState().promptEnhance, jobId: "c2" },
    })
    await store.getState().cancelImageToPromptTool()
    await store.getState().cancelPromptEnhanceTool()
    store.setState({
      imageToPrompt: { ...store.getState().imageToPrompt, jobId: null },
      promptEnhance: { ...store.getState().promptEnhance, jobId: null },
    })
    await store.getState().cancelImageToPromptTool()
    await store.getState().cancelPromptEnhanceTool()

    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        jobId: "tip5",
        format: "graphicDesign",
      },
    })
    store.getState().handleToolJobProgress({
      jobId: "tip5",
      stage: "done",
      text: "Subject: x",
    } as never)

    store.setState({
      imageToPrompt: {
        ...store.getState().imageToPrompt,
        jobId: "tip6",
        format: "general",
      },
    })
    store.getState().handleToolJobProgress({
      jobId: "tip6",
      stage: "done",
      text: "plain prompt",
    } as never)
    expect(store.getState().imageToPrompt.fields).toBeNull()
  })
})
