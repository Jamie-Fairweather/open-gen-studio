import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { blueprintSession } from "@/lib/blueprint-session/state"

const host = vi.hoisted(() => ({
  isTauri: vi.fn(() => true),
  setSetting: vi.fn(async (_key: string, _value: string) => {}),
}))

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

import {
  bindSessionPersist,
  currentToolsPath,
  filterSessionLoras,
  flushPersistImageSession,
  flushPersistSession,
  flushPersistToolsSession,
  isKnownToolsPath,
  overlayControlValues,
  overlaySessionControls,
  parseStudioSession,
  resolveSessionUpscaleModelId,
  schedulePersistImageSession,
  schedulePersistSession,
  schedulePersistToolsSession,
  serializeStudioSession,
  flushPendingSessionWrites,
  type SessionPersistSource,
} from "./session-persist"

function source(
  partial: Partial<SessionPersistSource> = {}
): SessionPersistSource {
  return {
    sessionLoaded: true,
    detail: null,
    prompt: "p",
    aspectId: "1:1",
    sideLength: 1024,
    controlValues: { seed: 1 },
    loraStack: [{ id: "l", strength: 0.5 }],
    upscaleEnabled: false,
    upscaleModelId: "4x-UltraSharp",
    usduEnabled: false,
    usduScale: 2,
    usduSteps: 8,
    usduDenoise: 0.15,
    selectedGalleryId: null,
    followLive: true,
    batchCount: 1,
    startImage: null,
    varyStrength: 0.6,
    editMode: false,
    layoutBoxes: [],
    imageToPrompt: {
      imagePaths: [],
      imageMode: "common",
      format: "general",
      target: "auto",
      result: "",
      negative: null,
      fields: null,
      galleryOpen: false,
      thinking: false,
      jobId: null,
    },
    promptEnhance: {
      input: "",
      result: "",
      negative: null,
      target: "auto",
      mode: "expand",
      styleLook: "cinematic",
      thinking: false,
      jobId: null,
    },
    ...partial,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  vi.useFakeTimers()
  blueprintSession.suppressImagePersist = false
  blueprintSession.pendingSession = null
  host.isTauri.mockReturnValue(true)
  bindSessionPersist(() => source())
})

afterEach(() => {
  vi.useRealTimers()
  blueprintSession.suppressImagePersist = true
})

describe("session-persist", () => {
  it("restores only /tools paths the app has", () => {
    expect(isKnownToolsPath(null)).toBe(false)
    expect(isKnownToolsPath("/tools")).toBe(true)
    expect(currentToolsPath()).toBeNull()

    const prev = globalThis.window
    // @ts-expect-error test shim
    globalThis.window = { location: { pathname: "/tools/image-to-prompt" } }
    expect(currentToolsPath()).toBe("/tools/image-to-prompt")
    // @ts-expect-error test shim
    globalThis.window = { location: { pathname: "/image" } }
    expect(currentToolsPath()).toBeNull()
    globalThis.window = prev
  })

  it("a saved value that isn't a session of this version reads as none", () => {
    expect(parseStudioSession(null)).toBeNull()
    expect(parseStudioSession("")).toBeNull()
    expect(parseStudioSession("{")).toBeNull()
    expect(parseStudioSession(JSON.stringify({ v: 2 }))).toBeNull()
  })

  it("round-trips what it saves", () => {
    const saved = serializeStudioSession(source({ usduScale: 4 }))
    expect(parseStudioSession(JSON.stringify(saved))).toMatchObject({
      usduScale: 4,
      prompt: "p",
      loraStack: [{ id: "l", strength: 0.5 }],
    })
  })

  it("a damaged session keeps what is usable and drops the rest", () => {
    expect(
      parseStudioSession(
        JSON.stringify({
          v: 1,
          usduScale: 4,
          toolsPath: "/tools",
          selectedGalleryId: "gal-1",
          loraStack: [
            { id: "a", strength: 1 },
            null,
            { id: "", strength: 1 },
            { id: "b", strength: "x" },
          ],
          controlValues: null,
          imageToPrompt: {
            imagePath: "/img.png",
            previewUrl: "/prev.png",
            format: "nope",
            target: "nope",
            fields: { Subject: "x" },
            negative: "bad",
          },
          promptEnhance: { mode: "", styleLook: "", negative: "neg" },
          upscaleModelId: "",
          aspectId: "",
        })
      )
    ).toMatchObject({
      v: 1,
      usduScale: 4,
      toolsPath: "/tools",
      aspectId: "1:1",
      selectedGalleryId: "gal-1",
      loraStack: [{ id: "a", strength: 1 }],
      imageToPrompt: {
        imagePaths: ["/img.png"],
        negative: "bad",
      },
      promptEnhance: { negative: "neg" },
    })
  })

  it("values of the wrong type read as empty, and an unknown tools page as none", () => {
    expect(
      parseStudioSession(
        JSON.stringify({
          v: 1,
          toolsPath: "/nope",
          imageToPrompt: {
            imagePath: 1,
            previewUrl: 1,
            negative: 1,
            galleryOpen: 1,
          },
          promptEnhance: { negative: 1 },
          selectedGalleryId: 1,
        })
      )
    ).toMatchObject({
      toolsPath: null,
      selectedGalleryId: null,
      imageToPrompt: {
        imagePaths: [],
        negative: null,
      },
      promptEnhance: { negative: null },
    })
  })

  it("follows Live unless the session turned it off", () => {
    const followLive = (value: unknown) =>
      parseStudioSession(JSON.stringify({ v: 1, followLive: value }))
        ?.followLive
    expect(followLive(true)).toBe(true)
    expect(followLive("yes")).toBe(true)
    expect(followLive(false)).toBe(false)
  })

  it("saved control values fill only the Blueprint's own controls", () => {
    expect(overlayControlValues({ a: 1 }, { a: 2, b: 3 }, ["a"])).toEqual({
      a: 2,
    })
    expect(
      overlaySessionControls(
        { a: 1 },
        parseStudioSession(JSON.stringify({ v: 1, controlValues: { a: 9 } }))!,
        ["a"]
      )
    ).toEqual({ a: 9 })
  })

  it("a saved LoRA that is gone is dropped, and a missing upscaler falls back to the default", () => {
    expect(
      filterSessionLoras(
        [
          { id: "a", strength: 1 },
          { id: "gone", strength: 1 },
        ],
        new Set(["a"])
      )
    ).toEqual([{ id: "a", strength: 1 }])
    expect(resolveSessionUpscaleModelId("x", new Set(["x"]))).toBe("x")
    expect(
      resolveSessionUpscaleModelId("missing", new Set(["4x-nomos2-hq-dat2"]))
    ).toBe("4x-nomos2-hq-dat2")
    expect(resolveSessionUpscaleModelId("", new Set())).toBe(
      "4x-nomos2-hq-dat2"
    )
    // Before the model list has loaded, the saved id is kept.
    expect(resolveSessionUpscaleModelId("keep", new Set())).toBe("keep")
    // A saved model the list lost falls back to this machine's default.
    const known = new Set(["4x-nomos2-hq-dat2", "seedvr2-3b"])
    expect(resolveSessionUpscaleModelId("missing", known, "seedvr2-3b")).toBe(
      "seedvr2-3b"
    )
    expect(
      resolveSessionUpscaleModelId("4x-nomos2-hq-dat2", known, "seedvr2-3b")
    ).toBe("4x-nomos2-hq-dat2")
  })

  it("edits are written once after a pause, or at once on flush", () => {
    schedulePersistSession()
    schedulePersistSession()
    flushPersistSession()
    const flushed = host.setSetting.mock.calls.length
    expect(flushed).toBeGreaterThan(0)
    vi.advanceTimersByTime(400)
    // The flush took the waiting edit; the timer writes nothing more.
    expect(host.setSetting).toHaveBeenCalledTimes(flushed)

    host.setSetting.mockClear()
    schedulePersistToolsSession()
    expect(host.setSetting).not.toHaveBeenCalled()
    vi.advanceTimersByTime(400)
    expect(host.setSetting).toHaveBeenCalledTimes(1)
  })

  it("a failed write stays quiet and the next edit writes again", async () => {
    host.setSetting.mockRejectedValueOnce(new Error("x"))
    flushPersistToolsSession()
    await vi.runAllTimersAsync()
    flushPersistToolsSession()
    expect(host.setSetting).toHaveBeenCalledTimes(2)
  })

  it("writes nothing outside the desktop app or with no studio bound", () => {
    host.isTauri.mockReturnValue(false)
    schedulePersistSession()
    flushPersistSession()
    vi.advanceTimersByTime(400)
    expect(host.setSetting).not.toHaveBeenCalled()

    host.isTauri.mockReturnValue(true)
    bindSessionPersist(null as never)
    flushPersistSession()
    bindSessionPersist(() => null as never)
    schedulePersistSession()
    vi.advanceTimersByTime(400)
    expect(host.setSetting).not.toHaveBeenCalled()
  })

  it("image edits wait while a restored session is being merged; tools edits still save", () => {
    blueprintSession.suppressImagePersist = true
    schedulePersistImageSession()
    flushPersistImageSession()
    vi.advanceTimersByTime(400)
    expect(host.setSetting).not.toHaveBeenCalled()
    flushPersistToolsSession()
    expect(host.setSetting).toHaveBeenCalledTimes(1)
  })

  it("writes nothing until the saved session has been loaded", () => {
    let loaded = false
    bindSessionPersist(() => source({ sessionLoaded: loaded, prompt: "" }))
    flushPersistToolsSession()
    flushPersistImageSession()
    schedulePersistSession()
    vi.advanceTimersByTime(400)
    expect(host.setSetting).not.toHaveBeenCalled()

    loaded = true
    flushPersistToolsSession()
    expect(host.setSetting).toHaveBeenCalledTimes(1)
  })

  it("records the loaded Blueprint id with its controls", () => {
    bindSessionPersist(() => source({ detail: { id: "bp-7" } }))
    flushPersistImageSession()
    const payload = JSON.parse(String(host.setSetting.mock.calls[0]?.[1]))
    expect(payload).toMatchObject({
      blueprintId: "bp-7",
      controlValues: { seed: 1 },
    })
  })

  it("flushes a debounced edit on close, once, and nothing when idle", async () => {
    await flushPendingSessionWrites()
    expect(host.setSetting).not.toHaveBeenCalled()

    schedulePersistImageSession()
    schedulePersistToolsSession()
    await flushPendingSessionWrites()
    expect(host.setSetting).toHaveBeenCalledTimes(1)
    // Timers were cleared: nothing else lands later.
    vi.advanceTimersByTime(400)
    expect(host.setSetting).toHaveBeenCalledTimes(1)

    // Image gated by a pending session: the tools write still goes out.
    blueprintSession.suppressImagePersist = true
    blueprintSession.pendingSession = null
    schedulePersistToolsSession()
    await flushPendingSessionWrites()
    expect(host.setSetting).toHaveBeenCalledTimes(2)
  })

  it("gates image persist and still writes tools from pending image", () => {
    host.setSetting.mockClear()
    blueprintSession.suppressImagePersist = true
    blueprintSession.pendingSession = parseStudioSession(
      JSON.stringify({
        v: 1,
        blueprintId: "bp-saved",
        prompt: "pending-prompt",
        aspectId: "16:9",
        sideLength: 768,
      })
    )
    schedulePersistImageSession()
    flushPersistImageSession()
    expect(host.setSetting).not.toHaveBeenCalled()

    flushPersistToolsSession()
    expect(host.setSetting).toHaveBeenCalled()
    const payload = JSON.parse(
      String(host.setSetting.mock.calls.at(-1)?.[1] ?? "{}")
    )
    expect(payload.prompt).toBe("pending-prompt")
    expect(payload.aspectId).toBe("16:9")
    expect(payload.blueprintId).toBe("bp-saved")
    // Tools fields still come from the live store.
    expect(payload.promptEnhance).toMatchObject({ mode: "expand" })

    host.setSetting.mockClear()
    schedulePersistToolsSession()
    vi.advanceTimersByTime(400)
    expect(host.setSetting).toHaveBeenCalled()

    blueprintSession.suppressImagePersist = false
    blueprintSession.pendingSession = null
    host.setSetting.mockClear()
    schedulePersistImageSession()
    vi.advanceTimersByTime(400)
    expect(host.setSetting).toHaveBeenCalled()
  })
})
