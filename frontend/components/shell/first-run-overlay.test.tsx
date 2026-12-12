/** @vitest-environment jsdom */
import type React from "react"
import { act, render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import type { Blueprint, DownloadSpec, PromptToolsModels } from "@/lib/host"
import {
  makeDownloadJob,
  makeGpuAdapter,
  makeGpuInfo,
  makePromptToolsModels,
} from "@/test/fixtures"
import type { HostFns } from "@/test/mocks/host"

const useMediaQuery = vi.hoisted(() => vi.fn(() => false))

vi.mock("@/hooks/use-media-query", () => ({
  useMediaQuery: (...a: Parameters<typeof useMediaQuery>) =>
    useMediaQuery(...a),
}))

vi.mock("@/lib/host/blueprints", () => ({
  getBlueprint: vi.fn(async () => ({
    id: "krea2-turbo",
    name: "Krea 2 Turbo",
    models: [],
    modelCount: 0,
  })),
}))

const store = vi.hoisted(() => ({
  startupHydrated: true,
  firstRunComplete: false as boolean | null,
  markFirstRunComplete: vi.fn(async () => {
    store.firstRunComplete = true
  }),
  blueprintsLoaded: true,
  blueprintsError: null as string | null,
  reloadBlueprints: vi.fn(async () => true),
  blueprints: [
    {
      id: "krea2-turbo",
      name: "Krea 2 Turbo",
      category: "image",
      description: "Fast",
      arch: "krea2",
      runtime: "comfyui",
      source: "official",
      minimumVramGb: null,
      modelCount: 1,
      modelsReady: 0,
      totalSizeBytes: null,
      localSizeBytes: 0,
      dir: "",
      thumbnailPath: null,
    },
  ] as Blueprint[],
  runtimes: [] as never[],
  gpu: null as null | {
    needsVendorChoice: boolean
    adapters: { vendor: string; name: string; memoryTotal: string | null }[]
  },
  runtimeBusy: false,
  setRuntimeBusy: vi.fn((v: boolean) => {
    store.runtimeBusy = v
  }),
  runtimeMessage: null as string | null,
  downloadSnapshot: { active: null, paused: [], queued: [], history: [] } as {
    active: null | {
      kind: string
      spec: DownloadSpec
      status: string
      error: string | null
    }
    paused: { kind: string; spec: DownloadSpec }[]
    queued: { kind: string; spec: DownloadSpec }[]
    history: {
      kind: string
      spec: DownloadSpec
      status: string
      error: string | null
    }[]
  },
  setDownloadSnapshot: vi.fn((next: unknown) => {
    store.downloadSnapshot =
      typeof next === "function"
        ? (
            next as (
              s: typeof store.downloadSnapshot
            ) => typeof store.downloadSnapshot
          )(store.downloadSnapshot)
        : (next as typeof store.downloadSnapshot)
  }),
  downloadSpeedBps: 0,
  handleInstallComfy: vi.fn(async () => {}),
  // Same contract as the real store: resolves with a result, never rejects.
  requestBlueprintInstall: vi.fn<
    (
      id: string,
      opts?: { notify?: boolean }
    ) => Promise<
      | { ok: true; status: string; jobId: string | null }
      | { ok: false; error: string }
    >
  >(async () => ({ ok: true, status: "queued", jobId: "bp-job" })),
  selectBlueprint: vi.fn(),
  pauseDownload: vi.fn<(jobId: string) => Promise<void>>(async () => {}),
  resumeDownload: vi.fn<(jobId: string) => Promise<void>>(async () => {}),
  cancelDownload: vi.fn<(jobId: string) => Promise<void>>(async () => {}),
  setGpu: vi.fn((next: unknown) => {
    store.gpu =
      typeof next === "function"
        ? (next as (g: typeof store.gpu) => typeof store.gpu)(store.gpu)
        : (next as typeof store.gpu)
  }),
  setGpuVendorDialogOpen: vi.fn(),
  setFirstRunCoverReady: vi.fn(),
  // Same contract as the real store: true once the token / licence dialogs are done,
  // false on cancel.
  passInstallGates: vi.fn<
    (row: { kind: "blueprint"; id: string }) => Promise<boolean>
  >(async () => true),
  promptToolsModels: null as PromptToolsModels | null,
  setPromptToolsModels: vi.fn((models: PromptToolsModels) => {
    store.promptToolsModels = models
  }),
  refreshPromptToolsModels: vi.fn(async () => {}),
}))

// Chat mode's flag: off unless a test turns it on, or `null` for the real flag as shipped.
const chatFlag = vi.hoisted(() => ({ on: false as boolean | null }))
vi.mock("@/lib/chat/flag", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/lib/chat/flag")>()
  return { ...real, chatEnabled: () => chatFlag.on ?? real.chatEnabled() }
})

// Page changes the wizard asks for (opening Chat once setup is done).
const pushStudioPath = vi.hoisted(() => vi.fn<(path: string) => void>())
vi.mock("@/components/studio/studio-router", () => ({
  pushStudioPath: (path: string) => pushStudioPath(path),
}))

const host = await vi.hoisted(async () => {
  const { makeDownloadJob } = await import("@/test/fixtures")
  return {
    isTauri: vi.fn(() => true),
    listSettings: vi.fn(async () => ({})),
    setSetting: vi.fn<(key: string, value: string) => Promise<void>>(
      async () => {}
    ),
    getSystemSpecs: vi.fn(async () => ({
      ramBytes: 32 * 1024 ** 3,
      vramBytes: 12 * 1024 ** 3,
      gpuName: "Test GPU",
    })),
    // The overlay treats a failed detection as "no GPU info".
    detectGpu: vi.fn<HostFns["detectGpu"]>(async () => {
      throw new Error("GPU detection unavailable")
    }),
    getDataDirInfo: vi.fn(async () => ({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: true,
    })),
    pickDataDir: vi.fn<HostFns["pickDataDir"]>(async () => null),
    setDataDir: vi.fn(async () => ({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      needsRestart: false,
      migrated: false,
    })),
    relaunchApp: vi.fn(async () => {}),
    getDriveSpace: vi.fn<HostFns["getDriveSpace"]>(async () => ({
      freeBytes: 400 * 1024 ** 3,
      totalBytes: 1000 * 1024 ** 3,
    })),
    listDownloads: vi.fn<HostFns["listDownloads"]>(async () => ({
      active: makeDownloadJob({
        kind: "runtime",
        spec: { kind: "runtime", engine: "comfyui" },
        status: "queued",
        error: null,
      }),
      paused: [],
      queued: [],
      history: [],
    })),
    listPromptToolsModels: vi.fn<HostFns["listPromptToolsModels"]>(),
    setPromptToolsModel: vi.fn<HostFns["setPromptToolsModel"]>(async () => {}),
    ensureDownload: vi.fn<HostFns["ensureDownload"]>(async () => ({
      status: "queued",
      jobId: "chat-job",
      message: null,
    })),
  }
})

vi.mock("@/components/studio/store", () => {
  const useStudioStore = (sel: (s: typeof store) => unknown) => sel(store)
  useStudioStore.getState = () => store
  return { useStudioStore }
})

vi.mock("@/lib/host", () => ({
  isTauri: () => host.isTauri(),
  listSettings: (...a: Parameters<typeof host.listSettings>) =>
    host.listSettings(...a),
  setSetting: (...a: Parameters<typeof host.setSetting>) =>
    host.setSetting(...a),
  getSystemSpecs: (...a: Parameters<typeof host.getSystemSpecs>) =>
    host.getSystemSpecs(...a),
  detectGpu: (...a: Parameters<typeof host.detectGpu>) => host.detectGpu(...a),
  getDataDirInfo: (...a: Parameters<typeof host.getDataDirInfo>) =>
    host.getDataDirInfo(...a),
  pickDataDir: (...a: Parameters<typeof host.pickDataDir>) =>
    host.pickDataDir(...a),
  setDataDir: (...a: Parameters<typeof host.setDataDir>) =>
    host.setDataDir(...a),
  relaunchApp: (...a: Parameters<typeof host.relaunchApp>) =>
    host.relaunchApp(...a),
  getDriveSpace: (...a: Parameters<typeof host.getDriveSpace>) =>
    host.getDriveSpace(...a),
  listDownloads: (...a: Parameters<typeof host.listDownloads>) =>
    host.listDownloads(...a),
  listPromptToolsModels: () => host.listPromptToolsModels(),
  setPromptToolsModel: (...a: Parameters<typeof host.setPromptToolsModel>) =>
    host.setPromptToolsModel(...a),
  ensureDownload: (...a: Parameters<typeof host.ensureDownload>) =>
    host.ensureDownload(...a),
  gallerySrc: (p: string) => p,
}))

vi.mock("@/lib/notify", () => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
}))

vi.mock("@/components/shell/titlebar", () => ({
  Titlebar: ({ leading }: { leading?: React.ReactNode }) => (
    <div data-testid="titlebar">{leading}</div>
  ),
}))

vi.mock("@/components/shell/first-run-install-progress", () => ({
  FirstRunInstallProgress: ({ error }: { error: string | null }) => (
    <div data-testid="install-progress">
      {error ? `error:${error}` : "progress"}
    </div>
  ),
}))

import { FirstRunOverlay } from "./first-run-overlay"

const GB = 1024 ** 3

function readyComfy() {
  return {
    id: "r1",
    engine: "comfyui",
    installState: "installed",
    status: "stopped",
    installPath: "C:/comfy",
    version: "v1",
    port: 8188,
    error: null,
    lastStartError: null as string | null,
    createdAt: 0,
    updatedAt: 0,
  }
}

describe("FirstRunOverlay", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    useMediaQuery.mockReturnValue(false)
    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({})
    host.setSetting.mockResolvedValue(undefined)
    host.getSystemSpecs.mockResolvedValue({
      ramBytes: 32 * 1024 ** 3,
      vramBytes: 12 * 1024 ** 3,
      gpuName: "Test GPU",
    })
    host.detectGpu.mockRejectedValue(new Error("GPU detection unavailable"))
    host.getDriveSpace.mockResolvedValue({
      freeBytes: 400 * 1024 ** 3,
      totalBytes: 1000 * 1024 ** 3,
    })
    host.listDownloads.mockResolvedValue({
      active: makeDownloadJob({
        kind: "runtime",
        spec: { kind: "runtime", engine: "comfyui" },
        status: "queued",
        error: null,
      }),
      paused: [],
      queued: [],
      history: [],
    })
    store.handleInstallComfy.mockResolvedValue(undefined)
    store.passInstallGates.mockResolvedValue(true)
    store.requestBlueprintInstall.mockResolvedValue({
      ok: true,
      status: "queued",
      jobId: "bp-job",
    })
    store.reloadBlueprints.mockResolvedValue(true)
    chatFlag.on = false
    store.promptToolsModels = null
    host.listPromptToolsModels.mockResolvedValue(
      makePromptToolsModels({ recommended: "qwen3.5-9b", vramBytes: 12 * GB })
    )
    host.ensureDownload.mockResolvedValue({
      status: "queued",
      jobId: "chat-job",
      message: null,
    })
    store.startupHydrated = true
    store.firstRunComplete = false
    store.blueprintsLoaded = true
    store.blueprintsError = null
    store.runtimes = []
    store.gpu = null
    store.runtimeBusy = false
    store.runtimeMessage = null
    store.downloadSnapshot = {
      active: null,
      paused: [],
      queued: [],
      history: [],
    }
    store.blueprints = [
      {
        id: "krea2-turbo",
        name: "Krea 2 Turbo",
        category: "image",
        description: "Fast",
        arch: "krea2",
        runtime: "comfyui",
        source: "official",
        minimumVramGb: null,
        modelCount: 1,
        modelsReady: 0,
        totalSizeBytes: null,
        localSizeBytes: 0,
        dir: "",
        thumbnailPath: "/thumb.png",
      },
      {
        id: "other-official",
        name: "Other Pack",
        category: "image",
        description: "Extra",
        arch: "sdxl",
        runtime: "comfyui",
        source: "official",
        minimumVramGb: null,
        modelCount: 1,
        modelsReady: 0,
        totalSizeBytes: null,
        localSizeBytes: 0,
        dir: "",
        thumbnailPath: null,
      },
    ] as never[]
  })

  async function waitForEnabled(name: string | RegExp) {
    await waitFor(() => {
      expect(screen.getByRole("button", { name })).toBeEnabled()
    })
  }

  it("does not render outside Tauri", async () => {
    host.isTauri.mockReturnValue(false)
    const { container } = render(<FirstRunOverlay />)
    await waitFor(() => {
      expect(container.firstChild).toBeNull()
    })
  })

  it("shows storage first when not chosen yet", async () => {
    const user = userEvent.setup()
    host.getDataDirInfo.mockResolvedValueOnce({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    expect(screen.getByText("Setup · Storage")).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: /Default location/i })
    ).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Continue" }))
    await waitFor(() => {
      expect(host.setDataDir).toHaveBeenCalledWith(null)
    })
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
  })

  it("skips the step fade when reduced motion is preferred", async () => {
    const user = userEvent.setup()
    useMediaQuery.mockReturnValue(true)
    host.getDataDirInfo.mockResolvedValueOnce({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
  })

  it("shows hardware warning first when under minimum specs", async () => {
    const user = userEvent.setup()
    host.getSystemSpecs.mockResolvedValue({
      ramBytes: 8 * 1024 ** 3,
      vramBytes: 2 * 1024 ** 3,
      gpuName: "Intel Iris Xe",
    })
    host.getDataDirInfo.mockResolvedValueOnce({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("This PC may be under-powered")
    ).toBeInTheDocument()
    expect(screen.getByText("Setup · Hardware")).toBeInTheDocument()
    expect(
      screen.getByText(/Detected GPU:\s*Intel Iris Xe/)
    ).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Continue anyway" }))
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    await waitFor(() => {
      expect(host.setSetting).toHaveBeenCalledWith(
        "ui_first_run_v1",
        expect.stringContaining('"specsBypassed":true')
      )
    })
    await waitForEnabled("Back")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(
      await screen.findByText("This PC may be under-powered")
    ).toBeInTheDocument()
  })

  it("fills VRAM from detectGpu when getSystemSpecs is denied", async () => {
    host.getSystemSpecs.mockRejectedValueOnce(new Error("not allowed"))
    host.detectGpu.mockResolvedValueOnce({
      available: true,
      name: "NVIDIA GeForce RTX 4080 SUPER",
      memoryTotal: "16376 MiB",
      driverVersion: null,
      vendor: "nvidia",
      nvidiaVariant: null,
      needsVendorChoice: true,
      unsupportedReason: null,
      adapters: [
        {
          vendor: "nvidia",
          name: "NVIDIA GeForce RTX 4080 SUPER",
          memoryTotal: "16376 MiB",
          driverVersion: null,
          computeCap: null,
          cudaVersion: null,
          integrated: false,
          cudaIndex: null,
          unsupportedReason: null,
        },
      ],
      error: null,
    })
    host.getDataDirInfo.mockResolvedValueOnce({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    render(<FirstRunOverlay />)
    // RAM unknown + 16GB VRAM still fails the 16GB RAM floor → hardware step.
    expect(
      await screen.findByText("This PC may be under-powered")
    ).toBeInTheDocument()
    expect(screen.getByText("15.9 GB")).toBeInTheDocument()
    expect(
      screen.getByText(/Detected GPU:\s*NVIDIA GeForce RTX 4080 SUPER/)
    ).toBeInTheDocument()
  })

  it("still boots Hardware when detectGpu fails", async () => {
    host.getSystemSpecs.mockResolvedValueOnce({
      ramBytes: 8 * 1024 ** 3,
      vramBytes: 2 * 1024 ** 3,
      gpuName: "Intel Iris Xe",
    })
    host.detectGpu.mockRejectedValueOnce(new Error("gpu probe failed"))
    host.getDataDirInfo.mockResolvedValueOnce({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("This PC may be under-powered")
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Detected GPU:\s*Intel Iris Xe/)
    ).toBeInTheDocument()
  })

  it("flags a GPU that can't run its build before anything downloads", async () => {
    const user = userEvent.setup()
    const reason =
      "Intel(R) UHD Graphics 620 can't run ComfyUI's Intel build, which needs Intel Arc graphics."
    host.detectGpu.mockResolvedValueOnce(
      makeGpuInfo({
        available: true,
        name: "Intel(R) UHD Graphics 620",
        memoryTotal: "16384 MiB",
        vendor: "intel",
        unsupportedReason: reason,
        adapters: [
          makeGpuAdapter("intel", {
            name: "Intel(R) UHD Graphics 620",
            memoryTotal: "16384 MiB",
            integrated: true,
            cudaIndex: null,
            unsupportedReason: reason,
          }),
        ],
      })
    )
    render(<FirstRunOverlay />)
    // Enough RAM and (shared) memory, but the GPU itself can't run the build.
    expect(
      await screen.findByText("This GPU can't run local models")
    ).toBeInTheDocument()
    expect(
      screen.getByText((text) => text.startsWith(reason))
    ).toBeInTheDocument()
    expect(host.setSetting).not.toHaveBeenCalledWith(
      "ui_first_run_v1",
      expect.stringContaining('"step":"install"')
    )
    await user.click(screen.getByRole("button", { name: "Continue anyway" }))
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
  })

  it("returns from blueprint to storage when GPU is not required", async () => {
    const user = userEvent.setup()
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    await waitForEnabled("Back")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
  })

  it("reuses the GPU startup already detected instead of detecting again", async () => {
    store.gpu = {
      needsVendorChoice: true,
      adapters: [{ vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" }],
    }
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "gpu",
        blueprintId: null,
      }),
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    expect(host.detectGpu).not.toHaveBeenCalled()
    expect(store.setGpu).not.toHaveBeenCalled()
  })

  it("returns from GPU to storage, then relocates with overlay + relaunch", async () => {
    const user = userEvent.setup()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [{ vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" }],
    }
    host.getDataDirInfo.mockResolvedValue({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: true,
    })
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "gpu",
        blueprintId: null,
      }),
    })
    host.pickDataDir.mockResolvedValueOnce("D:/Open Gen Studio")
    host.setDataDir.mockResolvedValueOnce({
      path: "D:/Open Gen Studio",
      needsRestart: true,
      migrated: true,
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    await waitForEnabled("Back")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /Custom location/i }))
    await waitFor(() => expect(host.pickDataDir).toHaveBeenCalled())
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    await waitFor(() => {
      expect(host.setDataDir).toHaveBeenCalledWith("D:/Open Gen Studio")
      expect(host.relaunchApp).toHaveBeenCalled()
    })
  })

  it("handles custom pick cancel, pick errors, and confirm failures", async () => {
    const user = userEvent.setup()
    host.getDataDirInfo.mockResolvedValue({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()

    host.pickDataDir.mockResolvedValueOnce(null)
    await user.click(screen.getByRole("button", { name: /Custom location/i }))
    await waitFor(() => expect(host.pickDataDir).toHaveBeenCalled())
    expect(host.setDataDir).not.toHaveBeenCalled()
    expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled()
    // Defensive no-op if Continue is invoked without a custom path.
    await userEvent
      .setup({ pointerEventsCheck: 0 })
      .click(screen.getByRole("button", { name: "Continue" }))
    expect(host.setDataDir).not.toHaveBeenCalled()

    // Switching back to default clears custom mode and re-enables Continue.
    await user.click(screen.getByRole("button", { name: /Default location/i }))
    expect(screen.getByRole("button", { name: "Continue" })).toBeEnabled()

    host.pickDataDir.mockRejectedValueOnce(new Error("picker blew up"))
    await user.click(screen.getByRole("button", { name: /Custom location/i }))
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not choose folder"
    )
    expect(screen.getByRole("alert")).toHaveTextContent("picker blew up")

    host.pickDataDir.mockResolvedValueOnce("D:/Open Gen Studio")
    host.setDataDir.mockRejectedValueOnce("disk full")
    await user.click(screen.getByRole("button", { name: /Custom location/i }))
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not set data folder"
    )
    expect(screen.getByRole("alert")).toHaveTextContent("disk full")
  })

  it("ends a relocate overlay when move succeeds without restart", async () => {
    const user = userEvent.setup()
    const { getDataDirMoveActive, endDataDirMove } =
      await import("@/lib/data-dir-move")
    endDataDirMove()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [{ vendor: "nvidia", name: "RTX", memoryTotal: null }],
    }
    host.getDataDirInfo
      .mockResolvedValueOnce({
        path: "C:/Old",
        isCustom: true,
        locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
        defaultPath: "C:/Users/test/Open Gen Studio",
        storageChosen: true,
      })
      .mockResolvedValueOnce({
        path: "D:/New",
        isCustom: true,
        locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
        defaultPath: "C:/Users/test/Open Gen Studio",
        storageChosen: true,
      })
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "gpu",
        blueprintId: null,
      }),
    })
    host.pickDataDir.mockResolvedValueOnce("D:/New")
    host.setDataDir.mockResolvedValueOnce({
      path: "D:/New",
      needsRestart: false,
      migrated: true,
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /Custom location/i }))
    await waitFor(() => expect(host.pickDataDir).toHaveBeenCalled())
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    await waitFor(() => {
      expect(host.setDataDir).toHaveBeenCalledWith("D:/New")
    })
    expect(getDataDirMoveActive()).toBe(false)
  })

  it("ends the relocate overlay when a move fails", async () => {
    const user = userEvent.setup()
    const { getDataDirMoveActive, endDataDirMove } =
      await import("@/lib/data-dir-move")
    endDataDirMove()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [{ vendor: "nvidia", name: "RTX", memoryTotal: null }],
    }
    host.getDataDirInfo.mockResolvedValue({
      path: "C:/Old",
      isCustom: true,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: true,
    })
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "gpu",
        blueprintId: null,
      }),
    })
    host.pickDataDir.mockResolvedValueOnce("D:/New")
    host.setDataDir.mockRejectedValueOnce(new Error("copy failed"))
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /Custom location/i }))
    await waitFor(() => expect(host.pickDataDir).toHaveBeenCalled())
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not set data folder"
    )
    expect(screen.getByRole("alert")).toHaveTextContent("copy failed")
    expect(getDataDirMoveActive()).toBe(false)
  })

  it("goes from a pick that needs no account straight to Install, no token asked", async () => {
    const user = userEvent.setup()
    render(<FirstRunOverlay />)

    const dialog = await screen.findByRole("dialog", {
      name: "Set up Open Gen Studio",
    })
    expect(dialog).toBeInTheDocument()
    expect(dialog).toHaveClass("z-(--z-first-run)")
    expect(screen.getByText("Open Gen Studio")).toBeInTheDocument()
    expect(screen.getByText("Setup · Blueprint")).toBeInTheDocument()
    expect(screen.getByText("Pick your first Blueprint")).toBeInTheDocument()
    expect(screen.getByText("Krea 2 Turbo")).toBeInTheDocument()
    expect(screen.getByText("More Official")).toBeInTheDocument()

    await user.click(screen.getByRole("button", { name: /Other Pack/i }))
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))

    expect(await screen.findByText("Installing")).toBeInTheDocument()
    expect(screen.queryByText(/Hugging Face/)).toBeNull()
    expect(store.passInstallGates).not.toHaveBeenCalled()
    expect(host.setSetting).toHaveBeenCalledWith(
      "ui_first_run_v1",
      JSON.stringify({
        step: "install",
        blueprintId: "other-official",
        specsBypassed: false,
        chatModelId: null,
        startMode: null,
      })
    )
  })

  describe("recommended picks and the account step", () => {
    /** The three featured picks (FLUX 3 Klein and Krea 2 need a token) plus another. */
    function useFeaturedPicks(
      fluxVramGb: number | null = null,
      ideogramVramGb: number | null = null
    ) {
      const [krea, other] = store.blueprints
      store.blueprints = [
        { ...krea!, id: "z-image-turbo", name: "Z-Image Turbo" },
        { ...krea!, requiresHfToken: true },
        {
          ...krea!,
          id: "ideogram4-6",
          name: "Ideogram 4.6",
          requiresHfToken: true,
          minimumVramGb: ideogramVramGb,
        },
        {
          ...krea!,
          id: "flux3-image-klein",
          name: "FLUX 3 Image Klein",
          requiresHfToken: true,
          minimumVramGb: fluxVramGb,
        },
        other!,
      ]
    }

    function cardNamed(name: string) {
      return screen.getByText(name).closest("button")!
    }

    it("lists Ideogram 4.6, FLUX 3 Image Klein and Krea 2 Turbo in order, Ideogram picked", async () => {
      useFeaturedPicks()
      render(<FirstRunOverlay />)
      const recommended = (await screen.findByText("Recommended")).closest(
        "section"
      )!
      const names = Array.from(recommended.querySelectorAll("button")).map(
        (b) => b.querySelector(".font-medium")?.textContent
      )
      expect(names).toEqual([
        "Ideogram 4.6",
        "FLUX 3 Image Klein",
        "Krea 2 Turbo",
      ])
      expect(cardNamed("Ideogram 4.6")).toHaveAttribute("aria-pressed", "true")
      // Token-needing picks are shown, with a note saying what they need.
      expect(
        within(cardNamed("Ideogram 4.6")).getByText(
          "Needs a free Hugging Face account"
        )
      ).toBeInTheDocument()
      expect(
        within(cardNamed("Z-Image Turbo")).queryByText(/Needs a free/)
      ).toBeNull()
    })

    it("picks the first featured Blueprint that fits when Ideogram 4.6 and FLUX 3 Image Klein don't", async () => {
      // 12 GB detected; both need 16 GB here.
      useFeaturedPicks(16, 16)
      render(<FirstRunOverlay />)
      await screen.findByText("Recommended")
      expect(cardNamed("Krea 2 Turbo")).toHaveAttribute("aria-pressed", "true")
      expect(cardNamed("FLUX 3 Image Klein")).toHaveAttribute(
        "aria-pressed",
        "false"
      )
    })

    it("runs the token and licence dialogs before Install for a pick that needs an account", async () => {
      const user = userEvent.setup()
      useFeaturedPicks()
      let finishGates: (passed: boolean) => void = () => {}
      store.passInstallGates.mockImplementationOnce(
        () =>
          new Promise<boolean>((resolve) => {
            finishGates = resolve
          })
      )
      render(<FirstRunOverlay />)
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))

      expect(store.passInstallGates).toHaveBeenCalledWith({
        kind: "blueprint",
        id: "ideogram4-6",
      })
      // Still on the picks while the dialogs are open: nothing installs yet.
      expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled()
      expect(screen.getByText("Setup · Blueprint")).toBeInTheDocument()
      expect(host.setSetting).not.toHaveBeenCalledWith(
        "ui_first_run_v1",
        expect.stringContaining('"install"')
      )

      await act(async () => finishGates(true))
      expect(await screen.findByText("Installing")).toBeInTheDocument()
      expect(host.setSetting).toHaveBeenCalledWith(
        "ui_first_run_v1",
        JSON.stringify({
          step: "install",
          blueprintId: "ideogram4-6",
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        })
      )
    })

    it("goes back to the picks on cancel, suggesting Z-Image Turbo, which needs no dialogs", async () => {
      const user = userEvent.setup()
      // 12 GB detected and Ideogram needs 16 GB, so the Z-Image Turbo backup is recommended.
      useFeaturedPicks(null, 16)
      store.passInstallGates.mockResolvedValueOnce(false)
      render(<FirstRunOverlay />)
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))

      expect(
        await screen.findByText("No Hugging Face account?")
      ).toBeInTheDocument()
      expect(screen.getByText("Setup · Blueprint")).toBeInTheDocument()
      expect(screen.getByRole("button", { name: "Continue" })).toBeEnabled()

      await user.click(
        screen.getByRole("button", { name: "Use Z-Image Turbo" })
      )
      expect(cardNamed("Z-Image Turbo")).toHaveAttribute("aria-pressed", "true")
      expect(screen.queryByText("No Hugging Face account?")).toBeNull()
      await user.click(screen.getByRole("button", { name: "Continue" }))

      expect(await screen.findByText("Installing")).toBeInTheDocument()
      expect(store.passInstallGates).toHaveBeenCalledTimes(1)
      expect(host.setSetting).toHaveBeenCalledWith(
        "ui_first_run_v1",
        JSON.stringify({
          step: "install",
          blueprintId: "z-image-turbo",
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        })
      )
    })
  })

  it("starts the ComfyUI download on the Blueprint step, before Install", async () => {
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalledTimes(1)
    })
    // The Blueprint download still waits for Install.
    expect(store.requestBlueprintInstall).not.toHaveBeenCalled()
  })

  it("doesn't start ComfyUI before storage and the GPU are chosen", async () => {
    store.gpu = {
      needsVendorChoice: true,
      adapters: [
        { vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" },
        { vendor: "amd", name: "RX", memoryTotal: null },
      ],
    }
    host.getDataDirInfo.mockResolvedValueOnce({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    const user = userEvent.setup()
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    expect(store.handleInstallComfy).not.toHaveBeenCalled()

    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalledTimes(1)
    })
  })

  it("reinstalls ComfyUI with the new GPU when the user goes back and changes it", async () => {
    const user = userEvent.setup()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [
        { vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" },
        { vendor: "amd", name: "RX", memoryTotal: null },
      ],
    }
    host.listSettings.mockResolvedValue({
      gpu_vendor: "nvidia",
      ui_first_run_v1: JSON.stringify({
        step: "blueprint",
        blueprintId: null,
      }),
    })
    // ComfyUI is already downloading for the NVIDIA card.
    store.downloadSnapshot = {
      active: makeDownloadJob({
        id: "rt-1",
        kind: "runtime",
        spec: { kind: "runtime", engine: "comfyui" },
        status: "running",
      }),
      paused: [],
      queued: [],
      history: [],
    }
    store.cancelDownload.mockImplementation(async () => {
      store.downloadSnapshot = {
        active: null,
        paused: [],
        queued: [],
        history: [],
      }
    })
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    expect(store.handleInstallComfy).not.toHaveBeenCalled()

    await waitForEnabled("Back")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /AMD/i }))
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))

    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    expect(store.cancelDownload).toHaveBeenCalledWith("rt-1")
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalledTimes(1)
    })
  })

  it("keeps the ComfyUI install when the same GPU is saved again", async () => {
    const user = userEvent.setup()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [
        { vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" },
        { vendor: "amd", name: "RX", memoryTotal: null },
      ],
    }
    host.listSettings.mockResolvedValue({
      gpu_vendor: "nvidia",
      ui_first_run_v1: JSON.stringify({
        step: "blueprint",
        blueprintId: null,
      }),
    })
    store.downloadSnapshot = {
      active: makeDownloadJob({
        id: "rt-1",
        kind: "runtime",
        spec: { kind: "runtime", engine: "comfyui" },
        status: "running",
      }),
      paused: [],
      queued: [],
      history: [],
    }
    render(<FirstRunOverlay />)
    await waitForEnabled("Back")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    expect(store.cancelDownload).not.toHaveBeenCalled()
    expect(store.handleInstallComfy).not.toHaveBeenCalled()
  })

  describe("Start mode step (Chat mode on)", () => {
    beforeEach(() => {
      chatFlag.on = true
    })

    it("asks how to start first, with Studio picked, and saves the choice", async () => {
      const user = userEvent.setup()
      render(<FirstRunOverlay />)
      expect(
        await screen.findByText("How do you want to start?")
      ).toBeInTheDocument()
      expect(screen.getByRole("radio", { name: "Studio" })).toHaveAttribute(
        "aria-checked",
        "true"
      )
      // Nothing before it on a PC that meets the specs: no Back.
      expect(
        screen.queryByRole("button", { name: "Back" })
      ).not.toBeInTheDocument()
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      // The pick is setup's, not Settings → Start in (which stays Where I left off).
      expect(host.setSetting).not.toHaveBeenCalledWith(
        "start_in",
        expect.anything()
      )
      expect(host.setSetting).toHaveBeenCalledWith(
        "ui_first_run_v1",
        JSON.stringify({
          step: "blueprint",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
          chatModelId: null,
          startMode: "studio",
        })
      )
    })

    it("picking Studio skips the chat model, and setup installs only the Blueprint", async () => {
      const user = userEvent.setup()
      render(<FirstRunOverlay />)
      await screen.findByText("How do you want to start?")
      await user.click(screen.getByRole("radio", { name: "Studio" }))
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      await screen.findByText("Pick your first Blueprint")

      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      expect(await screen.findByText("Installing")).toBeInTheDocument()
      expect(
        screen.queryByText("Choose your chat model")
      ).not.toBeInTheDocument()
      expect(
        screen.getByRole("button", { name: "Change Blueprint" })
      ).toBeInTheDocument()
    })

    it("resumes a save on the step, and goes back to it from Storage", async () => {
      const user = userEvent.setup()
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "storage",
          blueprintId: null,
          startMode: "studio",
        }),
      })
      host.getDataDirInfo.mockResolvedValueOnce({
        path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
        isCustom: false,
        locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
        defaultPath: "C:/Users/test/Open Gen Studio",
        storageChosen: false,
      })
      render(<FirstRunOverlay />)
      expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
      await waitForEnabled("Back")
      await user.click(screen.getByRole("button", { name: "Back" }))
      expect(
        await screen.findByText("How do you want to start?")
      ).toBeInTheDocument()
      // The saved pick shows.
      expect(screen.getByRole("radio", { name: "Studio" })).toHaveAttribute(
        "aria-checked",
        "true"
      )
    })

    it("opens Chat once setup is done when starting in Chat", async () => {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          chatModelId: "qwen3.5-4b",
          startMode: "chat",
        }),
      })
      store.runtimes = [readyComfy()] as never[]
      store.blueprints = [
        { ...store.blueprints[0]!, modelsReady: 1 },
      ] as never[]
      host.listPromptToolsModels.mockResolvedValue(
        makePromptToolsModels({ installed: ["qwen3.5-4b"] })
      )
      render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.markFirstRunComplete).toHaveBeenCalledTimes(1)
      })
      // The first launch after setup opens in Chat too ("Where I left off").
      expect(host.setSetting).toHaveBeenCalledWith("ui_last_mode", "chat")
      await waitFor(() => expect(pushStudioPath).toHaveBeenCalledWith("/chat"))
    })

    it("lands in Chat when a save from before the step finishes in Chat", async () => {
      // Made when Chat always asked for its model: no `startMode`, and `start_mode`
      // was never saved.
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          chatModelId: "qwen3.5-4b",
        }),
      })
      store.runtimes = [readyComfy()] as never[]
      store.blueprints = [
        { ...store.blueprints[0]!, modelsReady: 1 },
      ] as never[]
      host.listPromptToolsModels.mockResolvedValue(
        makePromptToolsModels({ installed: ["qwen3.5-4b"] })
      )
      render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.markFirstRunComplete).toHaveBeenCalledTimes(1)
      })
      expect(host.setSetting).toHaveBeenCalledWith("ui_last_mode", "chat")
      await waitFor(() => expect(pushStudioPath).toHaveBeenCalledWith("/chat"))
    })

    it("stays on Studio's page once setup is done when starting in Studio", async () => {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          startMode: "studio",
        }),
      })
      store.runtimes = [readyComfy()] as never[]
      store.blueprints = [
        { ...store.blueprints[0]!, modelsReady: 1 },
      ] as never[]
      render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.markFirstRunComplete).toHaveBeenCalledTimes(1)
      })
      // No chat model was asked for or installed.
      expect(host.setPromptToolsModel).not.toHaveBeenCalled()
      expect(host.ensureDownload).not.toHaveBeenCalled()
      expect(pushStudioPath).not.toHaveBeenCalled()
      // The first launch after setup opens in Studio too.
      expect(host.setSetting).toHaveBeenCalledWith("ui_last_mode", "studio")
    })
  })

  it("asks how to start with the flag as the app ships it", async () => {
    chatFlag.on = null
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("How do you want to start?")
    ).toBeInTheDocument()
  })

  it("never asks how to start while Chat is off", async () => {
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    expect(
      screen.queryByText("How do you want to start?")
    ).not.toBeInTheDocument()
    expect(host.setSetting).not.toHaveBeenCalledWith(
      "start_in",
      expect.anything()
    )
  })

  describe("Chat model step (Chat mode on, starting in Chat)", () => {
    beforeEach(() => {
      chatFlag.on = true
    })

    it("comes after Blueprint, can't be skipped, preselects the recommended model and saves the pick", async () => {
      const user = userEvent.setup()
      render(<FirstRunOverlay />)
      await screen.findByText("How do you want to start?")
      await user.click(screen.getByRole("radio", { name: "Chat" }))
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      await screen.findByText("Pick your first Blueprint")
      await user.click(screen.getByRole("button", { name: /Other Pack/i }))
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))

      expect(
        await screen.findByText("Choose your chat model")
      ).toBeInTheDocument()
      expect(screen.getByText("Setup · Chat model")).toBeInTheDocument()
      const nine = screen.getByText("Qwen3.5 9B").closest("button")!
      const four = screen.getByText("Qwen3.5 4B").closest("button")!
      expect(nine).toHaveAttribute("aria-pressed", "true")
      expect(four).toHaveAttribute("aria-pressed", "false")
      expect(nine).toHaveTextContent("needs about 12 GB of GPU memory")
      expect(four).toHaveTextContent("needs about 8 GB of GPU memory")
      expect(
        screen.queryByRole("button", { name: /skip|later/i })
      ).not.toBeInTheDocument()

      await user.click(four)
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      expect(await screen.findByText("Installing")).toBeInTheDocument()
      expect(host.setSetting).toHaveBeenCalledWith(
        "ui_first_run_v1",
        JSON.stringify({
          step: "install",
          blueprintId: "other-official",
          specsBypassed: false,
          chatModelId: "qwen3.5-4b",
          startMode: "chat",
        })
      )
      expect(
        screen.getByRole("button", { name: "Change chat model" })
      ).toBeInTheDocument()
    })

    it("goes back from the Chat model step to Blueprint", async () => {
      const user = userEvent.setup()
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "chat-model",
          blueprintId: "krea2-turbo",
        }),
      })
      render(<FirstRunOverlay />)
      expect(
        await screen.findByText("Choose your chat model")
      ).toBeInTheDocument()
      await waitForEnabled("Back")
      await user.click(screen.getByRole("button", { name: "Back" }))
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
    })

    it("asks for a chat model when an older save on Install has none", async () => {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
        }),
      })
      render(<FirstRunOverlay />)
      expect(
        await screen.findByText("Choose your chat model")
      ).toBeInTheDocument()
    })

    it("starts the chat model download with the Blueprint, and finishes only once both are installed", async () => {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
          chatModelId: "qwen3.5-9b",
        }),
      })
      host.listDownloads.mockResolvedValue({
        active: null,
        paused: [],
        queued: [
          makeDownloadJob({
            id: "chat-job",
            kind: "prompt-tools",
            spec: { kind: "prompt-tools", provider: "qwen3.5-9b" },
            status: "queued",
          }),
        ],
        history: [],
      })
      store.runtimes = [readyComfy()] as never[]
      const { rerender } = render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
          "krea2-turbo",
          { notify: false }
        )
      })
      await waitFor(() => {
        expect(host.ensureDownload).toHaveBeenCalledWith({
          kind: "prompt-tools",
          provider: "qwen3.5-9b",
        })
      })

      // The Blueprint lands first: setup keeps waiting for the chat model.
      store.blueprints = [
        { ...store.blueprints[0]!, modelsReady: 1 },
      ] as never[]
      rerender(<FirstRunOverlay />)
      await act(async () => {})
      expect(store.markFirstRunComplete).not.toHaveBeenCalled()

      store.promptToolsModels = makePromptToolsModels({
        installed: ["qwen3.5-9b"],
        recommended: "qwen3.5-9b",
      })
      rerender(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.markFirstRunComplete).toHaveBeenCalledTimes(1)
      })
      expect(host.setPromptToolsModel).toHaveBeenCalledWith("qwen3.5-9b")
    })

    it("saves the chat model and finishes once, even when it re-renders during the save", async () => {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          chatModelId: "qwen3.5-4b",
        }),
      })
      let saved!: () => void
      host.setPromptToolsModel.mockImplementation(
        () => new Promise<void>((resolve) => (saved = resolve))
      )
      store.runtimes = [readyComfy()] as never[]
      store.blueprints = [
        { ...store.blueprints[0]!, modelsReady: 1 },
      ] as never[]
      host.listPromptToolsModels.mockResolvedValue(
        makePromptToolsModels({ installed: ["qwen3.5-4b"] })
      )
      const { rerender } = render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(host.setPromptToolsModel).toHaveBeenCalledWith("qwen3.5-4b")
      })

      // A Catalog reload lands while the save is still on its way.
      store.blueprints = [...store.blueprints] as never[]
      rerender(<FirstRunOverlay />)
      await act(async () => {})
      await act(async () => saved())
      await waitFor(() => {
        expect(store.markFirstRunComplete).toHaveBeenCalledTimes(1)
      })
      expect(host.setPromptToolsModel).toHaveBeenCalledTimes(1)
    })

    it("shows a chat model download that failed with Retry", async () => {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          chatModelId: "qwen3.5-9b",
        }),
      })
      host.ensureDownload.mockRejectedValue(new Error("Disk full"))
      store.runtimes = [readyComfy()] as never[]
      render(<FirstRunOverlay />)
      expect(await screen.findByText("error:Disk full")).toBeInTheDocument()
      expect(screen.getByRole("button", { name: "Retry" })).toBeInTheDocument()
    })
  })

  describe("Install step controls", () => {
    function resumeOnInstall() {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
        }),
      })
    }

    it("pauses and resumes the ComfyUI install", async () => {
      const user = userEvent.setup()
      resumeOnInstall()
      store.runtimes = [
        { ...readyComfy(), installState: "installing" },
      ] as never[]
      store.downloadSnapshot = {
        active: makeDownloadJob({
          id: "rt-1",
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
          status: "running",
        }),
        paused: [],
        queued: [],
        history: [],
      }
      const paused = {
        ...store.downloadSnapshot,
        active: { ...store.downloadSnapshot.active!, status: "paused" },
      }
      host.listDownloads.mockResolvedValue(paused as never)
      const { rerender } = render(<FirstRunOverlay />)
      expect(await screen.findByText("Installing")).toBeInTheDocument()

      await waitForEnabled("Pause")
      await user.click(screen.getByRole("button", { name: "Pause" }))
      expect(store.pauseDownload).toHaveBeenCalledWith("rt-1")
      expect(store.cancelDownload).not.toHaveBeenCalled()

      rerender(<FirstRunOverlay />)
      expect(await screen.findByText("Installing (paused)")).toBeInTheDocument()
      await waitForEnabled("Resume")
      await user.click(screen.getByRole("button", { name: "Resume" }))
      expect(store.resumeDownload).toHaveBeenCalledWith("rt-1")
    })

    it("pauses the Blueprint download once ComfyUI is done", async () => {
      const user = userEvent.setup()
      resumeOnInstall()
      store.runtimes = [readyComfy()] as never[]
      store.downloadSnapshot = {
        active: makeDownloadJob({
          id: "bp-job",
          kind: "blueprint",
          spec: { kind: "blueprint", id: "krea2-turbo" },
          status: "running",
        }),
        paused: [],
        queued: [],
        history: [],
      }
      render(<FirstRunOverlay />)
      expect(await screen.findByText("Installing")).toBeInTheDocument()
      await waitForEnabled("Pause")
      await user.click(screen.getByRole("button", { name: "Pause" }))
      expect(store.pauseDownload).toHaveBeenCalledWith("bp-job")
    })

    it("pauses and resumes the chat model download with the Blueprint's (Chat mode on)", async () => {
      const user = userEvent.setup()
      chatFlag.on = true
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
          chatModelId: "qwen3.5-9b",
        }),
      })
      store.runtimes = [readyComfy()] as never[]
      const blueprintJob = makeDownloadJob({
        id: "bp-job",
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
        status: "running",
      })
      const chatJob = makeDownloadJob({
        id: "chat-job",
        kind: "prompt-tools",
        spec: { kind: "prompt-tools", provider: "qwen3.5-9b" },
        status: "queued",
      })
      store.downloadSnapshot = {
        active: blueprintJob,
        paused: [],
        queued: [chatJob],
        history: [],
      }
      const { rerender } = render(<FirstRunOverlay />)
      expect(await screen.findByText("Installing")).toBeInTheDocument()
      await waitForEnabled("Pause")
      await user.click(screen.getByRole("button", { name: "Pause" }))
      expect(store.pauseDownload).toHaveBeenCalledWith("bp-job")
      expect(store.pauseDownload).toHaveBeenCalledWith("chat-job")

      store.downloadSnapshot = {
        active: null,
        paused: [
          { ...blueprintJob, status: "paused" },
          { ...chatJob, status: "paused" },
        ],
        queued: [],
        history: [],
      } as never
      rerender(<FirstRunOverlay />)
      expect(await screen.findByText("Installing (paused)")).toBeInTheDocument()
      await waitForEnabled("Resume")
      await user.click(screen.getByRole("button", { name: "Resume" }))
      expect(store.resumeDownload).toHaveBeenCalledWith("bp-job")
      expect(store.resumeDownload).toHaveBeenCalledWith("chat-job")
    })

    it("Change Blueprint cancels only the Blueprint download and goes back to the picker", async () => {
      const user = userEvent.setup()
      resumeOnInstall()
      store.runtimes = [readyComfy()] as never[]
      store.downloadSnapshot = {
        active: makeDownloadJob({
          id: "bp-job",
          kind: "blueprint",
          spec: { kind: "blueprint", id: "krea2-turbo" },
          status: "running",
        }),
        paused: [],
        queued: [],
        history: [],
      }
      const afterCancel = {
        active: null,
        paused: [],
        queued: [],
        history: [
          makeDownloadJob({
            id: "bp-job",
            kind: "blueprint",
            spec: { kind: "blueprint", id: "krea2-turbo" },
            status: "cancelled",
          }),
        ],
      }
      host.listDownloads.mockResolvedValue(afterCancel)
      render(<FirstRunOverlay />)
      expect(await screen.findByText("Installing")).toBeInTheDocument()

      await waitForEnabled("Change Blueprint")
      await user.click(screen.getByRole("button", { name: "Change Blueprint" }))

      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      expect(store.cancelDownload).toHaveBeenCalledTimes(1)
      expect(store.cancelDownload).toHaveBeenCalledWith("bp-job")
      expect(host.setSetting).toHaveBeenCalledWith(
        "ui_first_run_v1",
        JSON.stringify({
          step: "blueprint",
          blueprintId: "krea2-turbo",
          specsBypassed: false,
          chatModelId: null,
          startMode: null,
        })
      )

      // Picking another one starts that one's download.
      await user.click(screen.getByRole("button", { name: /Other Pack/i }))
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      await waitFor(() => {
        expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
          "other-official",
          { notify: false }
        )
      })
    })

    it("starts afresh when the same Blueprint is picked again after Change Blueprint", async () => {
      const user = userEvent.setup()
      resumeOnInstall()
      store.runtimes = [readyComfy()] as never[]
      store.downloadSnapshot = {
        active: makeDownloadJob({
          id: "bp-job",
          kind: "blueprint",
          spec: { kind: "blueprint", id: "krea2-turbo" },
          status: "running",
        }),
        paused: [],
        queued: [],
        history: [],
      }
      host.listDownloads.mockResolvedValue({
        active: null,
        paused: [],
        queued: [],
        history: [
          makeDownloadJob({
            id: "bp-job",
            kind: "blueprint",
            spec: { kind: "blueprint", id: "krea2-turbo" },
            status: "cancelled",
          }),
        ],
      })
      render(<FirstRunOverlay />)
      await waitForEnabled("Change Blueprint")
      await user.click(screen.getByRole("button", { name: "Change Blueprint" }))
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))

      // No "cancelled" error: the same pick just downloads again.
      await waitFor(() => {
        expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
          "krea2-turbo",
          { notify: false }
        )
      })
      expect(screen.queryByText(/error:/)).toBeNull()
    })

    it("Change Blueprint cancels the job a still-pending Blueprint request queues", async () => {
      const user = userEvent.setup()
      resumeOnInstall()
      store.runtimes = [readyComfy()] as never[]
      let land: (r: {
        ok: true
        status: string
        jobId: string
      }) => void = () => {}
      store.requestBlueprintInstall.mockImplementationOnce(
        () =>
          new Promise((resolve) => {
            land = resolve
          })
      )
      render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
          "krea2-turbo",
          { notify: false }
        )
      })
      await waitForEnabled("Change Blueprint")
      await user.click(screen.getByRole("button", { name: "Change Blueprint" }))
      // Still waiting on the request: nothing to cancel yet, and Install stays up.
      expect(store.cancelDownload).not.toHaveBeenCalled()
      expect(screen.queryByText("Pick your first Blueprint")).toBeNull()

      land({ ok: true, status: "queued", jobId: "bp-late" })
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      expect(store.cancelDownload).toHaveBeenCalledWith("bp-late")
    })

    it("Change Blueprint while ComfyUI installs leaves ComfyUI running", async () => {
      const user = userEvent.setup()
      resumeOnInstall()
      store.runtimes = [
        { ...readyComfy(), installState: "installing" },
      ] as never[]
      store.downloadSnapshot = {
        active: makeDownloadJob({
          id: "rt-1",
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
          status: "running",
        }),
        paused: [],
        queued: [],
        history: [],
      }
      render(<FirstRunOverlay />)
      expect(await screen.findByText("Installing")).toBeInTheDocument()
      await waitForEnabled("Change Blueprint")
      await user.click(screen.getByRole("button", { name: "Change Blueprint" }))
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      expect(store.cancelDownload).not.toHaveBeenCalled()
      expect(store.handleInstallComfy).not.toHaveBeenCalled()
    })

    it("stays on Install with the error when the cancel fails", async () => {
      const user = userEvent.setup()
      resumeOnInstall()
      store.runtimes = [readyComfy()] as never[]
      store.downloadSnapshot = {
        active: makeDownloadJob({
          id: "bp-job",
          kind: "blueprint",
          spec: { kind: "blueprint", id: "krea2-turbo" },
          status: "running",
        }),
        paused: [],
        queued: [],
        history: [],
      }
      store.cancelDownload.mockRejectedValueOnce(new Error("db locked"))
      render(<FirstRunOverlay />)
      await waitForEnabled("Change Blueprint")
      await user.click(screen.getByRole("button", { name: "Change Blueprint" }))
      expect(
        await screen.findByText(
          "error:Couldn't cancel the Blueprint download: db locked"
        )
      ).toBeInTheDocument()
      expect(screen.getByText("Installing")).toBeInTheDocument()
    })
  })

  it("walks GPU → blueprint with back navigation", async () => {
    const user = userEvent.setup()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [
        { vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" },
        { vendor: "amd", name: "RX", memoryTotal: null },
      ],
    }
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "gpu",
        blueprintId: null,
      }),
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /AMD/i }))
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    await waitFor(() => {
      expect(host.setSetting).toHaveBeenCalledWith("gpu_vendor", "amd")
    })
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    await waitForEnabled("Back")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    // The saved pick is still chosen after coming back.
    expect(screen.getByRole("button", { name: /AMD/i })).toHaveAttribute(
      "aria-pressed",
      "true"
    )
    expect(screen.getByRole("button", { name: /NVIDIA/i })).toHaveAttribute(
      "aria-pressed",
      "false"
    )
  })

  it("starts the GPU step on the vendor saved before", async () => {
    const user = userEvent.setup()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [
        { vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" },
        { vendor: "amd", name: "RX", memoryTotal: null },
      ],
    }
    // A saved vendor resumes past GPU; Back still reaches it.
    host.listSettings.mockResolvedValue({
      gpu_vendor: "amd",
      ui_first_run_v1: JSON.stringify({ step: "gpu", blueprintId: null }),
    })
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
    await waitForEnabled("Back")
    await user.click(screen.getByRole("button", { name: "Back" }))
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: /AMD/i })).toHaveAttribute(
      "aria-pressed",
      "true"
    )
  })

  it("is a real modal: the studio behind is inert and focus starts on the step", async () => {
    render(
      <>
        <button type="button">Generate</button>
        <FirstRunOverlay />
      </>
    )
    const heading = await screen.findByRole("heading", {
      name: "Pick your first Blueprint",
    })
    const generate = screen.getByText("Generate")
    await waitFor(() => expect(generate).toHaveAttribute("inert"))
    expect(heading).toHaveFocus()
    expect(
      screen.getByRole("dialog", { name: "Set up Open Gen Studio" })
    ).not.toHaveAttribute("inert")
  })

  it("moves focus to the new step's heading after a step change", async () => {
    const user = userEvent.setup()
    render(<FirstRunOverlay />)
    await screen.findByText("Pick your first Blueprint")
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    // No waitFor on purpose: focus must already be on the heading the moment it
    // appears (same commit), not a task later with <body> focused in between.
    expect(
      await screen.findByRole("heading", { name: "Installing" })
    ).toHaveFocus()
  })

  it("shows which option is chosen with aria-pressed, not just colour", async () => {
    const user = userEvent.setup()
    host.getDataDirInfo.mockResolvedValueOnce({
      path: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      isCustom: false,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: false,
    })
    host.pickDataDir.mockResolvedValueOnce("D:/Open Gen Studio")
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
    const defaultCard = screen.getByRole("button", {
      name: /Default location/i,
    })
    const customCard = screen.getByRole("button", { name: /Custom location/i })
    expect(defaultCard).toHaveAttribute("aria-pressed", "true")
    expect(customCard).toHaveAttribute("aria-pressed", "false")
    await user.click(customCard)
    expect(await screen.findByText("D:/Open Gen Studio")).toBeInTheDocument()
    expect(customCard).toHaveAttribute("aria-pressed", "true")
    expect(defaultCard).toHaveAttribute("aria-pressed", "false")
    // Switching back keeps the picked folder on its card.
    await user.click(defaultCard)
    expect(defaultCard).toHaveAttribute("aria-pressed", "true")
    expect(screen.getByText("D:/Open Gen Studio")).toBeInTheDocument()
  })

  it("marks the picked Blueprint card as pressed", async () => {
    const user = userEvent.setup()
    render(<FirstRunOverlay />)
    const krea = await screen.findByRole("button", { name: /Krea 2 Turbo/i })
    const other = screen.getByRole("button", { name: /Other Pack/i })
    expect(krea).toHaveAttribute("aria-pressed", "true")
    expect(other).toHaveAttribute("aria-pressed", "false")
    await user.click(other)
    expect(other).toHaveAttribute("aria-pressed", "true")
    expect(krea).toHaveAttribute("aria-pressed", "false")
  })

  it("stays on GPU and surfaces a save error", async () => {
    const user = userEvent.setup()
    store.gpu = {
      needsVendorChoice: true,
      adapters: [
        { vendor: "nvidia", name: "RTX", memoryTotal: "12 GB" },
        { vendor: "amd", name: "RX", memoryTotal: null },
      ],
    }
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "gpu",
        blueprintId: null,
      }),
    })
    host.setSetting.mockImplementation(async (key) => {
      if (key === "gpu_vendor") throw new Error("GPU vendor write failed")
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Choose your GPU")).toBeInTheDocument()
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not save GPU"
    )
    expect(screen.getByRole("alert")).toHaveTextContent(
      "GPU vendor write failed"
    )
    expect(screen.getByText("Choose your GPU")).toBeInTheDocument()
    expect(screen.queryByText("Pick your first Blueprint")).toBeNull()
  })

  it("uses reduced-motion stage handoff and Change Blueprint", async () => {
    const user = userEvent.setup()
    useMediaQuery.mockReturnValue(true)
    render(<FirstRunOverlay />)
    await waitForEnabled("Continue")
    await user.click(screen.getByRole("button", { name: "Continue" }))
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    await waitForEnabled("Change Blueprint")
    await user.click(screen.getByRole("button", { name: "Change Blueprint" }))
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
  })

  it("resumes on install step from persisted state", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
    expect(store.requestBlueprintInstall).not.toHaveBeenCalled()
  })

  it("resumes a save on the old Hugging Face step at Install, with its pick", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "hf",
        blueprintId: "other-official",
      }),
    })
    store.runtimes = [readyComfy()] as never[]
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    await waitFor(() => {
      expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
        "other-official",
        { notify: false }
      )
    })
    expect(screen.queryByText(/Hugging Face/)).toBeNull()
  })

  it("enqueues blueprint only after Comfy is ready", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [readyComfy()] as never[]
    render(<FirstRunOverlay />)
    await waitFor(() => {
      expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
        "krea2-turbo",
        { notify: false }
      )
    })
    expect(store.handleInstallComfy).not.toHaveBeenCalled()
  })

  it("finishes when Comfy and blueprint become installed", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [readyComfy()] as never[]
    const { rerender } = render(<FirstRunOverlay />)
    await waitFor(() => {
      expect(store.requestBlueprintInstall).toHaveBeenCalled()
    })
    store.blueprints = [
      {
        ...store.blueprints[0]!,
        modelsReady: 1,
      },
    ] as never[]
    rerender(<FirstRunOverlay />)
    await waitFor(() => {
      expect(store.selectBlueprint).toHaveBeenCalledWith("krea2-turbo")
    })
    expect(store.markFirstRunComplete).toHaveBeenCalledTimes(1)
  })

  it("exits once first-run is no longer needed", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
        }),
      })
      const { rerender } = render(<FirstRunOverlay />)
      expect(await screen.findByText("Installing")).toBeInTheDocument()

      store.runtimes = [readyComfy()] as never[]
      store.blueprints = [
        {
          ...store.blueprints[0],
          modelsReady: 1,
        },
      ] as never[]
      rerender(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.markFirstRunComplete).toHaveBeenCalled()
      })
      // The store flag flipped; re-render like a real subscription would.
      rerender(<FirstRunOverlay />)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500)
      })
      await waitFor(() => {
        expect(
          screen.queryByRole("dialog", { name: "Set up Open Gen Studio" })
        ).toBeNull()
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it("stays up until the runtime job ends, even with a Blueprint already installed", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    try {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
        }),
      })
      store.blueprints = [{ ...store.blueprints[0], modelsReady: 1 }] as never[]
      // First install: placeholder row, no path yet.
      store.runtimes = [
        { ...readyComfy(), installPath: "", installState: "installing" },
      ] as never[]
      const { rerender } = render(<FirstRunOverlay />)
      expect(await screen.findByText("Installing")).toBeInTheDocument()

      // Configure wrote the path; extensions are still installing.
      store.runtimes = [
        { ...readyComfy(), installState: "installing" },
      ] as never[]
      rerender(<FirstRunOverlay />)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500)
      })
      expect(
        screen.getByRole("dialog", { name: "Set up Open Gen Studio" })
      ).toBeInTheDocument()

      // Job finished: first-run completes and saves the flag.
      store.runtimes = [readyComfy()] as never[]
      rerender(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.markFirstRunComplete).toHaveBeenCalled()
      })
      rerender(<FirstRunOverlay />)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(500)
      })
      await waitFor(() => {
        expect(
          screen.queryByRole("dialog", { name: "Set up Open Gen Studio" })
        ).toBeNull()
      })
    } finally {
      vi.useRealTimers()
    }
  })

  it("does not come back for a failed start", () => {
    store.firstRunComplete = true
    store.blueprints = [{ ...store.blueprints[0], modelsReady: 1 }] as never[]
    store.runtimes = [
      {
        ...readyComfy(),
        lastStartError: "ComfyUI did not become healthy on port 8188 in time.",
      },
    ] as never[]
    render(<FirstRunOverlay />)
    expect(
      screen.queryByRole("dialog", { name: "Set up Open Gen Studio" })
    ).toBeNull()
    expect(store.handleInstallComfy).not.toHaveBeenCalled()
  })

  it("shows retry for Comfy install errors", async () => {
    const user = userEvent.setup()
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [
      {
        ...readyComfy(),
        installState: "failed",
        error: "boom",
      },
    ] as never[]
    render(<FirstRunOverlay />)
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Retry" }))
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
  })

  it("records Comfy retry failures from host calls", async () => {
    const user = userEvent.setup()
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [
      {
        ...readyComfy(),
        installState: "failed",
        error: "boom",
      },
    ] as never[]
    store.handleInstallComfy.mockRejectedValueOnce(new Error("retry-fail"))
    render(<FirstRunOverlay />)
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Retry" }))
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
    expect(await screen.findByTestId("install-progress")).toHaveTextContent(
      "retry-fail"
    )
  })

  it("shows retry when Comfy extract failed after app restart", async () => {
    const user = userEvent.setup()
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimeBusy = true
    store.downloadSnapshot = {
      active: null,
      paused: [],
      queued: [],
      history: [
        {
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
          status: "error",
          error: "extract interrupted",
        },
      ],
    }
    render(<FirstRunOverlay />)
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    expect(screen.getByTestId("install-progress")).toHaveTextContent(
      "extract interrupted"
    )
    await user.click(screen.getByRole("button", { name: "Retry" }))
    await waitFor(() => {
      expect(store.setRuntimeBusy).toHaveBeenCalledWith(false)
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
  })

  it("shows retry for blueprint job errors and allows requeue", async () => {
    const user = userEvent.setup()
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [readyComfy()] as never[]
    store.downloadSnapshot = {
      active: {
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
        status: "error",
        error: "bp failed",
      },
      paused: [],
      queued: [],
      history: [],
    }
    render(<FirstRunOverlay />)
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Retry" }))
    await waitFor(() => {
      expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
        "krea2-turbo",
        {
          notify: false,
        }
      )
    })
  })

  it("records blueprint retry failures from host calls", async () => {
    const user = userEvent.setup()
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [readyComfy()] as never[]
    store.downloadSnapshot = {
      active: {
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
        status: "error",
        error: "bp failed",
      },
      paused: [],
      queued: [],
      history: [],
    }
    store.requestBlueprintInstall.mockResolvedValueOnce({
      ok: false,
      error: "bp-retry",
    })
    render(<FirstRunOverlay />)
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    await user.click(screen.getByRole("button", { name: "Retry" }))
    await waitFor(() => {
      expect(store.requestBlueprintInstall).toHaveBeenCalledWith(
        "krea2-turbo",
        {
          notify: false,
        }
      )
    })
    expect(await screen.findByTestId("install-progress")).toHaveTextContent(
      "bp-retry"
    )
  })

  it("errors when Comfy install does not queue a runtime job", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    host.listDownloads.mockResolvedValue({
      active: makeDownloadJob({
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
        status: "queued",
        error: null,
      }),
      paused: [],
      queued: [
        makeDownloadJob({
          kind: "blueprint",
          spec: { kind: "blueprint", id: "other" },
        }),
      ],
      history: [],
    })
    render(<FirstRunOverlay />)
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    expect(screen.getByTestId("install-progress")).toHaveTextContent(
      "did not queue a download job"
    )
  })

  it("accepts a runtime job that is queued rather than active", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    host.listDownloads.mockResolvedValue({
      active: makeDownloadJob({
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
        status: "queued",
        error: null,
      }),
      paused: [],
      queued: [
        makeDownloadJob({
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
        }),
      ],
      history: [],
    })
    render(<FirstRunOverlay />)
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
    expect(screen.queryByRole("button", { name: "Retry" })).toBeNull()
    expect(screen.getByTestId("install-progress")).not.toHaveTextContent(
      "did not queue a download job"
    )
  })

  it("records install failures from host calls", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.handleInstallComfy.mockRejectedValue(new Error("install-fail"))
    render(<FirstRunOverlay />)
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    expect(screen.getByTestId("install-progress")).toHaveTextContent(
      "install-fail"
    )
  })

  it("records blueprint enqueue failures", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [readyComfy()] as never[]
    store.requestBlueprintInstall.mockResolvedValue({
      ok: false,
      error: "bp-fail",
    })
    render(<FirstRunOverlay />)
    await waitFor(() => {
      expect(store.requestBlueprintInstall).toHaveBeenCalled()
    })
    expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
    expect(screen.getByTestId("install-progress")).toHaveTextContent("bp-fail")
  })

  it("treats an already-queued blueprint job as started", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimes = [readyComfy()] as never[]
    store.downloadSnapshot = {
      active: {
        kind: "blueprint",
        spec: { kind: "blueprint", id: "krea2-turbo" },
        status: "running",
        error: null,
      },
      paused: [],
      queued: [],
      history: [],
    }
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    expect(store.requestBlueprintInstall).not.toHaveBeenCalled()
  })

  it("waits while a runtime job is already pending", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimeBusy = true
    store.downloadSnapshot = {
      active: {
        kind: "runtime",
        spec: { kind: "runtime", engine: "comfyui" },
        status: "running",
        error: null,
      },
      paused: [],
      queued: [],
      history: [],
    }
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    expect(store.handleInstallComfy).not.toHaveBeenCalled()
  })

  it("keeps installing while extensions run after configure wrote the path", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    // Configure wrote the install path; the row stays "installing" until the job ends.
    store.runtimes = [
      { ...readyComfy(), installState: "installing" },
    ] as never[]
    store.downloadSnapshot = {
      active: {
        kind: "runtime",
        spec: { kind: "runtime", engine: "comfyui" },
        status: "running",
        error: null,
      },
      paused: [],
      queued: [],
      history: [],
    }
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    expect(screen.queryByText("Finishing setup")).toBeNull()
    expect(store.requestBlueprintInstall).not.toHaveBeenCalled()
  })

  it("treats a queued runtime job as pending", async () => {
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.downloadSnapshot = {
      active: null,
      paused: [],
      queued: [
        makeDownloadJob({
          kind: "runtime",
          spec: { kind: "runtime", engine: "comfyui" },
        }),
      ],
      history: [],
    }
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    expect(store.handleInstallComfy).not.toHaveBeenCalled()
  })

  it("does not treat runtimeBusy alone as an in-flight install", async () => {
    // A busy flag without a download job used to leave first-run stuck on
    // "Starting ComfyUI install…" forever — kick install again instead.
    host.listSettings.mockResolvedValue({
      ui_first_run_v1: JSON.stringify({
        step: "install",
        blueprintId: "krea2-turbo",
      }),
    })
    store.runtimeBusy = true
    render(<FirstRunOverlay />)
    expect(await screen.findByText("Installing")).toBeInTheDocument()
    await waitFor(() => {
      expect(store.handleInstallComfy).toHaveBeenCalled()
    })
  })

  it("handles listSettings failure during bootstrap", async () => {
    host.listSettings.mockRejectedValueOnce(new Error("settings"))
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
  })

  it("handles getDataDirInfo failure during bootstrap", async () => {
    host.getDataDirInfo.mockRejectedValueOnce(new Error("data dir"))
    render(<FirstRunOverlay />)
    expect(
      await screen.findByText("Pick your first Blueprint")
    ).toBeInTheDocument()
  })

  it("cancels bootstrap when unmounted mid-load", async () => {
    let resolveSettings: (v: Record<string, string>) => void = () => {}
    host.listSettings.mockImplementation(
      () =>
        new Promise((resolve) => {
          resolveSettings = resolve
        })
    )
    const { unmount } = render(<FirstRunOverlay />)
    unmount()
    await act(async () => {
      resolveSettings({})
    })
    expect(store.setGpuVendorDialogOpen).not.toHaveBeenCalled()
  })
  describe("first-run gate", () => {
    it("stays away once first-run is done, even with no Blueprint or ComfyUI installed", async () => {
      // Uninstalling the last Official Blueprint later must not re-gate the studio.
      store.firstRunComplete = true
      store.runtimes = []
      render(<FirstRunOverlay />)
      await act(async () => {})
      expect(
        screen.queryByRole("dialog", { name: "Set up Open Gen Studio" })
      ).toBeNull()
      // Nothing to resume: the wizard doesn't even load its saved progress.
      expect(host.listSettings).not.toHaveBeenCalled()
    })

    it("waits for the saved flag before showing anything", async () => {
      store.firstRunComplete = null
      render(<FirstRunOverlay />)
      await act(async () => {})
      expect(
        screen.queryByRole("dialog", { name: "Set up Open Gen Studio" })
      ).toBeNull()
    })

    it("starts fresh from saved progress if shown again after closing", async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      try {
        host.listSettings.mockResolvedValue({
          ui_first_run_v1: JSON.stringify({
            step: "install",
            blueprintId: "krea2-turbo",
          }),
        })
        store.runtimes = [readyComfy()] as never[]
        const { rerender } = render(<FirstRunOverlay />)
        await waitFor(() => {
          expect(store.requestBlueprintInstall).toHaveBeenCalledTimes(1)
        })

        // Finish, close, and save the flag.
        const notInstalled = store.blueprints
        store.blueprints = [
          { ...store.blueprints[0], modelsReady: 1 },
        ] as never[]
        rerender(<FirstRunOverlay />)
        await waitFor(() => {
          expect(store.markFirstRunComplete).toHaveBeenCalled()
        })
        rerender(<FirstRunOverlay />)
        await act(async () => {
          await vi.advanceTimersByTimeAsync(500)
        })
        expect(
          screen.queryByRole("dialog", { name: "Set up Open Gen Studio" })
        ).toBeNull()

        // Shown again in the same session (e.g. the gate reopens): it must not sit
        // on a stale "already started" install with no buttons.
        store.firstRunComplete = false
        store.blueprints = notInstalled
        rerender(<FirstRunOverlay />)
        await waitFor(() => {
          expect(host.listSettings).toHaveBeenCalledTimes(2)
        })
        await waitFor(() => {
          expect(store.requestBlueprintInstall).toHaveBeenCalledTimes(2)
        })
        expect(await screen.findByText("Installing")).toBeInTheDocument()
      } finally {
        vi.useRealTimers()
      }
    })
  })

  describe("storage step", () => {
    const customInfo = {
      path: "D:/Open Gen Studio",
      isCustom: true,
      locatorPath: "C:/Users/test/AppData/Roaming/Open Gen Studio",
      defaultPath: "C:/Users/test/Open Gen Studio",
      storageChosen: true,
    }

    it("going Back keeps a custom library where it is", async () => {
      const user = userEvent.setup()
      host.getDataDirInfo.mockResolvedValue(customInfo)
      render(<FirstRunOverlay />)
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      await waitForEnabled("Back")
      await user.click(screen.getByRole("button", { name: "Back" }))
      expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
      // Starts on the current custom folder, not "Default".
      expect(
        screen.getByRole("button", { name: /Custom location/i })
      ).toHaveTextContent("D:/Open Gen Studio")
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      expect(host.setDataDir).not.toHaveBeenCalled()
      expect(host.relaunchApp).not.toHaveBeenCalled()
    })

    it("going Back keeps a default library where it is", async () => {
      const user = userEvent.setup()
      host.getDataDirInfo.mockResolvedValue({
        ...customInfo,
        path: "C:/Users/test/Open Gen Studio",
        isCustom: false,
      })
      render(<FirstRunOverlay />)
      await waitForEnabled("Back")
      await user.click(screen.getByRole("button", { name: "Back" }))
      expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      expect(host.setDataDir).not.toHaveBeenCalled()
    })

    it("shows the chosen drive's free and total space, and warns under 50GB", async () => {
      const user = userEvent.setup()
      host.getDataDirInfo.mockResolvedValue({
        ...customInfo,
        path: "C:/Users/test/Open Gen Studio",
        isCustom: false,
      })
      host.getDriveSpace.mockResolvedValue({
        freeBytes: 20 * 1024 ** 3,
        totalBytes: 256 * 1024 ** 3,
      })
      render(<FirstRunOverlay />)
      await waitForEnabled("Back")
      await user.click(screen.getByRole("button", { name: "Back" }))
      expect(
        await screen.findByText(/20\.00 GB free of 256\.00 GB on this drive/)
      ).toHaveTextContent("under the 50GB minimum")
      expect(host.getDriveSpace).toHaveBeenCalledWith(
        "C:/Users/test/Open Gen Studio"
      )

      // Plenty of room: the numbers, no warning.
      host.getDriveSpace.mockResolvedValue({
        freeBytes: 400 * 1024 ** 3,
        totalBytes: 1000 * 1024 ** 3,
      })
      host.pickDataDir.mockResolvedValueOnce("E:/Models")
      await user.click(screen.getByRole("button", { name: /Custom location/i }))
      const roomy = await screen.findByText(
        /400\.00 GB free of 1000\.00 GB on this drive/
      )
      expect(roomy).not.toHaveTextContent("minimum")
      expect(host.getDriveSpace).toHaveBeenLastCalledWith("E:/Models")
    })

    it("shows the move overlay when moving a custom library back to Default", async () => {
      const user = userEvent.setup()
      const { getDataDirMoveActive, endDataDirMove } =
        await import("@/lib/data-dir-move")
      endDataDirMove()
      host.getDataDirInfo.mockResolvedValue(customInfo)
      host.setDataDir.mockImplementationOnce(async () => {
        // The blocking move overlay is up while the backend moves the library.
        expect(getDataDirMoveActive()).toBe(true)
        return {
          path: "C:/Users/test/Open Gen Studio",
          needsRestart: true,
          migrated: true,
        }
      })
      render(<FirstRunOverlay />)
      await waitForEnabled("Back")
      await user.click(screen.getByRole("button", { name: "Back" }))
      expect(await screen.findByText("Choose data folder")).toBeInTheDocument()
      await user.click(
        screen.getByRole("button", { name: /Default location/i })
      )
      await waitForEnabled("Continue")
      await user.click(screen.getByRole("button", { name: "Continue" }))
      await waitFor(() => {
        expect(host.setDataDir).toHaveBeenCalledWith(null)
        expect(host.relaunchApp).toHaveBeenCalled()
      })
      endDataDirMove()
    })
  })

  describe("Catalog load failure", () => {
    it("shows the error with Retry instead of an empty grid", async () => {
      const user = userEvent.setup()
      const loaded = store.blueprints
      store.blueprints = []
      store.blueprintsError = "catalog unreadable"
      store.reloadBlueprints.mockImplementationOnce(async () => {
        store.blueprints = loaded
        store.blueprintsError = null
        return true
      })
      render(<FirstRunOverlay />)
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      expect(screen.getByRole("alert")).toHaveTextContent(
        "Could not load Blueprints"
      )
      expect(screen.getByRole("alert")).toHaveTextContent("catalog unreadable")
      expect(screen.getByRole("button", { name: "Continue" })).toBeDisabled()

      await user.click(screen.getByRole("button", { name: "Retry" }))
      expect(store.reloadBlueprints).toHaveBeenCalled()
      // Reloaded: the grid is back and the top pick is selected again.
      expect(await screen.findByText("Krea 2 Turbo")).toBeInTheDocument()
      expect(screen.queryByRole("alert")).toBeNull()
      await waitForEnabled("Continue")
    })

    it("stays on the step the user went Back to while Retry was loading", async () => {
      const user = userEvent.setup()
      const loaded = store.blueprints
      store.blueprints = []
      store.blueprintsError = "catalog unreadable"
      let finishReload: (ok: boolean) => void = () => {}
      store.reloadBlueprints.mockImplementationOnce(
        () =>
          new Promise<boolean>((resolve) => {
            finishReload = (ok) => {
              store.blueprints = loaded
              store.blueprintsError = null
              resolve(ok)
            }
          })
      )
      render(<FirstRunOverlay />)
      await waitForEnabled("Retry")
      await user.click(screen.getByRole("button", { name: "Retry" }))
      await waitForEnabled("Back")
      await user.click(screen.getByRole("button", { name: "Back" }))
      expect(await screen.findByText("Choose data folder")).toBeInTheDocument()

      await act(async () => finishReload(true))
      // Let any step fade run out.
      await act(() => new Promise((resolve) => setTimeout(resolve, 300)))
      // The late reload only updates the pick; it doesn't pull the wizard back.
      expect(screen.getByText("Choose data folder")).toBeInTheDocument()
      expect(screen.queryByText("Pick your first Blueprint")).toBeNull()
    })

    it("keeps the error up when Retry fails again", async () => {
      const user = userEvent.setup()
      store.blueprints = []
      store.blueprintsError = "catalog unreadable"
      store.reloadBlueprints.mockResolvedValueOnce(false)
      render(<FirstRunOverlay />)
      await waitForEnabled("Retry")
      await user.click(screen.getByRole("button", { name: "Retry" }))
      await waitForEnabled("Retry")
      expect(screen.getByRole("alert")).toHaveTextContent("catalog unreadable")
    })

    it("sends a saved install step back to Blueprint when the Catalog is empty", async () => {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
        }),
      })
      store.blueprints = []
      store.blueprintsError = "catalog unreadable"
      render(<FirstRunOverlay />)
      expect(
        await screen.findByText("Pick your first Blueprint")
      ).toBeInTheDocument()
      expect(screen.getByRole("button", { name: "Retry" })).toBeEnabled()
    })
  })

  describe("Blueprint install errors", () => {
    function resumeInstall() {
      host.listSettings.mockResolvedValue({
        ui_first_run_v1: JSON.stringify({
          step: "install",
          blueprintId: "krea2-turbo",
        }),
      })
      store.runtimes = [readyComfy()] as never[]
    }

    it("shows a failed job from history with Retry", async () => {
      resumeInstall()
      // The backend moves a failed job out of the active slot into history.
      store.downloadSnapshot = {
        active: null,
        paused: [],
        queued: [],
        history: [
          {
            kind: "blueprint",
            spec: { kind: "blueprint", id: "krea2-turbo" },
            status: "error",
            error: "checksum mismatch",
          },
        ],
      }
      render(<FirstRunOverlay />)
      expect(await screen.findByRole("button", { name: "Retry" })).toBeTruthy()
      expect(screen.getByTestId("install-progress")).toHaveTextContent(
        "checksum mismatch"
      )
      // It waits for Retry instead of silently re-queuing.
      expect(store.requestBlueprintInstall).not.toHaveBeenCalled()
    })

    it("ignores an older failure when the newest job for it succeeded", async () => {
      resumeInstall()
      store.downloadSnapshot = {
        active: null,
        paused: [],
        queued: [],
        history: [
          {
            kind: "runtime",
            spec: { kind: "runtime", engine: "comfyui" },
            status: "done",
            error: null,
          },
          {
            kind: "runtime",
            spec: { kind: "runtime", engine: "comfyui" },
            status: "error",
            error: "old extract failure",
          },
        ],
      }
      render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.requestBlueprintInstall).toHaveBeenCalled()
      })
      expect(screen.queryByRole("button", { name: "Retry" })).toBeNull()
      expect(screen.getByTestId("install-progress")).not.toHaveTextContent(
        "old extract failure"
      )
    })

    it("fails with Retry when no download job appears in time", async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      try {
        resumeInstall()
        host.listDownloads.mockResolvedValue({
          active: null,
          paused: [],
          queued: [],
          history: [],
        })
        render(<FirstRunOverlay />)
        await waitFor(() => {
          expect(store.requestBlueprintInstall).toHaveBeenCalledTimes(1)
        })
        expect(screen.queryByRole("button", { name: "Retry" })).toBeNull()
        await act(async () => {
          await vi.advanceTimersByTimeAsync(20_000)
        })
        expect(
          await screen.findByRole("button", { name: "Retry" })
        ).toBeTruthy()
        expect(screen.getByTestId("install-progress")).toHaveTextContent(
          "didn't start"
        )
      } finally {
        vi.useRealTimers()
      }
    })

    it("keeps waiting when the job exists but its event was missed", async () => {
      vi.useFakeTimers({ shouldAdvanceTime: true })
      try {
        resumeInstall()
        host.listDownloads.mockResolvedValue({
          active: {
            id: "bp-job",
            kind: "blueprint",
            spec: { kind: "blueprint", id: "krea2-turbo" },
            status: "running",
            error: null,
          },
          paused: [],
          queued: [],
          history: [],
        } as never)
        render(<FirstRunOverlay />)
        await waitFor(() => {
          expect(store.requestBlueprintInstall).toHaveBeenCalledTimes(1)
        })
        await act(async () => {
          await vi.advanceTimersByTimeAsync(20_000)
        })
        await waitFor(() => {
          expect(host.listDownloads).toHaveBeenCalled()
        })
        expect(screen.queryByRole("button", { name: "Retry" })).toBeNull()
      } finally {
        vi.useRealTimers()
      }
    })

    it("reloads the Catalog when the Blueprint is already on disk", async () => {
      resumeInstall()
      store.requestBlueprintInstall.mockResolvedValueOnce({
        ok: true,
        status: "ready",
        jobId: null,
      })
      render(<FirstRunOverlay />)
      await waitFor(() => {
        expect(store.reloadBlueprints).toHaveBeenCalled()
      })
    })
  })
})
