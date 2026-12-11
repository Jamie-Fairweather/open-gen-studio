import { readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"
import type { BlueprintDetail, LoraPack } from "@/lib/host"
import { defaultsFromBlueprintDetail } from "@/lib/blueprint-session/defaults"
import { OPEN_SIZE_CAPS } from "@/test/fixtures"
import { buildGenerateValues } from "./generate-values"

const packs: LoraPack[] = [
  {
    id: "p1",
    name: "P",
    description: "",
    source: "mine",
    triggerWords: [],
    defaultStrength: null,
    strengthMin: null,
    strengthMax: null,
    arches: ["flux"],
    variants: [
      {
        arch: "flux",
        filename: "a.safetensors",
        path: "loras",
        url: "",
        ready: true,
        triggerWords: [],
        license: null,
      },
    ],
    variantsReady: 1,
    variantCount: 1,
    helperFor: [],
    thumbnailPath: null,
  },
]

function detail(partial: Partial<BlueprintDetail> = {}): BlueprintDetail {
  return {
    id: "bp",
    name: "BP",
    category: "image",
    description: "",
    source: "official",
    runtime: "comfy",
    minimumVramGb: null,
    modelCount: 1,
    modelsReady: 1,
    sizeCaps: OPEN_SIZE_CAPS,
    controls: [
      { id: "cfg", type: "number", nodeId: "1", input: "number", default: 3 },
    ],
    capabilities: { negative: true, loras: true },
    arch: "flux",
    ...partial,
  }
}

const base = {
  prompt: "  hi  ",
  controlValues: { cfg: 2, negative: " bad ", seed: 1 } as Record<
    string,
    unknown
  >,
  activeDetail: detail(),
  activeArch: "flux",
  loraStack: [{ id: "p1", strength: 0.8 }],
  loraPacks: packs,
  studioTab: "image" as const,
  upscaleEnabled: true,
  upscaleModelId: "",
  usduEnabled: true,
  usduScale: 2,
  usduSteps: 10,
  usduDenoise: 0.2,
}

describe("buildGenerateValues", () => {
  it("includes negative/loras/upscale when supported", () => {
    const v = buildGenerateValues(base)
    expect(v.prompt).toBe("hi")
    expect(v.negative).toBe("bad")
    expect(v.loras).toEqual([{ id: "p1", strength: 0.8 }])
    expect(v.upscale).toEqual({
      modelId: "4x-nomos2-hq-dat2",
      usdu: true,
      usduScale: 2,
      usduSteps: 10,
      usduDenoise: 0.2,
    })
  })

  it.each(["flux2", "ideogram4", "ideogram4.6"])(
    "sends usdu steps/denoise for guider arch %s",
    (arch) => {
      const v = buildGenerateValues({
        ...base,
        activeDetail: detail({ arch }),
        activeArch: arch,
        usduSteps: 6,
        usduDenoise: 0.35,
      })
      expect(v.upscale).toMatchObject({
        usdu: true,
        usduSteps: 6,
        usduDenoise: 0.35,
      })
    }
  )

  it("strips negative/loras/upscale on unsupported paths", () => {
    const v = buildGenerateValues({
      ...base,
      controlValues: {
        cfg: 1,
        negative: "x",
        loras: [{ id: "p1", strength: 1 }],
      },
      activeDetail: detail({
        capabilities: { negative: true, loras: false },
        controls: [],
      }),
      activeArch: null,
      upscaleEnabled: false,
      studioTab: "video",
    })
    expect(v.negative).toBeUndefined()
    expect(v.loras).toBeUndefined()
    expect(v.upscale).toBeUndefined()
  })

  it("uses empty negative when cfg enables negative but value omitted", () => {
    const v = buildGenerateValues({
      ...base,
      controlValues: { cfg: 2, seed: 1 },
    })
    expect(v.negative).toBe("")
  })

  it("never sends a number outside the control's range, or junk", () => {
    const v = buildGenerateValues({
      ...base,
      controlValues: { cfg: 0.4, seed: -3.2, steps: "" },
      activeDetail: detail({
        controls: [
          {
            id: "cfg",
            type: "number",
            nodeId: "",
            input: "",
            default: 3,
            min: 1,
            max: 20,
            step: 0.1,
          },
          {
            id: "seed",
            type: "number",
            nodeId: "",
            input: "",
            default: 0,
            min: 0,
            max: Number.MAX_SAFE_INTEGER,
            step: 1,
            integer: true,
          },
          {
            id: "steps",
            type: "number",
            nodeId: "",
            input: "",
            default: 8,
            min: 1,
            max: 16,
            step: 1,
            integer: true,
          },
        ],
      }),
    })
    expect(v).toMatchObject({ cfg: 1, seed: 0, steps: 8 })
    // CFG 1 after clamping: the negative is not sent.
    expect(v.negative).toBeUndefined()
  })

  it("omits usdu fields when usdu disabled", () => {
    const v = buildGenerateValues({
      ...base,
      usduEnabled: false,
      upscaleModelId: "m1",
    })
    expect(v.upscale).toEqual({ modelId: "m1", usdu: false })
  })

  it("sends a Vary only with a start image, never one left in the settings", () => {
    const stale = {
      ...base,
      // Reused settings of an image that was a Vary.
      controlValues: {
        ...base.controlValues,
        img2img: { path: "C:/old.png", denoise: 0.9 },
      },
    }
    expect(buildGenerateValues(stale).img2img).toBeUndefined()

    const v = buildGenerateValues({
      ...stale,
      startImage: { path: "C:/gallery/a.png", sourceId: "g1", fitted: true },
      varyStrength: 0.45,
    })
    expect(v.img2img).toEqual({
      path: "C:/gallery/a.png",
      denoise: 0.45,
      sourceId: "g1",
    })

    // Video and audio don't vary.
    const video = buildGenerateValues({
      ...stale,
      studioTab: "video",
      startImage: { path: "C:/gallery/a.png", sourceId: "g1", fitted: true },
    })
    expect(video.img2img).toBeUndefined()
  })

  it("sends a ControlNet only with a control image set now, never one left in the settings", () => {
    const stale = {
      ...base,
      // Reused settings of an image that was steered by a control image.
      controlValues: {
        ...base.controlValues,
        controlnet: {
          path: "C:/old.png",
          controlType: "pose",
          model: "old.safetensors",
        },
      },
    }
    expect(buildGenerateValues(stale).controlnet).toBeUndefined()

    const steered = {
      ...stale,
      controlImage: { path: "C:/uploads/upload_1.png" },
      controlType: "canny" as const,
      controlModel: "flux-union.safetensors",
      controlStrength: 0.6,
    }
    expect(buildGenerateValues(steered).controlnet).toEqual({
      path: "C:/uploads/upload_1.png",
      controlType: "canny",
      model: "flux-union.safetensors",
      strength: 0.6,
    })
    // Not on a Blueprint whose arch takes none, nor off the Image tab.
    expect(
      buildGenerateValues({ ...steered, activeArch: "flux2" }).controlnet
    ).toBeUndefined()
    expect(
      buildGenerateValues({ ...steered, studioTab: "video" }).controlnet
    ).toBeUndefined()
  })

  it("sends a style reference only with a picture set now, never one left in the settings", () => {
    const stale = {
      ...base,
      activeArch: "sdxl",
      // Reused settings of an image that took a picture's look.
      controlValues: {
        ...base.controlValues,
        styleReference: { path: "C:/old.png", strength: 1 },
      },
    }
    expect(buildGenerateValues(stale).styleReference).toBeUndefined()

    const styled = {
      ...stale,
      styleImage: { path: "C:/gallery/look.png", sourceId: "g1" },
      styleStrength: 0.45,
    }
    expect(buildGenerateValues(styled).styleReference).toEqual({
      path: "C:/gallery/look.png",
      strength: 0.45,
    })
    expect(
      buildGenerateValues({ ...styled, activeArch: "z-image" }).styleReference
    ).toBeUndefined()
    expect(
      buildGenerateValues({ ...styled, studioTab: "video" }).styleReference
    ).toBeUndefined()
  })

  it("sends the labelled layout boxes on a FLUX 3 Blueprint, never a layout left in the settings", () => {
    const stale = {
      ...base,
      activeArch: "flux3",
      // Reused settings of an image made with a layout.
      controlValues: {
        ...base.controlValues,
        layout: { boxes: [{ x: 0, y: 0, width: 1, height: 1, label: "old" }] },
      },
    }
    expect(buildGenerateValues(stale).layout).toBeUndefined()

    const laidOut = {
      ...stale,
      layoutBoxes: [
        { x: 0.1, y: 0.2, width: 0.3, height: 0.4, label: " a red car " },
        // Not labelled yet: left out.
        { x: 0.5, y: 0.5, width: 0.2, height: 0.2, label: "  " },
      ],
    }
    expect(buildGenerateValues(laidOut).layout).toEqual({
      boxes: [{ x: 0.1, y: 0.2, width: 0.3, height: 0.4, label: "a red car" }],
    })
    // Not on a Blueprint whose arch reads none, nor off the Image tab.
    expect(
      buildGenerateValues({ ...laidOut, activeArch: "flux2" }).layout
    ).toBeUndefined()
    expect(
      buildGenerateValues({ ...laidOut, studioTab: "video" }).layout
    ).toBeUndefined()
  })
})

describe("a Blueprint's own negative prompt", () => {
  // Qwen Image 2512 ships the model card's negative in `defaults.negative`.
  const manifest = JSON.parse(
    readFileSync(
      join(process.cwd(), "content/blueprints/qwen-image/manifest.json"),
      "utf8"
    )
  ) as {
    capabilities: { negative: boolean; loras: boolean }
    defaults: Record<string, unknown>
  }
  const qwen = detail({
    id: "qwen-image",
    arch: "qwen-image",
    capabilities: manifest.capabilities,
    defaults: manifest.defaults,
    controls: [
      { id: "negative", type: "textarea", nodeId: "", input: "", default: "" },
      { id: "cfg", type: "number", nodeId: "", input: "", default: 2.5 },
      { id: "steps", type: "number", nodeId: "", input: "", default: 30 },
    ],
  })

  it("starts in the negative box and reaches the generate payload", () => {
    const negative = manifest.defaults.negative
    expect(negative).toBe(
      "低分辨率，低画质，肢体畸形，手指畸形，画面过饱和，蜡像感，人脸无细节，过度光滑，画面具有AI感。构图混乱。文字模糊，扭曲。"
    )
    // A fresh pick: the pack's defaults win over the controls' fallbacks.
    const controlValues = defaultsFromBlueprintDetail(qwen)
    expect(controlValues).toEqual({ negative, cfg: 4, steps: 50 })

    const v = buildGenerateValues({
      ...base,
      controlValues,
      activeDetail: qwen,
      activeArch: "qwen-image",
    })
    expect(v.negative).toBe(negative)
    expect(v).toMatchObject({ cfg: 4, steps: 50 })
  })

  it("sends what the user typed or cleared instead", () => {
    const controlValues = defaultsFromBlueprintDetail(qwen)
    for (const typed of ["blurry", ""]) {
      const v = buildGenerateValues({
        ...base,
        controlValues: { ...controlValues, negative: typed },
        activeDetail: qwen,
        activeArch: "qwen-image",
      })
      expect(v.negative).toBe(typed)
    }
  })
})
