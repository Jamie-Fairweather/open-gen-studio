import { describe, expect, it } from "vitest"
import {
  currentToolsPath,
  isKnownToolsPath,
  parseToolsSessionFields,
  serializeToolsSession,
} from "./index"

describe("tools-session job ids", () => {
  it("keeps the job each panel waits on, so a restart can find it", () => {
    const parsed = parseToolsSessionFields({
      imageToPrompt: { jobId: "tip-1" },
      promptEnhance: { jobId: "" },
    })
    expect(parsed.imageToPrompt.jobId).toBe("tip-1")
    expect(parsed.promptEnhance.jobId).toBeNull()
    expect(parseToolsSessionFields({}).imageToPrompt.jobId).toBeNull()

    const ser = serializeToolsSession({
      imageToPrompt: { ...parsed.imageToPrompt },
      promptEnhance: { ...parsed.promptEnhance, jobId: "pe-2" },
    })
    expect(ser.imageToPrompt.jobId).toBe("tip-1")
    expect(ser.promptEnhance.jobId).toBe("pe-2")
  })
})

describe("tools-session uploads", () => {
  it("never saves an Image to Prompt upload, which is deleted at launch", () => {
    const upload = "C:\\Lib\\prompt-tools\\upload_abc.png"
    const parsed = parseToolsSessionFields({
      imageToPrompt: { imagePath: upload, previewUrl: "asset://x" },
    })
    expect(parsed.imageToPrompt.imagePath).toBeNull()
    expect(parsed.imageToPrompt.previewUrl).toBeNull()

    const fromGallery = parseToolsSessionFields({
      imageToPrompt: { imagePath: "C:/Lib/gallery/a.png", previewUrl: "p" },
    }).imageToPrompt
    expect(fromGallery.imagePath).toBe("C:/Lib/gallery/a.png")

    const ser = serializeToolsSession({
      imageToPrompt: { ...fromGallery, imagePath: upload, previewUrl: "p" },
      promptEnhance: parseToolsSessionFields({}).promptEnhance,
    })
    expect(ser.imageToPrompt.imagePath).toBeNull()
    expect(ser.imageToPrompt.previewUrl).toBeNull()
    expect(
      serializeToolsSession({
        imageToPrompt: fromGallery,
        promptEnhance: parseToolsSessionFields({}).promptEnhance,
      }).imageToPrompt.imagePath
    ).toBe("C:/Lib/gallery/a.png")
  })
})

describe("tools-session", () => {
  it("rebuilds section editors from the saved result, not stale saved fields", () => {
    const parsed = parseToolsSessionFields({
      imageToPrompt: {
        format: "structured",
        result: "Subject: a fox\nPose: sitting, facing left",
        // Older builds saved fields that never reached the text.
        fields: { Subject: "edited elsewhere", Mood: "calm" },
      },
    })
    expect(parsed.imageToPrompt.fields).toMatchObject({
      Subject: "a fox",
      Pose: "sitting, facing left",
    })
    expect(parsed.imageToPrompt.fields).not.toHaveProperty("Mood")

    expect(
      parseToolsSessionFields({
        imageToPrompt: {
          format: "graphicDesign",
          result: "Style: bold poster",
          fields: { Style: "bold poster" },
        },
      }).imageToPrompt.fields
    ).toBeNull()
  })

  it("knows tools routes and parses persisted tool fields", () => {
    expect(isKnownToolsPath(null)).toBe(false)
    expect(isKnownToolsPath("/tools")).toBe(true)
    expect(currentToolsPath()).toBeNull()

    const prev = globalThis.window
    // @ts-expect-error test shim
    globalThis.window = { location: { pathname: "/tools/image-to-prompt" } }
    expect(currentToolsPath()).toBe("/tools/image-to-prompt")
    // @ts-expect-error restore
    globalThis.window = { location: { pathname: "/image" } }
    expect(currentToolsPath()).toBeNull()
    globalThis.window = prev

    const parsed = parseToolsSessionFields({
      toolsPath: "/tools",
      imageToPrompt: {
        imagePath: "/img.png",
        previewUrl: "/prev.png",
        format: "nope",
        target: "nope",
        fields: { Subject: "x" },
        negative: "bad",
      },
      promptEnhance: { mode: "", styleLook: "", negative: "neg" },
    })
    expect(parsed).toMatchObject({
      toolsPath: "/tools",
      imageToPrompt: {
        imagePath: "/img.png",
        previewUrl: "/prev.png",
        negative: "bad",
        format: "general",
        target: "auto",
      },
      promptEnhance: {
        negative: "neg",
        mode: "expand",
        styleLook: "cinematic",
      },
    })

    expect(
      parseToolsSessionFields({
        toolsPath: "/nope",
        imageToPrompt: {
          imagePath: 1,
          previewUrl: 1,
          negative: 1,
          galleryOpen: 1,
        },
        promptEnhance: { negative: 1 },
      })
    ).toMatchObject({
      toolsPath: null,
      imageToPrompt: {
        imagePath: null,
        previewUrl: null,
        negative: null,
      },
      promptEnhance: { negative: null },
    })

    expect(
      parseToolsSessionFields({
        imageToPrompt: { format: "structured", target: "flux" },
        promptEnhance: { target: "zImageKrea" },
      }).imageToPrompt
    ).toMatchObject({ format: "structured", target: "flux" })
    expect(
      parseToolsSessionFields({
        imageToPrompt: { format: "graphicDesign", target: "ideogram" },
      }).imageToPrompt
    ).toMatchObject({ format: "graphicDesign", target: "ideogram" })
    expect(
      parseToolsSessionFields({
        imageToPrompt: { format: "json", target: "qwenImage" },
      }).imageToPrompt
    ).toMatchObject({ format: "json", target: "qwenImage" })
    expect(
      parseToolsSessionFields({
        imageToPrompt: { target: "stableDiffusion" },
      }).imageToPrompt.target
    ).toBe("stableDiffusion")

    const ser = serializeToolsSession({
      imageToPrompt: {
        imagePath: null,
        previewUrl: null,
        format: "general",
        target: "auto",
        result: "",
        negative: null,
        fields: null,
        galleryOpen: false,
        jobId: null,
      },
      promptEnhance: {
        input: "",
        result: "",
        negative: null,
        target: "auto",
        mode: "expand",
        styleLook: "cinematic",
        seeded: false,
        jobId: null,
      },
    })
    expect(ser.toolsPath).toBeNull()
    expect(ser.imageToPrompt.format).toBe("general")
  })
})
