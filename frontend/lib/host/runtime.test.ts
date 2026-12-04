/**
 * @vitest-environment jsdom
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"

const commands = vi.hoisted(() => ({
  listSettings: vi.fn(async () => ({ k: "v" })),
  setSetting: vi.fn(async () => {}),
  setProviderToken: vi.fn(async () => {}),
  clearProviderToken: vi.fn(async () => {}),
  providerTokenStatus: vi.fn(async () => ({
    huggingface: false,
    civitai: false,
  })),
  detectGpu: vi.fn(async () => ({
    available: false,
    needsVendorChoice: false,
    adapters: [],
  })),
  getSystemSpecs: vi.fn(async () => ({
    ramBytes: 32 * 1024 ** 3,
    vramBytes: 12 * 1024 ** 3,
    gpuName: "Test GPU",
  })),
  listRuntimes: vi.fn(async () => []),
  installComfyui: vi.fn(async () => ({ id: "comfy" })),
  startComfyui: vi.fn(async () => ({ id: "comfy" })),
  stopComfyui: vi.fn(async () => ({ id: "comfy" })),
  comfyLaunchOptions: vi.fn(async () => ({
    saved: { lowVram: false, cudaDevice: null, disableMetadata: false },
    running: null,
    restartNeeded: false,
  })),
  setComfyLaunchOptions: vi.fn(async (saved: unknown) => ({
    saved,
    running: null,
    restartNeeded: false,
  })),
  comfyuiStatus: vi.fn(async () => ({
    processAlive: false,
    healthy: false,
    port: 0,
    runtime: null,
  })),
  runtimePinsStatus: vi.fn(async () => ({
    comfy: { expected: "v1", installed: null, matches: false },
  })),
  openExternalUrl: vi.fn(async () => {}),
  getDataDirInfo: vi.fn(async () => ({
    path: "C:/data",
    isCustom: false,
    locatorPath: "C:/data",
    defaultPath: "C:/data",
    storageChosen: true,
  })),
  pickDataDir: vi.fn(async () => "D:/data"),
  isDataDirMoving: vi.fn(async () => false),
  setDataDir: vi.fn(async () => ({
    path: "D:/data",
    needsRestart: true,
    migrated: false,
  })),
  openDataDir: vi.fn(async () => "C:/data"),
  openLogsDir: vi.fn(async () => "C:/logs"),
  collectDiagnostics: vi.fn(async () => "Open Gen Studio diagnostics"),
  relaunchApp: vi.fn(async () => {}),
  showSnapLayouts: vi.fn(async () => {}),
}))

vi.mock("@/lib/generated/bindings", () => ({ commands }))

import {
  clearProviderToken,
  collectDiagnostics,
  comfyLaunchOptions,
  comfyuiStatus,
  detectGpu,
  getDataDirInfo,
  getSystemSpecs,
  installComfyui,
  isDataDirMoving,
  isTauri,
  listRuntimes,
  listSettings,
  openDataDir,
  openExternalUrl,
  openLogsDir,
  pickDataDir,
  providerTokenStatus,
  relaunchApp,
  runtimePinsStatus,
  setComfyLaunchOptions,
  setDataDir,
  setProviderToken,
  setSetting,
  showSnapLayouts,
  startComfyui,
  stopComfyui,
} from "./runtime"

beforeEach(() => {
  vi.clearAllMocks()
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__
  delete (window as Window & { __TAURI_INTERNALS__?: unknown })
    .__TAURI_INTERNALS__
})

afterEach(() => {
  delete (window as Window & { __TAURI__?: unknown }).__TAURI__
  delete (window as Window & { __TAURI_INTERNALS__?: unknown })
    .__TAURI_INTERNALS__
})

describe("isTauri", () => {
  it("detects Tauri globals on window", () => {
    expect(isTauri()).toBe(false)
    ;(window as Window & { __TAURI__?: unknown }).__TAURI__ = {}
    expect(isTauri()).toBe(true)
    delete (window as Window & { __TAURI__?: unknown }).__TAURI__
    ;(
      window as Window & { __TAURI_INTERNALS__?: unknown }
    ).__TAURI_INTERNALS__ = {}
    expect(isTauri()).toBe(true)
  })
})
describe("runtime command wrappers", () => {
  it("delegates settings, tokens, gpu, and comfy lifecycle", async () => {
    await expect(listSettings()).resolves.toEqual({ k: "v" })
    await setSetting("ui_gallery_open", "1")
    expect(commands.setSetting).toHaveBeenCalledWith("ui_gallery_open", "1")
    await setProviderToken("huggingFace", "tok")
    expect(commands.setProviderToken).toHaveBeenCalledWith("huggingFace", "tok")
    await clearProviderToken("civitAi")
    expect(commands.clearProviderToken).toHaveBeenCalledWith("civitAi")
    await providerTokenStatus()
    expect(commands.providerTokenStatus).toHaveBeenCalled()
    await detectGpu()
    await expect(getSystemSpecs()).resolves.toEqual({
      ramBytes: 32 * 1024 ** 3,
      vramBytes: 12 * 1024 ** 3,
      gpuName: "Test GPU",
    })
    expect(commands.getSystemSpecs).toHaveBeenCalled()
    await listRuntimes()
    await installComfyui()
    await startComfyui()
    await stopComfyui()
    await comfyuiStatus()
    await runtimePinsStatus()
    expect(commands.runtimePinsStatus).toHaveBeenCalled()
  })

  it("delegates ComfyUI launch options", async () => {
    await comfyLaunchOptions()
    expect(commands.comfyLaunchOptions).toHaveBeenCalled()
    const options = { lowVram: true, cudaDevice: 1, disableMetadata: true }
    await expect(setComfyLaunchOptions(options)).resolves.toEqual({
      saved: options,
      running: null,
      restartNeeded: false,
    })
    expect(commands.setComfyLaunchOptions).toHaveBeenCalledWith(options)
  })

  it("delegates data directory commands", async () => {
    await expect(getDataDirInfo()).resolves.toEqual({
      path: "C:/data",
      isCustom: false,
      locatorPath: "C:/data",
      defaultPath: "C:/data",
      storageChosen: true,
    })
    await expect(pickDataDir()).resolves.toBe("D:/data")
    await expect(isDataDirMoving()).resolves.toBe(false)
    expect(commands.isDataDirMoving).toHaveBeenCalled()
    await expect(setDataDir("D:/data")).resolves.toEqual({
      path: "D:/data",
      needsRestart: true,
      migrated: false,
    })
    expect(commands.setDataDir).toHaveBeenCalledWith("D:/data")
    await openDataDir()
    expect(commands.openDataDir).toHaveBeenCalled()
    await expect(openLogsDir()).resolves.toBe("C:/logs")
    expect(commands.openLogsDir).toHaveBeenCalled()
    await expect(collectDiagnostics()).resolves.toBe(
      "Open Gen Studio diagnostics"
    )
    await relaunchApp()
    expect(commands.relaunchApp).toHaveBeenCalled()
    await showSnapLayouts()
    expect(commands.showSnapLayouts).toHaveBeenCalled()
  })

  it("opens external urls via window or Tauri command", async () => {
    const open = vi.spyOn(window, "open").mockImplementation(() => null)
    await openExternalUrl("https://example.com")
    expect(open).toHaveBeenCalledWith(
      "https://example.com",
      "_blank",
      "noopener,noreferrer"
    )
    expect(commands.openExternalUrl).not.toHaveBeenCalled()

    ;(window as Window & { __TAURI__?: unknown }).__TAURI__ = {}
    await openExternalUrl("https://tauri.dev")
    expect(commands.openExternalUrl).toHaveBeenCalledWith("https://tauri.dev")
    open.mockRestore()
  })
})
