import { beforeEach, describe, expect, it, vi } from "vitest"
import type { UninstallSummary } from "@/lib/generated/bindings"
import { notifySuccess, notifyWarning } from "@/lib/notify"
import { notifyUninstallSummary, uninstallToastDescription } from "./uninstall"

vi.mock("@/lib/notify", () => ({
  notifySuccess: vi.fn(),
  notifyWarning: vi.fn(),
}))

function summary(patch: Partial<UninstallSummary>): UninstallSummary {
  return { removed: 0, kept: 0, skipped: 0, failed: [], ...patch }
}

describe("uninstallToastDescription", () => {
  it("says what was removed and what stayed and why", () => {
    expect(uninstallToastDescription(summary({ removed: 3 }))).toBe(
      "Removed 3 file(s)"
    )
    expect(uninstallToastDescription(summary({ removed: 1, kept: 2 }))).toBe(
      "Removed 1 file(s); kept 2 shared"
    )
    expect(
      uninstallToastDescription(summary({ removed: 1, kept: 1, skipped: 2 }))
    ).toBe("Removed 1 file(s); kept 1 shared; left 2 the app didn't download")
  })

  it("names the files that could not be deleted", () => {
    expect(
      uninstallToastDescription(
        summary({ removed: 2, failed: ["vae/ae.safetensors"] })
      )
    ).toBe(
      "Removed 2 file(s). Couldn't delete 1 file still in use: vae/ae.safetensors. Close whatever is using them, then try again."
    )
    expect(
      uninstallToastDescription(summary({ failed: ["a", "b", "c", "d", "e"] }))
    ).toBe(
      "Removed 0 file(s). Couldn't delete 5 files still in use: a, b, c and 2 more. Close whatever is using them, then try again."
    )
  })

  it("doesn't offer a retry after Delete, since the pack is gone", () => {
    expect(
      uninstallToastDescription(
        summary({ removed: 1, failed: ["vae/ae.safetensors"] }),
        "delete"
      )
    ).toBe(
      "Removed 1 file(s). Couldn't delete 1 file still in use: vae/ae.safetensors. They stay in your models folder."
    )
  })
})

describe("notifyUninstallSummary", () => {
  beforeEach(() => vi.clearAllMocks())

  it("is a success when everything that should go went", () => {
    notifyUninstallSummary("Flux", summary({ removed: 2, kept: 1 }))
    expect(notifySuccess).toHaveBeenCalledWith(
      "Flux",
      "Removed 2 file(s); kept 1 shared"
    )
    expect(notifyWarning).not.toHaveBeenCalled()
  })

  it("warns when files in use were left behind", () => {
    notifyUninstallSummary(
      "Flux",
      summary({ failed: ["unet/flux.safetensors"] })
    )
    expect(notifyWarning).toHaveBeenCalledWith(
      "Flux",
      expect.stringContaining("unet/flux.safetensors")
    )
    expect(notifySuccess).not.toHaveBeenCalled()
  })
})
