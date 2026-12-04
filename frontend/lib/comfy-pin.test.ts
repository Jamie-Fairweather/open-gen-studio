import { describe, expect, it } from "vitest"
import type { PinStatus, RuntimeInstall } from "@/lib/host"
import {
  comfyStatus,
  comfyUpdateNote,
  extensionState,
  pinVersion,
} from "./comfy-pin"

const runtime = (patch: Partial<RuntimeInstall> = {}): RuntimeInstall => ({
  id: "comfy",
  engine: "comfyui",
  version: "v1",
  installPath: "/comfy",
  port: null,
  installState: "installed",
  status: "stopped",
  error: null,
  lastStartError: null,
  createdAt: 0,
  updatedAt: 0,
  ...patch,
})

const pin = (patch: Partial<PinStatus> = {}): PinStatus => ({
  id: "comfy",
  label: "ComfyUI",
  expected: "v0.46.0|nvidia",
  installed: "v0.46.0|nvidia",
  matches: true,
  ...patch,
})

describe("pinVersion", () => {
  it("keeps the version half of a pin marker", () => {
    expect(pinVersion("v0.46.0|nvidia")).toBe("v0.46.0")
    expect(pinVersion("v0.46.0")).toBe("v0.46.0")
    expect(pinVersion(" |nvidia")).toBeNull()
    expect(pinVersion(null)).toBeNull()
    expect(pinVersion(undefined)).toBeNull()
  })
})

describe("comfyStatus", () => {
  it("names each state in plain words", () => {
    expect(comfyStatus(null, false).label).toBe("Not installed")
    expect(
      comfyStatus(runtime({ installState: "installing" }), false).label
    ).toBe("Installing…")
    expect(comfyStatus(runtime({ installState: "failed" }), false)).toEqual({
      label: "Install failed",
      tone: "error",
    })
    expect(comfyStatus(runtime({ status: "starting" }), false).label).toBe(
      "Starting…"
    )
    expect(comfyStatus(runtime({ status: "running" }), true)).toEqual({
      label: "Running",
      tone: "success",
    })
    expect(comfyStatus(runtime({ status: "running" }), false).label).toBe(
      "Not responding"
    )
    expect(comfyStatus(runtime(), false).label).toBe("Stopped")
    expect(comfyStatus(runtime({ lastStartError: "boom" }), false).label).toBe(
      "Stopped after an error"
    )
  })
})

describe("comfyUpdateNote", () => {
  it("is empty when ComfyUI matches or isn't installed", () => {
    expect(comfyUpdateNote(null)).toBeNull()
    expect(comfyUpdateNote(pin())).toBeNull()
    expect(comfyUpdateNote(pin({ installed: null, matches: false }))).toBeNull()
  })

  it("names a new version, or a GPU build switch for the same version", () => {
    expect(
      comfyUpdateNote(pin({ installed: "v0.28.0|nvidia", matches: false }))
    ).toBe("Version v0.46.0 is ready. Reinstall to get it.")
    expect(
      comfyUpdateNote(
        pin({ installed: "v0.46.0|nvidia_cu126", matches: false })
      )
    ).toMatch(/build for your GPU/)
  })
})

describe("extensionState", () => {
  it("says ready, not installed, or updates when next used", () => {
    expect(extensionState(pin())).toBe("Ready")
    expect(extensionState(pin({ installed: null, matches: false }))).toBe(
      "Not installed"
    )
    expect(extensionState(pin({ installed: "abc", matches: false }))).toBe(
      "Updates when next used"
    )
  })
})
