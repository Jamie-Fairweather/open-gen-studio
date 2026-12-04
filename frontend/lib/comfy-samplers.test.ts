import { readdirSync, readFileSync } from "node:fs"
import { join } from "node:path"
import { describe, expect, it } from "vitest"
import {
  COMFY_SAMPLERS,
  COMFY_SAMPLER_ITEMS,
  COMFY_SCHEDULERS,
  COMFY_SCHEDULER_ITEMS,
  comfyChoiceLabel,
} from "./comfy-samplers"

/** `id` → its sampler and scheduler, for every shipped Blueprint that names them. */
function officialSamplers(): Map<
  string,
  { sampler?: string; scheduler?: string }
> {
  const root = join(process.cwd(), "content/blueprints")
  const out = new Map<string, { sampler?: string; scheduler?: string }>()
  for (const id of readdirSync(root)) {
    if (id.startsWith("_")) continue
    let raw: string
    try {
      raw = readFileSync(join(root, id, "manifest.json"), "utf8")
    } catch {
      continue
    }
    const { sampler, scheduler } = JSON.parse(raw) as {
      sampler?: string
      scheduler?: string
    }
    out.set(id, { sampler, scheduler })
  }
  return out
}

describe("comfyChoiceLabel", () => {
  it("uses overrides and title-cases unknown ids", () => {
    expect(comfyChoiceLabel("euler")).toBe("Euler")
    expect(comfyChoiceLabel("custom_sampler_x")).toBe("Custom Sampler X")
  })
})

describe("choice lists", () => {
  it("builds sampler and scheduler items", () => {
    expect(COMFY_SAMPLER_ITEMS[0]).toEqual({
      value: "euler",
      label: "Euler",
    })
    expect(COMFY_SCHEDULER_ITEMS.find((i) => i.value === "karras")?.label).toBe(
      "Karras"
    )
  })

  it("lists every sampler and scheduler an Official Blueprint starts on", () => {
    const official = officialSamplers()
    expect(official.size).toBeGreaterThan(10)
    const samplers: readonly string[] = COMFY_SAMPLERS
    const schedulers: readonly string[] = COMFY_SCHEDULERS
    for (const [id, { sampler, scheduler }] of official) {
      if (sampler) expect(samplers, id).toContain(sampler)
      if (scheduler) expect(schedulers, id).toContain(scheduler)
    }
    // RealVisXL V5.0 (sdxl-base) runs on DPM++ SDE Karras, per its model card.
    expect(official.get("sdxl-base")).toEqual({
      sampler: "dpmpp_sde",
      scheduler: "karras",
    })
    expect(comfyChoiceLabel("dpmpp_sde")).toBe("DPM++ SDE")
  })
})
