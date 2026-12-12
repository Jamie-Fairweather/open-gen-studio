/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { cleanup, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const {
  state,
  setSetting,
  notifySuccess,
  selectActiveDetail,
  loraQueue,
  gpuDialog,
} = vi.hoisted(() => {
  const state: Record<string, unknown> = {}
  return {
    state,
    /** The props the GPU vendor dialog got on its last render. */
    gpuDialog: {
      props: null as null | {
        onConfirm: (v: string) => Promise<void>
        onOpenChange: (o: boolean) => void
        open: boolean
      },
    },
    setSetting: vi.fn(async () => {}),
    notifySuccess: vi.fn(),
    selectActiveDetail: {
      current: { arch: "z-image" } as { arch: string } | null,
    },
    loraQueue: { installing: null as string | null, queued: [] as string[] },
  }
})

vi.mock("@/lib/host", () => ({
  setSetting: (...a: Parameters<typeof setSetting>) => setSetting(...a),
}))
vi.mock("@/lib/notify", () => ({
  notifySuccess: (...a: Parameters<typeof notifySuccess>) =>
    notifySuccess(...a),
}))
vi.mock("@/lib/arch", () => ({
  isRecipeArch: (a: string) => a === "z-image",
}))
vi.mock("./store", () => ({
  useStudioStore: Object.assign(
    (sel: (s: Record<string, unknown>) => unknown) => sel(state),
    { getState: () => state }
  ),
  useStudioSelector: (sel: (s: Record<string, unknown>) => unknown) =>
    sel(state),
}))
vi.mock("./selectors", () => ({
  selectActiveArch: () => "z-image",
  selectActiveDetail: () => selectActiveDetail.current,
  selectActiveLoraStack: () => [{ id: "lora1", strength: 0.8 }],
  selectActiveSelectedId: () => "bp1",
  selectInstallingId: () => null,
  selectInstallQueue: () => [],
  selectLoraInstallingKey: () => loraQueue.installing,
  selectLoraQueuedKeys: () => loraQueue.queued,
  selectTabBlueprints: () => [{ id: "bp1", name: "BP" }],
  selectUpscaleBusyIds: () => ["u9"],
}))
vi.mock("./slices/helpers", () => ({
  SETTING_GPU_VENDOR: "gpu_vendor",
}))
vi.mock("@/components/jobs/job-queue-expand-dialog", () => ({
  JobQueueExpandDialog: () => <div>job-expand</div>,
}))
vi.mock("@/components/studio/studio-upscale-dialog", () => ({
  StudioUpscaleDialog: () => <div>upscale-dialog</div>,
}))
// Its own test covers it (studio-mask-editor-dialog.test.tsx).
vi.mock("@/components/studio/studio-mask-editor-dialog", () => ({
  StudioMaskEditorDialog: () => null,
}))
// And studio-layout-editor-dialog.test.tsx covers this one.
vi.mock("@/components/studio/studio-layout-editor-dialog", () => ({
  StudioLayoutEditorDialog: () => null,
}))
vi.mock("@/components/catalog", () => ({
  BlueprintPickerDialog: (p: {
    onInstall: (id: string) => void
    onUninstall: (id: string) => void
  }) => (
    <div>
      <button type="button" onClick={() => p.onInstall("bp1")}>
        bp-install
      </button>
      <button type="button" onClick={() => p.onUninstall("bp1")}>
        bp-uninstall
      </button>
    </div>
  ),
  LoraPickerDialog: (p: {
    onSelect: (id: string) => void
    onInstall: (id: string, arch: string) => void
    onUninstall: (id: string, arch: string) => void
  }) => (
    <div>
      <button type="button" onClick={() => p.onSelect("missing")}>
        lora-miss
      </button>
      <button type="button" onClick={() => p.onSelect("lora1")}>
        lora-sel
      </button>
      <button type="button" onClick={() => p.onSelect("lora-no-default")}>
        lora-no-default
      </button>
      <button type="button" onClick={() => p.onInstall("lora1", "z-image")}>
        lora-inst
      </button>
      <button type="button" onClick={() => p.onInstall("lora1", "bad")}>
        lora-bad
      </button>
      <button type="button" onClick={() => p.onUninstall("lora1", "z-image")}>
        lora-uninst
      </button>
      <button type="button" onClick={() => p.onUninstall("lora1", "bad")}>
        lora-uninst-bad
      </button>
    </div>
  ),
  ModelsLibraryDialog: (p: {
    onInstallLora: (id: string, arch: string) => void
    onInstallUpscaler: (id: string) => void
    loraBusyKeys: string[]
    upscaleBusyIds: string[]
  }) => (
    <div>
      <span data-testid="lib-lora-busy">{p.loraBusyKeys.join(",")}</span>
      <span data-testid="lib-up-busy">{p.upscaleBusyIds.join(",")}</span>
      <button type="button" onClick={() => p.onInstallLora("l", "z-image")}>
        mod-lora
      </button>
      <button type="button" onClick={() => p.onInstallLora("l", "bad")}>
        mod-lora-bad
      </button>
      <button type="button" onClick={() => p.onInstallUpscaler("u1")}>
        mod-up
      </button>
    </div>
  ),
}))
vi.mock("@/components/dialogs", () => ({
  GatedModelDialog: (p: {
    onOpenChange: (o: boolean) => void
    blueprintName?: string | null
  }) => (
    <div>
      <span>{p.blueprintName ?? "no-name"}</span>
      <button type="button" onClick={() => p.onOpenChange(false)}>
        gated-close
      </button>
    </div>
  ),
  HfTokenDialog: (p: {
    onOpenChange: (o: boolean) => void
    blueprintName?: string | null
  }) => (
    <div>
      <span>{p.blueprintName ?? "no-name"}</span>
      <button type="button" onClick={() => p.onOpenChange(false)}>
        hf-close
      </button>
      <button type="button" onClick={() => p.onOpenChange(true)}>
        hf-open
      </button>
    </div>
  ),
  CivitaiTokenDialog: (p: {
    onOpenChange: (o: boolean) => void
    blueprintName?: string | null
  }) => (
    <div>
      <span>{p.blueprintName ?? "no-name"}</span>
      <button type="button" onClick={() => p.onOpenChange(false)}>
        civ-close
      </button>
      <button type="button" onClick={() => p.onOpenChange(true)}>
        civ-open
      </button>
    </div>
  ),
  GpuVendorDialog: (p: NonNullable<typeof gpuDialog.props>) => {
    gpuDialog.props = p
    return (
      <button
        type="button"
        onClick={() => {
          // The real dialog shows a failed save in place.
          p.onConfirm("nvidia").catch(() => {})
        }}
      >
        gpu-ok
      </button>
    )
  },
  vendorOptionsFromAdapters: () => [{ value: "nvidia", label: "NVIDIA" }],
}))

import { StudioDialogs } from "./studio-dialogs"

function resetState(extra: Record<string, unknown> = {}) {
  const bag = { stack: [] as { id: string; strength: number }[] }
  Object.assign(state, {
    pickerOpen: true,
    loraPickerOpen: true,
    modelsOpen: true,
    loraPacks: [
      { id: "lora1", name: "L", defaultStrength: 0.8 },
      { id: "lora-no-default", name: "ND" },
    ],
    loraStack: bag.stack,
    setLoraStack: (fn: unknown) => {
      bag.stack =
        typeof fn === "function"
          ? (fn as (p: typeof bag.stack) => typeof bag.stack)(bag.stack)
          : (fn as typeof bag.stack)
      state.loraStack = bag.stack
    },
    beginLoraInstall: vi.fn(async () => {}),
    beginLoraUninstall: vi.fn(async () => {}),
    beginUpscaleInstall: vi.fn(async () => {}),
    handleInstallBlueprint: vi.fn(async () => {}),
    handleUninstallBlueprint: vi.fn(async () => {}),
    selectBlueprint: vi.fn(),
    gatedModelDialogOpen: true,
    hfTokenDialogOpen: false,
    civitaiTokenDialogOpen: false,
    pendingInstall: { kind: "blueprint", id: "bp1" },
    blueprints: [
      {
        id: "bp1",
        name: "BP",
        source: "official",
        modelCount: 1,
        modelsReady: 1,
      },
    ],
    dismissInstallGate: vi.fn(),
    handleGatedModelDialogConfirm: vi.fn(),
    handleHfTokenDialogConfirm: vi.fn(),
    handleCivitaiTokenDialogConfirm: vi.fn(),
    gpu: { adapters: [{ vendor: "nvidia" }] },
    runtimes: [
      {
        engine: "comfyui",
        status: "ready",
        installPath: "C:/comfy",
      },
    ],
    gpuVendorDialogOpen: true,
    setGpuVendorDialogOpen: vi.fn(),
    handleInstallComfy: vi.fn(async () => {}),
    setPickerOpen: vi.fn(),
    setLoraPickerOpen: vi.fn(),
    setModelsOpen: vi.fn(),
    sizesProbing: false,
    gatedModelRepos: [],
    ...extra,
  })
}

describe("StudioDialogs", () => {
  beforeEach(() => {
    cleanup()
    vi.clearAllMocks()
    selectActiveDetail.current = { arch: "z-image" }
    loraQueue.installing = null
    loraQueue.queued = []
    resetState()
  })

  it("invokes dialog callbacks", async () => {
    render(<StudioDialogs />)
    await userEvent.click(screen.getByText("bp-install"))
    expect(state.handleInstallBlueprint).toHaveBeenCalled()
    await userEvent.click(screen.getByText("bp-uninstall"))
    expect(state.handleUninstallBlueprint).toHaveBeenCalledWith("bp1")

    await userEvent.click(screen.getByText("lora-miss"))
    await userEvent.click(screen.getByText("lora-sel"))
    expect(
      (state.loraStack as { id: string }[]).some((e) => e.id === "lora1")
    ).toBe(true)
    await userEvent.click(screen.getByText("lora-sel"))
    await userEvent.click(screen.getByText("lora-no-default"))
    expect(
      (state.loraStack as { id: string; strength: number }[]).find(
        (e) => e.id === "lora-no-default"
      )?.strength
    ).toBe(1)
    await userEvent.click(screen.getByText("lora-inst"))
    await userEvent.click(screen.getByText("lora-bad"))
    await userEvent.click(screen.getByText("lora-uninst"))
    expect(state.beginLoraUninstall).toHaveBeenCalledWith("lora1", "z-image")
    await userEvent.click(screen.getByText("lora-uninst-bad"))
    await userEvent.click(screen.getByText("mod-lora"))
    await userEvent.click(screen.getByText("mod-lora-bad"))
    await userEvent.click(screen.getByText("mod-up"))
    expect(state.beginUpscaleInstall).toHaveBeenCalledWith("u1")

    await userEvent.click(screen.getByText("gpu-ok"))
    expect(setSetting).toHaveBeenCalled()
    expect(notifySuccess).toHaveBeenCalled()
  })

  it("the GPU dialog can be closed, and a failed save stays in it", async () => {
    render(<StudioDialogs />)
    const p = gpuDialog.props!
    expect("dismissible" in p).toBe(false)
    p.onOpenChange(false)
    expect(state.setGpuVendorDialogOpen).toHaveBeenCalledWith(false)

    vi.mocked(state.setGpuVendorDialogOpen as () => void).mockClear()
    setSetting.mockRejectedValueOnce(new Error("database is locked"))
    // The rejection goes back to the dialog, which shows it and stays open.
    await expect(p.onConfirm("amd")).rejects.toThrow("database is locked")
    expect(state.setGpuVendorDialogOpen).not.toHaveBeenCalled()
    expect(state.handleInstallComfy).not.toHaveBeenCalled()
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it("a failed install after the GPU pick is left to its own toast", async () => {
    const unhandled = vi.fn()
    process.on("unhandledRejection", unhandled)
    try {
      // A plain function: a vi.fn() watches its own promise, so it never goes unhandled.
      let installs = 0
      resetState({
        handleInstallComfy: async () => {
          installs += 1
          throw new Error("Not enough space")
        },
      })
      render(<StudioDialogs />)
      await gpuDialog.props!.onConfirm("nvidia")
      expect(installs).toBe(1)
      await new Promise((resolve) => setTimeout(resolve, 0))
      expect(unhandled).not.toHaveBeenCalled()
    } finally {
      process.off("unhandledRejection", unhandled)
    }
  })

  it("every gate dialog's cancel drops the waiting install", async () => {
    resetState({
      gatedModelDialogOpen: true,
      hfTokenDialogOpen: true,
      civitaiTokenDialogOpen: true,
    })
    render(<StudioDialogs />)
    for (const name of ["gated-close", "hf-close", "civ-close"]) {
      vi.mocked(state.dismissInstallGate as () => void).mockClear()
      await userEvent.click(screen.getByText(name))
      expect(state.dismissInstallGate).toHaveBeenCalledTimes(1)
    }
    // Opening is the store's job; an open event changes nothing.
    vi.mocked(state.dismissInstallGate as () => void).mockClear()
    await userEvent.click(screen.getByText("hf-open"))
    await userEvent.click(screen.getByText("civ-open"))
    expect(state.dismissInstallGate).not.toHaveBeenCalled()
  })

  it("names the Blueprint or LoRA that is waiting", () => {
    const r1 = render(<StudioDialogs />)
    expect(r1.getAllByText("BP").length).toBe(3)
    r1.unmount()

    resetState({
      hfTokenDialogOpen: false,
      gatedModelDialogOpen: false,
      civitaiTokenDialogOpen: true,
      pendingInstall: { kind: "lora", id: "lora1", arch: "z-image" },
    })
    const r2 = render(<StudioDialogs />)
    expect(r2.getAllByText("L").length).toBe(3)
    r2.unmount()

    resetState({
      pendingInstall: { kind: "blueprint", id: "missing-bp" },
    })
    const r3 = render(<StudioDialogs />)
    expect(r3.getAllByText("no-name").length).toBe(3)
    r3.unmount()

    resetState({
      pendingInstall: { kind: "lora", id: "missing-lora", arch: "z-image" },
    })
    const r4 = render(<StudioDialogs />)
    expect(r4.getAllByText("no-name").length).toBe(3)
    r4.unmount()

    resetState({
      pendingInstall: null,
      gatedModelDialogOpen: false,
      gpu: null,
      gpuVendorDialogOpen: false,
    })
    selectActiveDetail.current = null
    const r5 = render(<StudioDialogs />)
    expect(r5.getAllByText("no-name").length).toBe(3)
  })

  it("gives the Models library busy state from the download queue", () => {
    loraQueue.installing = "a:flux"
    loraQueue.queued = ["b:flux"]
    const r1 = render(<StudioDialogs />)
    expect(r1.getByTestId("lib-lora-busy").textContent).toBe("a:flux,b:flux")
    expect(r1.getByTestId("lib-up-busy").textContent).toBe("u9")
    r1.unmount()

    loraQueue.installing = null
    const r2 = render(<StudioDialogs />)
    expect(r2.getByTestId("lib-lora-busy").textContent).toBe("b:flux")
  })
})
