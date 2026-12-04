import { afterEach, describe, expect, it, vi } from "vitest"
import { RECIPE_ARCHES } from "@/lib/arch"
import {
  fillVariantRows,
  looksLikeCivitai,
  newRow,
  parseTriggerWords,
} from "./creator-lora-helpers"

afterEach(() => {
  vi.restoreAllMocks()
})

describe("parseTriggerWords", () => {
  it("splits on commas, trims, and drops blanks and repeats", () => {
    expect(parseTriggerWords(" dtl , crisp,, dtl ,glow ")).toEqual([
      "dtl",
      "crisp",
      "glow",
    ])
    expect(parseTriggerWords("   ")).toEqual([])
  })
})

describe("looksLikeCivitai", () => {
  it("detects civitai hosts", () => {
    expect(looksLikeCivitai("https://civitai.com/models/1")).toBe(true)
    expect(looksLikeCivitai("https://civitai.red/models/1")).toBe(true)
    expect(looksLikeCivitai("https://huggingface.co/x")).toBe(false)
  })
})

describe("fillVariantRows", () => {
  const page = "https://civitai.com/models/5/my-lora"
  const dl = (id: number) => `https://civitai.com/api/download/models/${id}`
  const pairs = (rows: { arch: string; url: string }[]) =>
    rows.map((r) => [r.arch, r.url])

  it("fills empty rows and adds missing arches, never replacing a link", () => {
    const rows = [
      { key: "src", arch: "sdxl", url: page },
      { key: "pinned", arch: "flux", url: dl(1) },
      { key: "typed", arch: "pony", url: "https://x/mine.safetensors" },
      { key: "blank", arch: "sd15", url: "" },
    ]
    const result = fillVariantRows(rows, "src", [
      { arch: "flux", url: dl(10) },
      { arch: "illustrious", url: dl(11) },
      { arch: "pony", url: dl(12) },
      { arch: "sd15", url: dl(13) },
      { arch: "sdxl", url: dl(14) },
    ])
    expect(pairs(result.rows)).toEqual([
      ["sdxl", dl(14)],
      ["flux", dl(1)],
      ["pony", "https://x/mine.safetensors"],
      ["sd15", dl(13)],
      ["illustrious", dl(11)],
    ])
    expect(result.filled).toEqual(["illustrious", "sd15", "sdxl"])
    expect(result.kept).toEqual(["flux", "pony"])
    // The input rows are not changed.
    expect(rows[0].url).toBe(page)
  })

  it("reuses a blank row CivitAI has nothing for, including the page row", () => {
    vi.spyOn(crypto, "randomUUID").mockReturnValue("new")
    // The default first row (z-image) holds the pasted page of an SDXL-only LoRA.
    const result = fillVariantRows(
      [{ key: "src", arch: "z-image", url: page }],
      "src",
      [
        { arch: "sdxl", url: dl(1) },
        { arch: "pony", url: dl(2) },
      ]
    )
    expect(result.rows).toEqual([
      { key: "src", arch: "sdxl", url: dl(1) },
      { key: "new", arch: "pony", url: dl(2) },
    ])
  })

  it("drops the page row when nothing landed in it", () => {
    const result = fillVariantRows(
      [
        { key: "flux", arch: "flux", url: "" },
        { key: "src", arch: "z-image", url: page },
      ],
      "src",
      [{ arch: "flux", url: dl(1) }]
    )
    expect(pairs(result.rows)).toEqual([["flux", dl(1)]])
  })

  it("changes nothing when every arch already has a link", () => {
    const rows = [
      { key: "src", arch: "z-image", url: page },
      { key: "flux", arch: "flux", url: dl(1) },
    ]
    const result = fillVariantRows(rows, "src", [{ arch: "flux", url: dl(2) }])
    expect(result.rows).toBe(rows)
    expect(result.filled).toEqual([])
    expect(result.kept).toEqual(["flux"])
  })
})

describe("newRow", () => {
  it("uses randomUUID with defaults and partial overrides", () => {
    vi.spyOn(crypto, "randomUUID").mockReturnValue("uuid-1")
    expect(newRow()).toEqual({
      key: "uuid-1",
      arch: RECIPE_ARCHES[0],
      url: "",
    })
    expect(newRow({ arch: "flux", url: "https://x" })).toEqual({
      key: "uuid-1",
      arch: "flux",
      url: "https://x",
    })
    expect(newRow({ url: "https://only-url" }).arch).toBe(RECIPE_ARCHES[0])
  })

  it("falls back to krea2 when RECIPE_ARCHES is empty", async () => {
    vi.resetModules()
    vi.doMock("@/lib/arch", () => ({
      RECIPE_ARCHES: [],
      isRecipeArch: () => false,
    }))
    const { newRow: newRowEmpty } = await import("./creator-lora-helpers")
    vi.spyOn(crypto, "randomUUID").mockReturnValue("uuid-2")
    expect(newRowEmpty()).toEqual({
      key: "uuid-2",
      arch: "krea2",
      url: "",
    })
    vi.doUnmock("@/lib/arch")
    vi.resetModules()
  })
})
