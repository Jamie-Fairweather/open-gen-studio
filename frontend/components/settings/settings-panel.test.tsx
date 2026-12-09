/** @vitest-environment jsdom */
import { render, screen, waitFor, within } from "@testing-library/react"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import userEvent from "@testing-library/user-event"
import { beforeEach, describe, expect, it, vi } from "vitest"
import { expectNoAxeViolations } from "@/test/axe"
import type {
  ComfyLaunchState,
  GpuAdapter,
  GpuInfo,
  LaunchOptions,
  RuntimeInstall,
  RuntimePinsStatus,
} from "@/lib/host"
import {
  SETTING_GPU_VENDOR,
  SETTING_NVIDIA_PORTABLE_OVERRIDE,
} from "@/components/studio/slices/helpers"
import {
  SETTING_EXPORT_PARAMETERS,
  SETTING_NOTIFY_WHEN_DONE,
  SETTING_SMALLER_MODEL_FILES,
} from "@/lib/setting-keys"

const host = vi.hoisted(() => ({
  isTauri: vi.fn(() => false),
  runtimePinsStatus: vi.fn<() => Promise<RuntimePinsStatus>>(async () => ({
    comfy: {
      id: "comfy",
      label: "ComfyUI",
      expected: "v1",
      installed: "v1",
      matches: true,
    },
    nodes: [],
    comfyBuildExpected: null,
    comfyBuildInstalled: null,
  })),
  listSettings: vi.fn<() => Promise<Record<string, string>>>(async () => ({})),
  setSetting: vi.fn(async () => {}),
  openExternalUrl: vi.fn(async () => {}),
  comfyLaunchOptions: vi.fn<() => Promise<ComfyLaunchState>>(async () => ({
    saved: { lowVram: false, cudaDevice: null, disableMetadata: false },
    running: null,
    restartNeeded: false,
  })),
  setComfyLaunchOptions: vi.fn<
    (options: LaunchOptions) => Promise<ComfyLaunchState>
  >(async (saved) => ({ saved, running: null, restartNeeded: false })),
}))

const notify = vi.hoisted(() => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
  notify: vi.fn(),
  notifyInfo: vi.fn(),
  notifyProgress: vi.fn(),
  notifyDismiss: vi.fn(),
}))

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock(host)
})

vi.mock("@/lib/notify", () => notify)

// Chat mode's flag: off unless a test turns it on, or `null` for the real flag as shipped.
const chatFlag = vi.hoisted(() => ({ on: false as boolean | null }))
vi.mock("@/lib/chat/flag", async (importOriginal) => {
  const real = await importOriginal<typeof import("@/lib/chat/flag")>()
  return { ...real, chatEnabled: () => chatFlag.on ?? real.chatEnabled() }
})

import { SettingsPanel } from "./settings-panel"

const nvidia: GpuAdapter = {
  vendor: "nvidia",
  name: "RTX",
  memoryTotal: "24 GB",
  driverVersion: "1",
  computeCap: null,
  cudaVersion: null,
  integrated: false,
  cudaIndex: null,
  unsupportedReason: null,
}
const amd: GpuAdapter = {
  vendor: "amd",
  name: "RX",
  memoryTotal: "16 GB",
  driverVersion: null,
  computeCap: null,
  cudaVersion: null,
  integrated: false,
  cudaIndex: null,
  unsupportedReason: null,
}

const gpuInfo: GpuInfo = {
  available: true,
  name: "RTX",
  memoryTotal: "24 GB",
  driverVersion: "1",
  vendor: "nvidia",
  nvidiaVariant: "modern",
  needsVendorChoice: true,
  unsupportedReason: null,
  error: null,
  adapters: [nvidia, amd],
}

const comfy: RuntimeInstall = {
  id: "comfy",
  engine: "comfyui",
  version: "v1",
  installPath: "/c",
  port: 8188,
  installState: "installed",
  status: "stopped",
  error: null,
  lastStartError: null,
  createdAt: 0,
  updatedAt: 0,
}

function props(overrides: Record<string, unknown> = {}) {
  return {
    onBrowseModels: vi.fn(),
    comfy,
    comfyHealthy: false,
    runtimeMessage: null,
    runtimeBusy: false,
    onInstallComfy: vi.fn(),
    onStartComfy: vi.fn(),
    onStopComfy: vi.fn(),
    onRestartComfy: vi.fn(),
    hasHfToken: false,
    hfToken: "",
    onHfTokenChange: vi.fn(),
    hfTokenDirty: false,
    hfTokenSaving: false,
    onSaveHfToken: vi.fn(),
    onClearHfToken: vi.fn(),
    hasCivitaiToken: false,
    civitaiToken: "",
    onCivitaiTokenChange: vi.fn(),
    civitaiTokenDirty: false,
    civitaiTokenSaving: false,
    onSaveCivitaiToken: vi.fn(),
    onClearCivitaiToken: vi.fn(),
    gpu: gpuInfo,
    onRescanGallery: vi.fn(async () => {}),
    ...overrides,
  }
}

describe("SettingsPanel", () => {
  beforeEach(() => {
    host.isTauri.mockReset().mockReturnValue(false)
    host.runtimePinsStatus.mockReset().mockResolvedValue({
      comfy: {
        id: "comfy",
        label: "ComfyUI",
        expected: "v1",
        installed: "v1",
        matches: true,
      },
      nodes: [],
      comfyBuildExpected: "nvidiaModern",
      comfyBuildInstalled: "nvidiaModern",
    })
    host.listSettings.mockReset().mockResolvedValue({})
    host.setSetting.mockReset().mockResolvedValue(undefined)
    host.comfyLaunchOptions.mockClear()
    host.setComfyLaunchOptions.mockClear()
    notify.notifyError.mockReset()
    notify.notifySuccess.mockReset()
    chatFlag.on = false
  })

  describe("Start in (Chat mode on)", () => {
    beforeEach(() => {
      chatFlag.on = true
      host.isTauri.mockReturnValue(true)
    })

    it("offers Where I left off, Studio and Chat, with Where I left off for an install that saved none", async () => {
      const user = userEvent.setup()
      const { unmount } = render(<SettingsPanel {...props()} />)
      const group = await screen.findByRole("radiogroup", { name: "Start in" })
      const radios = within(group).getAllByRole("radio")
      const last = within(group).getByRole("radio", {
        name: "Where I left off",
      })
      const studio = within(group).getByRole("radio", { name: "Studio" })
      const chat = within(group).getByRole("radio", { name: "Chat" })
      expect(radios).toHaveLength(3)
      await waitFor(() => expect(chat).not.toHaveAttribute("aria-disabled"))
      expect(last).toHaveAttribute("aria-checked", "true")
      expect(studio).toHaveAttribute("aria-checked", "false")

      await user.click(chat)
      expect(host.setSetting).toHaveBeenCalledWith("start_in", "chat")
      await waitFor(() => expect(chat).toHaveAttribute("aria-checked", "true"))
      await user.click(last)
      expect(host.setSetting).toHaveBeenLastCalledWith("start_in", "last")
      await waitFor(() => expect(last).toHaveAttribute("aria-checked", "true"))
      unmount()

      host.listSettings.mockResolvedValue({ start_in: "studio" })
      render(<SettingsPanel {...props()} />)
      const reread = await screen.findByRole("radio", { name: "Studio" })
      await waitFor(() =>
        expect(reread).toHaveAttribute("aria-checked", "true")
      )
    })

    it("ignores the start mode an older build saved during setup", async () => {
      // Setup used to save its pick as a forced start mode; that row means nothing now.
      host.listSettings.mockResolvedValue({ start_mode: "chat" })
      render(<SettingsPanel {...props()} />)
      const last = await screen.findByRole("radio", {
        name: "Where I left off",
      })
      await waitFor(() => expect(last).not.toHaveAttribute("aria-disabled"))
      expect(last).toHaveAttribute("aria-checked", "true")
    })

    it("keeps the old choice when the save fails", async () => {
      const user = userEvent.setup()
      host.setSetting.mockRejectedValueOnce(new Error("disk"))
      render(<SettingsPanel {...props()} />)
      const chat = await screen.findByRole("radio", { name: "Chat" })
      await waitFor(() => expect(chat).not.toHaveAttribute("aria-disabled"))
      await user.click(chat)
      await waitFor(() => expect(notifyHostError).toHaveBeenCalled())
      expect(
        screen.getByRole("radio", { name: "Where I left off" })
      ).toHaveAttribute("aria-checked", "true")
    })

    it("has no axe violations", async () => {
      render(<SettingsPanel {...props()} />)
      await screen.findByRole("radiogroup", { name: "Start in" })
      await expectNoAxeViolations()
    })
  })

  it("offers Start in with the flag as the app ships it", async () => {
    chatFlag.on = null
    host.isTauri.mockReturnValue(true)
    render(<SettingsPanel {...props()} />)
    const group = await screen.findByRole("radiogroup", { name: "Start in" })
    expect(within(group).getAllByRole("radio")).toHaveLength(3)
  })

  it("has no Start in option while Chat is off", async () => {
    host.isTauri.mockReturnValue(true)
    render(<SettingsPanel {...props()} />)
    await waitFor(() => expect(host.listSettings).toHaveBeenCalled())
    expect(
      screen.queryByRole("radiogroup", { name: "Start in" })
    ).not.toBeInTheDocument()
    expect(screen.queryByText("Start in")).not.toBeInTheDocument()
  })

  it("skips host load when not Tauri", async () => {
    render(<SettingsPanel {...props()} />)
    expect(screen.getByText("Settings")).toBeInTheDocument()
    expect(host.runtimePinsStatus).not.toHaveBeenCalled()
  })

  it("has no axe violations", async () => {
    render(<SettingsPanel {...props()} />)
    await expectNoAxeViolations()
  })

  it("loads pins/settings, saves nvidia override, and changes GPU", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({
      [SETTING_GPU_VENDOR]: "nvidia",
      [SETTING_NVIDIA_PORTABLE_OVERRIDE]: "modern",
    })
    const p = props()
    const { rerender, unmount } = render(<SettingsPanel {...p} />)

    await waitFor(() => expect(host.runtimePinsStatus).toHaveBeenCalled())
    await waitFor(() => expect(host.listSettings).toHaveBeenCalled())
    expect(await screen.findByText(/\(your choice\)/)).toBeInTheDocument()

    const openOverride = async () => {
      await user.click(screen.getByRole("combobox"))
    }

    await openOverride()
    await user.click(await screen.findByRole("option", { name: /Auto/i }))
    await waitFor(() =>
      expect(host.setSetting).toHaveBeenCalledWith(
        SETTING_NVIDIA_PORTABLE_OVERRIDE,
        ""
      )
    )
    expect(notify.notifySuccess).toHaveBeenCalledWith(
      "NVIDIA build: Automatic (recommended)",
      undefined
    )

    host.setSetting.mockRejectedValueOnce(new Error("nope"))
    await openOverride()
    await user.click(
      await screen.findByRole("option", { name: /Older cards/i })
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("nope"),
        "Couldn't save the NVIDIA build"
      )
    )

    host.setSetting.mockRejectedValueOnce("bad")
    await openOverride()
    await user.click(
      await screen.findByRole("option", { name: /Newer cards/i })
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("bad"),
        "Couldn't save the NVIDIA build"
      )
    )

    host.setSetting.mockResolvedValue(undefined)
    await openOverride()
    await user.click(
      await screen.findByRole("option", { name: /Older cards/i })
    )
    // Saved, but the installed ComfyUI is the newer-card build: not in use until a reinstall.
    await waitFor(() =>
      expect(notify.notifySuccess).toHaveBeenCalledWith(
        "NVIDIA build: Older cards (CUDA 12.6)",
        "Reinstall ComfyUI to start using it."
      )
    )

    await user.click(screen.getByRole("button", { name: /Change GPU/i }))
    expect(screen.getByText("Choose your GPU")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /AMD/i }))
    await user.click(screen.getByRole("button", { name: "Continue" }))
    await waitFor(() =>
      expect(host.setSetting).toHaveBeenCalledWith(SETTING_GPU_VENDOR, "amd")
    )
    expect(p.onInstallComfy).toHaveBeenCalled()

    host.runtimePinsStatus.mockRejectedValueOnce(new Error("pins"))
    host.listSettings.mockRejectedValueOnce(new Error("settings"))
    rerender(
      <SettingsPanel {...props({ comfy: { ...comfy, status: "running" } })} />
    )
    await waitFor(() => expect(host.runtimePinsStatus).toHaveBeenCalled())

    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({
      [SETTING_GPU_VENDOR]: "weird",
      [SETTING_NVIDIA_PORTABLE_OVERRIDE]: "nope",
    })
    unmount()
    render(<SettingsPanel {...props()} />)
    await waitFor(() => expect(host.listSettings).toHaveBeenCalled())
  })

  it("shows a failed GPU save in the dialog and does not reinstall", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({ [SETTING_GPU_VENDOR]: "nvidia" })
    host.setSetting.mockRejectedValueOnce(new Error("database is locked"))
    const p = props()
    render(<SettingsPanel {...p} />)

    await user.click(await screen.findByRole("button", { name: /Change GPU/i }))
    await user.click(screen.getByRole("button", { name: /AMD/i }))
    await user.click(screen.getByRole("button", { name: "Continue" }))

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "database is locked"
    )
    expect(screen.getByText("Choose your GPU")).toBeInTheDocument()
    expect(p.onInstallComfy).not.toHaveBeenCalled()
    expect(notify.notifySuccess).not.toHaveBeenCalledWith(
      "GPU updated",
      expect.anything()
    )
  })

  it("handles null gpu, effect cancel, and pins failure", async () => {
    host.isTauri.mockReturnValue(true)
    host.runtimePinsStatus.mockRejectedValueOnce(new Error("pins"))
    let resolveSettings!: (v: Record<string, string>) => void
    host.listSettings.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveSettings = resolve
        })
    )
    const { unmount } = render(<SettingsPanel {...props({ gpu: null })} />)
    unmount()
    resolveSettings({ [SETTING_GPU_VENDOR]: "nvidia" })

    host.runtimePinsStatus.mockResolvedValue({
      comfy: {
        id: "comfy",
        label: "ComfyUI",
        expected: "v1",
        installed: "v1",
        matches: true,
      },
      nodes: [],
      comfyBuildExpected: null,
      comfyBuildInstalled: null,
    })
    host.listSettings.mockResolvedValue({})
    render(<SettingsPanel {...props({ gpu: null })} />)
    await waitFor(() => expect(host.runtimePinsStatus).toHaveBeenCalled())
  })

  it("loads saved vendor override and handles AMD effective variant", async () => {
    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({
      [SETTING_GPU_VENDOR]: " amd ",
      [SETTING_NVIDIA_PORTABLE_OVERRIDE]: " weird ",
    })
    const amdGpu: GpuInfo = {
      ...gpuInfo,
      vendor: "amd",
      nvidiaVariant: null,
      adapters: [amd],
    }
    render(<SettingsPanel {...props({ gpu: amdGpu })} />)
    await waitFor(() => expect(host.listSettings).toHaveBeenCalled())
    expect(screen.queryByText(/\(your choice\)/)).toBeNull()
  })

  it("waits for the saved vendor, starts the dialog from it, and does nothing when it is kept", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    let resolveSettings!: (v: Record<string, string>) => void
    host.listSettings.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveSettings = resolve
        })
    )
    const p = props()
    render(<SettingsPanel {...p} />)

    // Detection prefers NVIDIA, but the saved choice is AMD and hasn't loaded yet.
    expect(screen.queryByRole("button", { name: /Change GPU/i })).toBeNull()
    resolveSettings({ [SETTING_GPU_VENDOR]: "amd" })
    await user.click(await screen.findByRole("button", { name: /Change GPU/i }))
    expect(screen.getByRole("button", { name: /AMD/i })).toHaveClass(
      "border-primary"
    )

    await user.click(screen.getByRole("button", { name: "Continue" }))
    await waitFor(() =>
      expect(screen.queryByText("Choose your GPU")).toBeNull()
    )
    expect(host.setSetting).not.toHaveBeenCalled()
    expect(p.onInstallComfy).not.toHaveBeenCalled()

    // A pick left over from a cancelled opening doesn't survive the next one.
    await user.click(screen.getByRole("button", { name: /Change GPU/i }))
    await user.click(screen.getByRole("button", { name: /NVIDIA/i }))
    await user.click(screen.getByRole("button", { name: "Cancel" }))
    await waitFor(() =>
      expect(screen.queryByText("Choose your GPU")).toBeNull()
    )
    await user.click(screen.getByRole("button", { name: /Change GPU/i }))
    expect(screen.getByRole("button", { name: /AMD/i })).toHaveClass(
      "border-primary"
    )
    expect(screen.getByRole("button", { name: /NVIDIA/i })).not.toHaveClass(
      "border-primary"
    )
  })

  it("shows the installed ComfyUI build from the backend, not detection", async () => {
    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({ [SETTING_GPU_VENDOR]: "nvidia" })
    host.runtimePinsStatus.mockResolvedValue({
      comfy: {
        id: "comfy",
        label: "ComfyUI",
        expected: "v1",
        installed: "v1",
        matches: true,
      },
      nodes: [],
      comfyBuildExpected: "nvidiaCu126",
      comfyBuildInstalled: "nvidiaCu126",
    })
    // Detection alone would say "modern"; the GTX card has cu126 installed.
    render(<SettingsPanel {...props()} />)
    expect(await screen.findByText(/ComfyUI build:/)).toHaveTextContent(
      "ComfyUI build: NVIDIA, for older cards (CUDA 12.6)"
    )
    expect(screen.queryByText(/newer cards/)).toBeNull()
  })

  it("saves a launch option and offers a restart while ComfyUI runs the old ones", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    const old: LaunchOptions = {
      lowVram: false,
      cudaDevice: null,
      disableMetadata: false,
    }
    host.comfyLaunchOptions.mockResolvedValueOnce({
      saved: old,
      running: old,
      restartNeeded: false,
    })
    host.setComfyLaunchOptions.mockImplementationOnce(async (saved) => ({
      saved,
      running: old,
      restartNeeded: true,
    }))
    const p = props({ comfy: { ...comfy, status: "running" } })
    render(<SettingsPanel {...p} />)

    await user.click(
      await screen.findByRole("switch", { name: "Low-VRAM mode" })
    )
    expect(host.setComfyLaunchOptions).toHaveBeenCalledWith({
      ...old,
      lowVram: true,
    })
    expect(
      await screen.findByText(/still running with the old options/)
    ).toBeInTheDocument()
    await user.click(
      screen.getByRole("button", { name: "Restart ComfyUI now" })
    )
    expect(p.onRestartComfy).toHaveBeenCalled()
  })

  it("re-reads the launch options after a GPU vendor change forgets the chosen card", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({ [SETTING_GPU_VENDOR]: "nvidia" })
    const picked: LaunchOptions = {
      lowVram: false,
      cudaDevice: 1,
      disableMetadata: false,
    }
    host.comfyLaunchOptions.mockResolvedValueOnce({
      saved: picked,
      running: null,
      restartNeeded: false,
    })
    render(<SettingsPanel {...props()} />)
    await screen.findByRole("switch", { name: "Low-VRAM mode" })
    const reads = host.comfyLaunchOptions.mock.calls.length

    await user.click(screen.getByRole("button", { name: /Change GPU/i }))
    await user.click(screen.getByRole("button", { name: /AMD/i }))
    await user.click(screen.getByRole("button", { name: "Continue" }))
    await waitFor(() =>
      expect(host.comfyLaunchOptions.mock.calls.length).toBeGreaterThan(reads)
    )

    // The next toggle sends the forgotten card as gone, not the stale pick.
    await user.click(screen.getByRole("switch", { name: "Low-VRAM mode" }))
    expect(host.setComfyLaunchOptions).toHaveBeenLastCalledWith({
      ...picked,
      cudaDevice: null,
      lowVram: true,
    })
  })

  it("turns the work-finished notification off and reads it back", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    const { unmount } = render(<SettingsPanel {...props()} />)
    const toggle = await screen.findByRole("switch", {
      name: "Notify me when work finishes",
    })
    await waitFor(() => expect(toggle).toBeEnabled())
    expect(toggle).toBeChecked()
    await user.click(toggle)
    expect(host.setSetting).toHaveBeenCalledWith(SETTING_NOTIFY_WHEN_DONE, "0")
    await waitFor(() => expect(toggle).not.toBeChecked())
    unmount()

    host.listSettings.mockResolvedValue({ [SETTING_NOTIFY_WHEN_DONE]: "0" })
    render(<SettingsPanel {...props()} />)
    const reread = await screen.findByRole("switch", {
      name: "Notify me when work finishes",
    })
    await waitFor(() => expect(reread).not.toBeChecked())
  })

  it("turns the prompt and settings in saved images off and reads it back", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    const name = "Add prompt and settings to saved images"
    const { unmount } = render(<SettingsPanel {...props()} />)
    const toggle = await screen.findByRole("switch", { name })
    await waitFor(() => expect(toggle).toBeEnabled())
    expect(toggle).toBeChecked()
    await user.click(toggle)
    expect(host.setSetting).toHaveBeenCalledWith(SETTING_EXPORT_PARAMETERS, "0")
    await waitFor(() => expect(toggle).not.toBeChecked())
    unmount()

    host.listSettings.mockResolvedValue({ [SETTING_EXPORT_PARAMETERS]: "0" })
    render(<SettingsPanel {...props()} />)
    const reread = await screen.findByRole("switch", { name })
    await waitFor(() => expect(reread).not.toBeChecked())
  })

  it("turns smaller model files off and reads it back", async () => {
    const user = userEvent.setup()
    host.isTauri.mockReturnValue(true)
    const name = "Smaller model files for my GPU"
    const { unmount } = render(<SettingsPanel {...props()} />)
    const toggle = await screen.findByRole("switch", { name })
    await waitFor(() => expect(toggle).toBeEnabled())
    expect(toggle).toBeChecked()
    await user.click(toggle)
    expect(host.setSetting).toHaveBeenCalledWith(
      SETTING_SMALLER_MODEL_FILES,
      "0"
    )
    await waitFor(() => expect(toggle).not.toBeChecked())
    unmount()

    host.listSettings.mockResolvedValue({ [SETTING_SMALLER_MODEL_FILES]: "0" })
    render(<SettingsPanel {...props()} />)
    const reread = await screen.findByRole("switch", { name })
    await waitFor(() => expect(reread).not.toBeChecked())
  })

  it("falls back to first adapter when saved vendor is missing", async () => {
    host.isTauri.mockReturnValue(true)
    host.listSettings.mockResolvedValue({
      [SETTING_GPU_VENDOR]: "intel",
    })
    render(
      <SettingsPanel
        {...props({
          gpu: {
            ...gpuInfo,
            vendor: "nvidia",
            adapters: [nvidia, amd],
          },
        })}
      />
    )
    await waitFor(() => expect(host.listSettings).toHaveBeenCalled())
    expect(screen.getByText("RTX")).toBeInTheDocument()
  })
})
