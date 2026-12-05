import { describe, expect, it } from "vitest"
import {
  addImagePaths,
  emptyStructuredFields,
  enhanceModePayload,
  flattenStructuredFields,
  IMAGE_SET_MODES,
  IMAGE_TO_PROMPT_MAX_IMAGES,
  IMAGE_TO_PROMPT_SECTIONS,
  imageToPromptFields,
  isToolUpload,
  parseImageSetMode,
  parseStructuredPrompt,
  PROMPT_TARGETS,
  promptTargetOptions,
  renderStructuredFields,
  STRUCTURED_FIELDS,
} from "./prompt-tools"

describe("isToolUpload", () => {
  it("matches only the host's upload copies", () => {
    expect(isToolUpload("C:\\Lib\\prompt-tools\\upload_1a.png")).toBe(true)
    expect(isToolUpload("/home/me/lib/prompt-tools/upload_1a.webp")).toBe(true)
    expect(isToolUpload("C:/Lib/gallery/upload_1a.png")).toBe(false)
    expect(isToolUpload("C:/Lib/prompt-tools/photo.png")).toBe(false)
    expect(isToolUpload("C:/Lib/prompt-tools/upload_1/x.png")).toBe(false)
    expect(isToolUpload(null)).toBe(false)
  })
})

describe("promptTargetOptions", () => {
  it("names the model Auto writes for, once the Blueprint is known", () => {
    const options = promptTargetOptions("SDXL")
    expect(options[0]).toEqual({ id: "auto", label: "Auto · SDXL" })
    expect(options.slice(1)).toEqual(PROMPT_TARGETS.slice(1))
    expect(promptTargetOptions(null)).toBe(PROMPT_TARGETS)
  })
})

describe("enhanceModePayload", () => {
  it("encodes style looks and passes other modes through", () => {
    expect(enhanceModePayload("style", "anime")).toBe("style:anime")
    expect(enhanceModePayload("style", "")).toBe("style:cinematic")
    expect(enhanceModePayload("expand")).toBe("expand")
  })
})

/** A full Structured reply, one line per section the Rust prompt asks for. */
const STRUCTURED_REPLY = [
  "Medium: early-2000s digicam flash snapshot",
  "Subject: one woman, mid-20s, short black bob, wide grin",
  "Pose: facing camera, three-quarter turn left, right hand raised",
  "Clothing: red satin bomber jacket, silver hoop earrings",
  "Composition: drum kit in near foreground hides her legs; she stands behind it, centered",
  "Setting: cramped rehearsal room, carpeted walls",
  "Style: candid, grainy, slightly overexposed",
  "Lighting: harsh on-camera flash, hard shadow on the wall behind",
  "Camera: medium shot, eye level, slight tilt, deep focus",
  "Colors: red, silver, beige",
  'Text: "LOUD" sticker on the bass drum',
  "Details: chipped cymbal edge, visible sensor noise",
].join("\n")

/** A full JSON reply with every key the Rust prompt asks for. */
const JSON_REPLY = {
  medium: "digicam flash snapshot",
  subject: "one woman, short black bob",
  pose_and_facing: "facing camera, right hand raised",
  clothing: "red bomber jacket",
  composition: "drums in front, she stands behind them",
  camera_shot: "medium shot, eye level",
  setting: "rehearsal room",
  style: "candid, grainy",
  lighting: "harsh on-camera flash",
  colors: ["red", "silver"],
  visible_text: '"LOUD" sticker',
  details: "chipped cymbal",
  negative_suggestions: ["soft studio light"],
}

describe("section list contract", () => {
  it("uses exactly the Rust section list, in order", () => {
    expect(STRUCTURED_FIELDS).toEqual(
      IMAGE_TO_PROMPT_SECTIONS.map((s) => s.label)
    )
    expect(STRUCTURED_FIELDS).toEqual([
      "Medium",
      "Subject",
      "Pose",
      "Clothing",
      "Composition",
      "Setting",
      "Style",
      "Lighting",
      "Camera",
      "Colors",
      "Text",
      "Details",
    ])
    expect(Object.keys(emptyStructuredFields())).toEqual(STRUCTURED_FIELDS)
  })

  it("parses every labeled section the Structured prompt asks for", () => {
    const fields = parseStructuredPrompt(STRUCTURED_REPLY)!
    for (const label of STRUCTURED_FIELDS) expect(fields[label]).not.toBe("")
    expect(fields.Pose).toContain("three-quarter turn left")
    expect(fields.Text).toBe('"LOUD" sticker on the bass drum')
    expect(flattenStructuredFields(fields)).toBe(STRUCTURED_REPLY)
  })

  it("parses every JSON key the JSON prompt asks for", () => {
    const fields = parseStructuredPrompt(JSON.stringify(JSON_REPLY))!
    for (const { label, jsonKey } of IMAGE_TO_PROMPT_SECTIONS) {
      expect(jsonKey in JSON_REPLY).toBe(true)
      expect(fields[label]).not.toBe("")
    }
    expect(fields.Camera).toBe("medium shot, eye level")
    expect(fields.Colors).toBe("red, silver")
  })
})

describe("structured fields", () => {
  it("returns null instead of dropping text it can't place", () => {
    expect(parseStructuredPrompt("")).toBeNull()
    expect(parseStructuredPrompt("hello world")).toBeNull()
    expect(parseStructuredPrompt("{")).toBeNull()
    expect(parseStructuredPrompt('{"nope":1}')).toBeNull()
    expect(parseStructuredPrompt("[1, 2]")).toBeNull()
    expect(parseStructuredPrompt("Preamble line\nSubject: dog")).toBeNull()
    expect(
      parseStructuredPrompt(JSON.stringify({ composition: { front: "drums" } }))
    ).toBeNull()
  })

  it("keeps wrapped and unknown lines with the section above", () => {
    const fields = parseStructuredPrompt(
      "Subject: dog\n  with a red collar\n\nMood: calm\nsubject: second dog"
    )!
    expect(fields.Subject).toBe(
      "dog\nwith a red collar\nMood: calm\nsecond dog"
    )
    expect(flattenStructuredFields(fields)).toBe(
      "Subject: dog\nwith a red collar\nMood: calm\nsecond dog"
    )
    expect(
      flattenStructuredFields({
        ...emptyStructuredFields(),
        Subject: " a ",
        Pose: "",
      })
    ).toBe("Subject: a")
  })

  it("only Structured and JSON get section editors", () => {
    expect(imageToPromptFields(STRUCTURED_REPLY, "structured")).not.toBeNull()
    expect(
      imageToPromptFields(JSON.stringify(JSON_REPLY), "json")
    ).not.toBeNull()
    expect(imageToPromptFields("Style: bold poster", "graphicDesign")).toBe(
      null
    )
    expect(imageToPromptFields(STRUCTURED_REPLY, "general")).toBeNull()
  })

  it("renders edits back as labeled text", () => {
    const fields = parseStructuredPrompt(STRUCTURED_REPLY)!
    fields.Pose = "back to camera"
    const text = renderStructuredFields(STRUCTURED_REPLY, fields)
    expect(text).toContain("Pose: back to camera")
    expect(text).toContain("Clothing: red satin bomber jacket")
    expect(text).toContain('Text: "LOUD" sticker on the bass drum')
    expect(text.split("\n")).toHaveLength(STRUCTURED_FIELDS.length)
  })

  it("renders edits back as JSON, keeping other keys and lists", () => {
    const raw = JSON.stringify(JSON_REPLY)
    const fields = parseStructuredPrompt(raw)!
    fields.Camera = "close-up, low angle"
    fields.Colors = "red, black ,"
    fields.Medium = ""
    const out = JSON.parse(renderStructuredFields(raw, fields))
    expect(out.camera_shot).toBe("close-up, low angle")
    expect(out.colors).toEqual(["red", "black"])
    expect(out.medium).toBe("")
    expect(out.negative_suggestions).toEqual(["soft studio light"])
    expect(out.pose_and_facing).toBe(JSON_REPLY.pose_and_facing)

    const commaList = JSON.stringify({
      subject: "cat",
      colors: ["deep red, almost maroon", "white"],
    })
    const commaFields = parseStructuredPrompt(commaList)!
    commaFields.Subject = "dog"
    expect(JSON.parse(renderStructuredFields(commaList, commaFields))).toEqual({
      subject: "dog",
      colors: ["deep red, almost maroon", "white"],
    })

    const sparse = JSON.stringify({ subject: "cat" })
    const sparseFields = parseStructuredPrompt(sparse)!
    sparseFields.Lighting = "golden hour"
    expect(JSON.parse(renderStructuredFields(sparse, sparseFields))).toEqual({
      subject: "cat",
      lighting: "golden hour",
    })
  })
})

describe("Image to Prompt image sets", () => {
  it("adds images in order, skips repeats and leaves out what is past the cap", () => {
    expect(IMAGE_TO_PROMPT_MAX_IMAGES).toBe(6)
    expect(addImagePaths(["/a"], ["/b", "/a", "/c"])).toEqual({
      paths: ["/a", "/b", "/c"],
      added: ["/b", "/c"],
      overflow: [],
    })
    const five = ["/1", "/2", "/3", "/4", "/5"]
    expect(addImagePaths(five, ["/6", "/7", "/1", "/8"])).toEqual({
      paths: [...five, "/6"],
      added: ["/6"],
      overflow: ["/7", "/8"],
    })
    // The list it was given is never changed.
    const current = ["/a"]
    addImagePaths(current, ["/b"])
    expect(current).toEqual(["/a"])
  })

  it("names the three modes, Common style first, and reads unknown ones as it", () => {
    expect(IMAGE_SET_MODES.map((m) => m.id)).toEqual([
      "common",
      "each",
      "difference",
    ])
    expect(IMAGE_SET_MODES.map((m) => m.label)).toEqual([
      "Common style",
      "Describe each",
      "What's different",
    ])
    expect(parseImageSetMode("each")).toBe("each")
    expect(parseImageSetMode("difference")).toBe("difference")
    for (const junk of ["", "Each", 3, null, undefined]) {
      expect(parseImageSetMode(junk)).toBe("common")
    }
  })

  it("splits a set's result into sections only for Common style", () => {
    const text = "Subject: varies\nLighting: hard flash"
    expect(
      imageToPromptFields(text, "structured", 1, "difference")
    ).toMatchObject({ Lighting: "hard flash" })
    expect(imageToPromptFields(text, "structured", 3, "common")).toMatchObject({
      Lighting: "hard flash",
    })
    expect(imageToPromptFields(text, "structured", 3, "each")).toBeNull()
    expect(imageToPromptFields(text, "json", 3, "difference")).toBeNull()
  })
})
