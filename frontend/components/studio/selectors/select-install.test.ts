import { describe, expect, it } from "vitest"
import type { DownloadSpec } from "@/lib/host"
import { makeDownloadJob } from "@/test/fixtures"
import type { StudioStore } from "../studio-store-types"
import {
  selectComfy,
  selectInstallingId,
  selectInstallQueue,
  selectLoraInstallingKey,
  selectLoraQueuedKeys,
  selectUpscaleInstallingId,
  selectUpscalePendingIds,
  selectUpscaleQueuedIds,
} from "./select-install"

function s(partial: Partial<StudioStore>): StudioStore {
  return {
    runtimes: [],
    downloadSnapshot: { active: null, paused: [], queued: [], history: [] },
    pendingUpscaleIds: [],
    ...partial,
  } as StudioStore
}

/** A store whose download queue runs `active` with `queued` behind it. */
function queue(active: DownloadSpec | null, queued: DownloadSpec[] = []) {
  return s({
    downloadSnapshot: {
      active: active ? makeDownloadJob({ spec: active }) : null,
      paused: [],
      queued: queued.map((spec) => makeDownloadJob({ spec })),
      history: [],
    },
  })
}

const blueprint = (id: string): DownloadSpec => ({ kind: "blueprint", id })
const upscale = (id: string): DownloadSpec => ({ kind: "upscale", id })
const lora = (id: string): DownloadSpec => ({ kind: "lora", id, arch: "flux" })

describe("select-install", () => {
  it("reads the comfy runtime and which row each download installs", () => {
    expect(
      selectComfy(s({ runtimes: [{ engine: "comfyui" } as never] }))
    ).toEqual({ engine: "comfyui" })
    expect(selectInstallingId(s({}))).toBeNull()
    expect(selectLoraInstallingKey(s({}))).toBeNull()
    expect(selectUpscaleInstallingId(s({}))).toBeNull()

    expect(selectInstallingId(queue(blueprint("bp1")))).toBe("bp1")
    // Another kind of job is no Blueprint (its key used to pass for a Blueprint id).
    expect(selectInstallingId(queue(upscale("bp1")))).toBeNull()
    expect(
      selectInstallQueue(queue(null, [blueprint("a"), lora("a")]))
    ).toEqual(["a"])

    expect(selectLoraInstallingKey(queue(lora("pack1")))).toBe("pack1:flux")
    expect(selectLoraInstallingKey(queue(blueprint("bp1")))).toBeNull()
    expect(
      selectLoraQueuedKeys(queue(null, [lora("x"), blueprint("y")]))
    ).toEqual(["x:flux"])

    expect(selectUpscaleInstallingId(queue(upscale("m1")))).toBe("m1")
    expect(selectUpscaleInstallingId(queue(lora("pack1")))).toBeNull()
    expect(
      selectUpscaleQueuedIds(queue(null, [upscale("u1"), lora("z")]))
    ).toEqual(["u1"])
    expect(selectUpscalePendingIds(s({ pendingUpscaleIds: ["p"] }))).toEqual([
      "p",
    ])
  })
})
