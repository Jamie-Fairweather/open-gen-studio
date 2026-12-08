import { describe, expect, it } from "vitest"
import {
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
      imageToPrompt: parsed.imageToPrompt,
      promptEnhance: { ...parsed.promptEnhance, jobId: "pe-2" },
    })
    expect(ser.imageToPrompt.jobId).toBe("tip-1")
    expect(ser.promptEnhance.jobId).toBe("pe-2")
  })
})

describe("tools-session Think first", () => {
  it("saves each tool's choice, and is off for a session from an older build", () => {
    const old = parseToolsSessionFields({
      imageToPrompt: { format: "json" },
      promptEnhance: { input: "x", thinking: "yes" },
    })
    expect(old.imageToPrompt.thinking).toBe(false)
    expect(old.promptEnhance.thinking).toBe(false)

    const ser = serializeToolsSession({
      imageToPrompt: { ...old.imageToPrompt, thinking: true },
      promptEnhance: { ...old.promptEnhance, thinking: false },
    })
    expect(ser.imageToPrompt.thinking).toBe(true)
    expect(ser.promptEnhance.thinking).toBe(false)

    const back = parseToolsSessionFields(JSON.parse(JSON.stringify(ser)))
    expect(back.imageToPrompt.thinking).toBe(true)
    expect(back.promptEnhance.thinking).toBe(false)
  })
})

describe("tools-session reasoning", () => {
  it("never saves the model's reasoning or a run's progress", () => {
    const base = parseToolsSessionFields({})
    // What the live store holds besides the saved fields.
    const live = {
      reasoning: "private chain of thought",
      progress: { step: 12, max: 4096 },
    }
    const ser = serializeToolsSession({
      imageToPrompt: { ...base.imageToPrompt, ...live },
      promptEnhance: { ...base.promptEnhance, ...live },
    })
    const saved = JSON.stringify(ser)
    expect(saved).not.toContain("private chain of thought")
    expect(saved).not.toContain("reasoning")
    expect(saved).not.toContain("progress")
  })
})

describe("tools-session uploads", () => {
  it("never saves an Image to Prompt upload, which is deleted at launch", () => {
    const upload = "C:\\Lib\\prompt-tools\\upload_abc.png"
    const parsed = parseToolsSessionFields({
      imageToPrompt: { imagePath: upload, previewUrl: "asset://x" },
    })
    expect(parsed.imageToPrompt.imagePaths).toEqual([])

    const fromGallery = parseToolsSessionFields({
      imageToPrompt: { imagePath: "C:/Lib/gallery/a.png", previewUrl: "p" },
    }).imageToPrompt
    expect(fromGallery.imagePaths).toEqual(["C:/Lib/gallery/a.png"])

    // A set keeps its gallery images and drops its uploads.
    const ser = serializeToolsSession({
      imageToPrompt: {
        ...fromGallery,
        imagePaths: [
          upload,
          "C:/Lib/gallery/a.png",
          upload.replace("abc", "d"),
        ],
      },
      promptEnhance: parseToolsSessionFields({}).promptEnhance,
    })
    expect(ser.imageToPrompt.imagePaths).toEqual(["C:/Lib/gallery/a.png"])
    expect(
      serializeToolsSession({
        imageToPrompt: { ...fromGallery, imagePaths: [upload] },
        promptEnhance: parseToolsSessionFields({}).promptEnhance,
      }).imageToPrompt.imagePaths
    ).toEqual([])
  })
})

describe("tools-session image sets", () => {
  it("saves and restores every image in order, with the mode", () => {
    const paths = [
      "C:/Lib/gallery/a.png",
      "D:/Photos/b.jpg",
      "C:/Lib/gallery/c.webp",
    ]
    const ser = serializeToolsSession({
      imageToPrompt: {
        ...parseToolsSessionFields({}).imageToPrompt,
        imagePaths: paths,
        imageMode: "difference",
      },
      promptEnhance: parseToolsSessionFields({}).promptEnhance,
    })
    expect(ser.imageToPrompt.imagePaths).toEqual(paths)
    expect(ser.imageToPrompt.imageMode).toBe("difference")
    expect(ser.imageToPrompt).not.toHaveProperty("imagePath")

    const back = parseToolsSessionFields(
      JSON.parse(JSON.stringify(ser))
    ).imageToPrompt
    expect(back.imagePaths).toEqual(paths)
    expect(back.imageMode).toBe("difference")
  })

  it("reads a session from an older build as one image in Common style", () => {
    const old = parseToolsSessionFields({
      imageToPrompt: { imagePath: "C:/Lib/gallery/a.png", format: "general" },
    }).imageToPrompt
    expect(old.imagePaths).toEqual(["C:/Lib/gallery/a.png"])
    expect(old.imageMode).toBe("common")
    expect(parseToolsSessionFields({}).imageToPrompt.imagePaths).toEqual([])
  })

  it("drops junk, repeats and anything past the cap from a saved list", () => {
    const parsed = parseToolsSessionFields({
      imageToPrompt: {
        imagePaths: [
          "/a.png",
          7,
          "",
          "/a.png",
          "/b.png",
          "/c.png",
          "/d.png",
          "/e.png",
          "/f.png",
          "/g.png",
        ],
        imageMode: "sideways",
      },
    }).imageToPrompt
    expect(parsed.imagePaths).toEqual([
      "/a.png",
      "/b.png",
      "/c.png",
      "/d.png",
      "/e.png",
      "/f.png",
    ])
    expect(parsed.imageMode).toBe("common")
  })

  it("has section editors for a set only in Common style", () => {
    const result = "Subject: varies\nLighting: hard flash"
    const set = (imageMode: string) =>
      parseToolsSessionFields({
        imageToPrompt: {
          format: "structured",
          result,
          imagePaths: ["/a.png", "/b.png"],
          imageMode,
        },
      }).imageToPrompt.fields
    expect(set("common")).toMatchObject({ Lighting: "hard flash" })
    expect(set("each")).toBeNull()
    expect(set("difference")).toBeNull()
  })
})

describe("tools-session paths", () => {
  it("saves the image paths but never a preview URL, which names the data folder", () => {
    const ser = serializeToolsSession({
      imageToPrompt: {
        ...parseToolsSessionFields({}).imageToPrompt,
        imagePaths: ["C:\\Lib\\gallery\\a.png"],
      },
      promptEnhance: parseToolsSessionFields({}).promptEnhance,
    })
    expect(ser.imageToPrompt.imagePaths).toEqual(["C:\\Lib\\gallery\\a.png"])
    expect(JSON.stringify(ser)).not.toContain("asset.localhost")
    expect(ser.imageToPrompt).not.toHaveProperty("previewUrl")
  })

  it("ignores a preview URL saved by an older build", () => {
    const parsed = parseToolsSessionFields({
      imageToPrompt: {
        imagePath: "D:\\Moved\\gallery\\a.png",
        previewUrl: "http://asset.localhost/C%3A%5COld%5Cgallery%5Ca.png",
      },
    }).imageToPrompt
    expect(parsed.imagePaths).toEqual(["D:\\Moved\\gallery\\a.png"])
    expect(parsed).not.toHaveProperty("previewUrl")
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
        imagePaths: ["/img.png"],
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
        imagePaths: [],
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
    })
    expect(ser.toolsPath).toBeNull()
    expect(ser.imageToPrompt.format).toBe("general")
  })

  it("saves the last Studio page as the Tools page when it is one, wherever the app is now", () => {
    const tools = {
      imageToPrompt: parseToolsSessionFields({}).imageToPrompt,
      promptEnhance: parseToolsSessionFields({}).promptEnhance,
    }
    // Closed in Chat (or on Settings) after using a Tools page: that page is kept.
    expect(
      serializeToolsSession({
        ...tools,
        lastStudioPath: "/tools/prompt-enhancer",
      }).toolsPath
    ).toBe("/tools/prompt-enhancer")
    expect(
      serializeToolsSession({ ...tools, lastStudioPath: "/image" }).toolsPath
    ).toBeNull()
    expect(
      serializeToolsSession({ ...tools, lastStudioPath: "/creator" }).toolsPath
    ).toBeNull()
  })
})
