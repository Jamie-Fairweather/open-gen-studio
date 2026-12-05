/** @vitest-environment jsdom */
import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import type { RuntimeInstall, RuntimePinsStatus } from "@/lib/host"
import { SettingsComfyCard } from "./settings-comfy-card"

const clipboard = vi.hoisted(() => ({ copyText: vi.fn(async () => {}) }))
vi.mock("@/lib/clipboard", () => clipboard)

const comfy = (
  status: RuntimeInstall["status"],
  installPath = "/comfy",
  installState: RuntimeInstall["installState"] = "installed"
): RuntimeInstall => ({
  id: "comfy",
  engine: "comfyui",
  version: "v1",
  installPath,
  port: 8188,
  installState,
  status,
  error: null,
  lastStartError: null,
  createdAt: 0,
  updatedAt: 0,
})

const pins: RuntimePinsStatus = {
  comfy: {
    id: "comfy",
    label: "ComfyUI",
    expected: "v2|nvidia",
    installed: "v1|nvidia",
    matches: false,
  },
  nodes: [
    {
      id: "usdu",
      label: "Ultimate SD Upscale",
      expected: "1",
      installed: null,
      matches: false,
    },
    {
      id: "ipadapter",
      label: "IP-Adapter",
      expected: "1",
      installed: "1",
      matches: true,
    },
    {
      id: "qwenvl",
      label: "Prompt Tools",
      expected: "2",
      installed: "1",
      matches: false,
    },
  ],
  comfyBuildExpected: "nvidiaModern",
  comfyBuildInstalled: "nvidiaModern",
}

function renderCard(
  props: Partial<React.ComponentProps<typeof SettingsComfyCard>> = {}
) {
  const handlers = {
    onInstallComfy: vi.fn(),
    onStartComfy: vi.fn(),
    onStopComfy: vi.fn(),
  }
  const view = render(
    <SettingsComfyCard
      comfy={comfy("stopped")}
      comfyHealthy={false}
      runtimeMessage={null}
      runtimeBusy={false}
      pins={null}
      {...handlers}
      {...props}
    />
  )
  return { ...view, ...handlers }
}

describe("SettingsComfyCard", () => {
  it("shows plain status, version, folder and extensions — no debug readout", () => {
    renderCard({ comfy: comfy("running"), comfyHealthy: true, pins })
    expect(screen.getByText("Running")).toBeInTheDocument()
    expect(screen.getByText("v1")).toBeInTheDocument()
    expect(
      screen.getByText("Version v2 is ready. Reinstall to get it.")
    ).toBeInTheDocument()
    expect(screen.getByText("/comfy")).toBeInTheDocument()
    expect(screen.getByText("Ultimate SD Upscale")).toBeInTheDocument()
    expect(screen.getByText(/Not installed/)).toBeInTheDocument()
    expect(screen.getByText(/Ready/)).toBeInTheDocument()
    expect(screen.getByText(/Updates when next used/)).toBeInTheDocument()
    // The old debug lines and internal ids are gone.
    expect(screen.queryByText(/status:|healthy:|port:|usdu|qwenvl/)).toBeNull()
  })

  it("shows the whole folder path and copies it", async () => {
    const user = userEvent.setup()
    const long =
      "C:/Users/someone/AppData/Roaming/Open Gen Studio/portable/ComfyUI_windows_portable"
    renderCard({ comfy: comfy("stopped", long) })
    expect(screen.getByText(long)).toHaveClass("break-all")
    await user.click(screen.getByRole("button", { name: "Copy folder path" }))
    expect(clipboard.copyText).toHaveBeenCalledWith(long)
  })

  it("says Not installed when there is no ComfyUI yet", () => {
    renderCard({ comfy: undefined })
    expect(screen.getAllByText("Not installed").length).toBeGreaterThan(0)
    expect(
      screen.queryByRole("button", { name: "Copy folder path" })
    ).toBeNull()
  })

  it("asks before Reinstall, and Cancel does nothing", async () => {
    const user = userEvent.setup()
    const { onInstallComfy } = renderCard({ activeJobCount: 2 })

    await user.click(screen.getByRole("button", { name: "Reinstall…" }))
    const dialog = await screen.findByRole("alertdialog")
    expect(within(dialog).getByText("Reinstall ComfyUI?")).toBeInTheDocument()
    expect(
      within(dialog).getByText(/2 jobs are in the queue/)
    ).toBeInTheDocument()
    expect(onInstallComfy).not.toHaveBeenCalled()

    await user.click(within(dialog).getByRole("button", { name: "Cancel" }))
    expect(onInstallComfy).not.toHaveBeenCalled()

    await user.click(screen.getByRole("button", { name: "Reinstall…" }))
    await user.click(
      within(await screen.findByRole("alertdialog")).getByRole("button", {
        name: "Reinstall",
      })
    )
    expect(onInstallComfy).toHaveBeenCalledTimes(1)
  })

  it("wires Start and Stop", async () => {
    const user = userEvent.setup()
    const { rerender, onStartComfy, onStopComfy, onInstallComfy } = renderCard({
      runtimeMessage: "hello",
    })
    expect(screen.getByText("hello")).toBeInTheDocument()
    expect(screen.getByText("Stopped")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Start" }))
    expect(onStartComfy).toHaveBeenCalled()
    expect(screen.getByRole("button", { name: "Stop" })).toBeDisabled()

    const handlers = { onInstallComfy, onStartComfy, onStopComfy }
    rerender(
      <SettingsComfyCard
        comfy={comfy("running")}
        comfyHealthy
        runtimeMessage={null}
        runtimeBusy={false}
        pins={null}
        {...handlers}
      />
    )
    expect(screen.getByRole("button", { name: "Start" })).toBeDisabled()
    await user.click(screen.getByRole("button", { name: "Stop" }))
    expect(onStopComfy).toHaveBeenCalled()

    rerender(
      <SettingsComfyCard
        comfy={comfy("starting", "")}
        comfyHealthy={false}
        runtimeMessage={null}
        runtimeBusy
        pins={null}
        {...handlers}
      />
    )
    expect(screen.getByText("Starting…")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Reinstall…" })).toBeDisabled()
    expect(screen.getByRole("button", { name: "Start" })).toBeDisabled()
  })

  it("blocks Start while a reinstall runs and warns about queued jobs", () => {
    const { rerender, onInstallComfy, onStartComfy, onStopComfy } = renderCard({
      comfy: comfy("stopped", "/comfy", "installing"),
      activeJobCount: 2,
    })
    expect(screen.getByText("Installing…")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Start" })).toBeDisabled()
    expect(screen.getByText(/2 jobs are in the queue/)).toBeInTheDocument()

    // A failed start leaves the install alone, so Start stays available.
    rerender(
      <SettingsComfyCard
        comfy={{
          ...comfy("stopped"),
          lastStartError: "did not become healthy",
        }}
        comfyHealthy={false}
        runtimeMessage={null}
        runtimeBusy={false}
        pins={null}
        onInstallComfy={onInstallComfy}
        onStartComfy={onStartComfy}
        onStopComfy={onStopComfy}
      />
    )
    expect(screen.getByText("Stopped after an error")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Start" })).toBeEnabled()
    expect(screen.queryByText(/in the queue/)).toBeNull()
  })
})
