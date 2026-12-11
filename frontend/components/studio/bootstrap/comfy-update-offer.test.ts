import { beforeEach, describe, expect, it, vi } from "vitest"
import type { ComfyUpdateCheck } from "@/lib/host"

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})

import { notify } from "@/lib/notify"
import { COMFY_UPDATE_TOAST_ID, offerComfyUpdate } from "./comfy-update-offer"

const check = (over: Partial<ComfyUpdateCheck>) => async () => ({
  updateReady: true,
  installed: "v0.46.0|nvidia",
  expected: "v0.48.0|nvidia",
  spaceProblem: null,
  ...over,
})

describe("offerComfyUpdate", () => {
  beforeEach(() => {
    vi.mocked(notify).mockClear()
  })

  it("asks first and only installs when the user says yes", async () => {
    const onUpdate = vi.fn()
    await expect(offerComfyUpdate(onUpdate, check({}))).resolves.toBe(true)

    expect(onUpdate).not.toHaveBeenCalled()
    const toast = vi.mocked(notify).mock.calls[0][0]
    expect(toast.id).toBe(COMFY_UPDATE_TOAST_ID)
    expect(toast.timeout).toBe(0)
    expect(toast.description).toContain("ComfyUI v0.48.0 (you have v0.46.0)")
    expect(toast.description).toContain("keeps working")
    toast.action?.onClick()
    expect(onUpdate).toHaveBeenCalledTimes(1)
  })

  it("says so instead of offering an update the drive can't hold", async () => {
    const onUpdate = vi.fn()
    await offerComfyUpdate(
      onUpdate,
      check({ spaceProblem: "It needs about 7 GB and only 3 GB is free." })
    )
    const toast = vi.mocked(notify).mock.calls[0][0]
    expect(toast.type).toBe("warning")
    expect(toast.description).toContain("only 3 GB is free")
    expect(toast.action).toBeUndefined()
  })

  it("explains a same-version rebuild (another GPU build or CPU-only torch)", async () => {
    await offerComfyUpdate(
      vi.fn(),
      check({ installed: "v0.48.0|amd", expected: "v0.48.0|nvidia" })
    )
    expect(vi.mocked(notify).mock.calls[0][0].description).toContain(
      "fresh copy of ComfyUI v0.48.0"
    )
  })

  it("stays quiet when nothing is waiting or the check fails", async () => {
    await expect(
      offerComfyUpdate(vi.fn(), check({ updateReady: false }))
    ).resolves.toBe(false)
    await expect(
      offerComfyUpdate(vi.fn(), async () => {
        throw new Error("not in Tauri")
      })
    ).resolves.toBe(false)
    expect(notify).not.toHaveBeenCalled()
  })
})
