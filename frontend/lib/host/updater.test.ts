import { beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  getUpdateChannel: vi.fn(async () => "direct"),
  getUpdateBlocker: vi.fn(async () => "gpuJob"),
  checkForUpdate: vi.fn(async () => ({
    version: "0.3.0",
    currentVersion: "0.2.2",
    notes: "",
  })),
  downloadUpdate: vi.fn(async () => null),
  installUpdate: vi.fn(async () => null),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import {
  checkForUpdate,
  downloadUpdate,
  getUpdateBlocker,
  getUpdateChannel,
  installUpdate,
} from "./updater"

beforeEach(() => {
  vi.clearAllMocks()
})

describe("updater host wrappers", () => {
  it("pass each command's answer through", async () => {
    expect(await getUpdateChannel()).toBe("direct")
    expect(await getUpdateBlocker()).toBe("gpuJob")
    expect(await checkForUpdate()).toEqual({
      version: "0.3.0",
      currentVersion: "0.2.2",
      notes: "",
    })
    await expect(downloadUpdate()).resolves.toBeUndefined()
    await expect(installUpdate()).resolves.toBeUndefined()
    expect(commands.downloadUpdate).toHaveBeenCalledTimes(1)
    expect(commands.installUpdate).toHaveBeenCalledTimes(1)
  })

  it("throw the host's plain message", async () => {
    commands.downloadUpdate.mockRejectedValueOnce(
      "The update didn't finish downloading."
    )
    await expect(downloadUpdate()).rejects.toBe(
      "The update didn't finish downloading."
    )
  })
})
