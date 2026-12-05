/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import type { ComfyLaunchState, LaunchOptions } from "@/lib/host"
import { makeGpuAdapter } from "@/test/fixtures"
import { cudaCards, SettingsLaunchCard } from "./settings-launch-card"

const defaults: LaunchOptions = {
  lowVram: false,
  cudaDevice: null,
  disableMetadata: false,
}

function state(partial: Partial<ComfyLaunchState> = {}): ComfyLaunchState {
  return { saved: defaults, running: null, restartNeeded: false, ...partial }
}

const rtx4090 = makeGpuAdapter("nvidia", {
  name: "RTX 4090",
  cudaIndex: 0,
})
const rtx3060 = makeGpuAdapter("nvidia", {
  name: "RTX 3060",
  cudaIndex: 1,
})
const igpu = makeGpuAdapter("intel", { name: "UHD 770", integrated: true })

function renderCard(
  overrides: Partial<Parameters<typeof SettingsLaunchCard>[0]> = {}
) {
  const props = {
    launch: state(),
    adapters: [igpu, rtx3060, rtx4090],
    saving: false,
    runtimeBusy: false,
    activeJobCount: 0,
    onChange: vi.fn(),
    onRestart: vi.fn(),
    ...overrides,
  }
  render(<SettingsLaunchCard {...props} />)
  return props
}

describe("cudaCards", () => {
  it("keeps NVIDIA cards with an index, in nvidia-smi order", () => {
    expect(
      cudaCards([igpu, rtx3060, makeGpuAdapter("nvidia"), rtx4090]).map(
        (c) => c.name
      )
    ).toEqual(["RTX 4090", "RTX 3060"])
  })
})

describe("SettingsLaunchCard", () => {
  it("turns Low-VRAM mode and the embedded prompt on and off", async () => {
    const user = userEvent.setup()
    const props = renderCard()
    await user.click(screen.getByRole("switch", { name: "Low-VRAM mode" }))
    expect(props.onChange).toHaveBeenLastCalledWith({
      ...defaults,
      lowVram: true,
    })
    await user.click(
      screen.getByRole("switch", { name: "Don't embed prompt in images" })
    )
    expect(props.onChange).toHaveBeenLastCalledWith({
      ...defaults,
      disableMetadata: true,
    })
  })

  it("picks a GPU by its nvidia-smi index", async () => {
    const user = userEvent.setup()
    const props = renderCard()
    await user.click(screen.getByRole("combobox", { name: "GPU for ComfyUI" }))
    await user.click(
      await screen.findByRole("option", { name: "GPU 1: RTX 3060" })
    )
    expect(props.onChange).toHaveBeenLastCalledWith({
      ...defaults,
      cudaDevice: 1,
    })
  })

  it("hides the GPU choice with one NVIDIA card, unless a stale pick needs clearing", async () => {
    renderCard({ adapters: [igpu, rtx4090] })
    expect(screen.queryByRole("combobox")).toBeNull()

    const user = userEvent.setup()
    const props = renderCard({
      adapters: [rtx4090],
      launch: state({ saved: { ...defaults, cudaDevice: 3 } }),
    })
    const select = screen.getByRole("combobox", { name: "GPU for ComfyUI" })
    expect(select).toHaveTextContent("GPU 3 (not found)")
    await user.click(select)
    await user.click(
      await screen.findByRole("option", {
        name: "Automatic (the card with the most VRAM)",
      })
    )
    expect(props.onChange).toHaveBeenLastCalledWith(defaults)
  })

  it("offers a restart only while ComfyUI runs the old options and no job would be paused", async () => {
    const user = userEvent.setup()
    const restart = state({
      saved: { ...defaults, lowVram: true },
      running: defaults,
      restartNeeded: true,
    })
    const props = renderCard({ launch: restart })
    expect(
      screen.getByText(/restarts with the new ones before your next generation/)
    ).toBeInTheDocument()
    await user.click(
      screen.getByRole("button", { name: "Restart ComfyUI now" })
    )
    expect(props.onRestart).toHaveBeenCalled()
  })

  it("leaves the restart to the next job while jobs are queued", () => {
    renderCard({
      launch: state({ running: defaults, restartNeeded: true }),
      activeJobCount: 2,
    })
    expect(screen.getByText(/still running with the old options/)).toBeTruthy()
    expect(screen.queryByRole("button", { name: /Restart/ })).toBeNull()
  })

  it("says nothing about restarting when ComfyUI is up to date", () => {
    renderCard({ launch: state({ running: defaults }) })
    expect(screen.queryByText(/old options/)).toBeNull()
  })
})
