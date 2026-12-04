/** @vitest-environment jsdom */
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import type {
  GpuAdapter,
  GpuInfo,
  NvidiaVariant,
  PortableKind,
} from "@/lib/host"
import { gpuCardUnsupportedReason, SettingsGpuCard } from "./settings-gpu-card"

function gpu(partial: Partial<GpuInfo> & { adapters: GpuAdapter[] }): GpuInfo {
  return {
    available: true,
    name: "GPU",
    memoryTotal: "24 GB",
    driverVersion: "1",
    vendor: "nvidia",
    nvidiaVariant: "modern",
    needsVendorChoice: false,
    unsupportedReason: null,
    error: null,
    ...partial,
  }
}

const nvidiaAdapter: GpuAdapter = {
  vendor: "nvidia",
  name: "RTX",
  memoryTotal: "24 GB",
  driverVersion: "560",
  computeCap: null,
  cudaVersion: null,
  integrated: false,
  cudaIndex: null,
  unsupportedReason: null,
}

const amdAdapter: GpuAdapter = {
  vendor: "amd",
  name: "RX",
  memoryTotal: null,
  driverVersion: null,
  computeCap: null,
  cudaVersion: null,
  integrated: false,
  cudaIndex: null,
  unsupportedReason: null,
}

describe("SettingsGpuCard", () => {
  it("names the NVIDIA override select from its visible label", () => {
    render(
      <SettingsGpuCard
        gpu={gpu({ adapters: [nvidiaAdapter] })}
        activeVendor="nvidia"
        activeAdapter={nvidiaAdapter}
        installedBuild="nvidiaModern"
        expectedBuild="nvidiaModern"
        nvidiaOverride=""
        canChangeVendor
        overrideBusy={false}
        onChangeGpu={vi.fn()}
        onSaveNvidiaOverride={vi.fn()}
      />
    )
    expect(
      screen.getByRole("combobox", { name: "NVIDIA build" })
    ).toBeInTheDocument()
  })

  /** The card with an NVIDIA GPU detected; `props` override any field. */
  function nvidiaCard(
    props: Partial<React.ComponentProps<typeof SettingsGpuCard>> = {}
  ) {
    return (
      <SettingsGpuCard
        gpu={gpu({ adapters: [nvidiaAdapter] })}
        activeVendor="nvidia"
        activeAdapter={nvidiaAdapter}
        installedBuild={null}
        expectedBuild="nvidiaModern"
        nvidiaOverride=""
        canChangeVendor={false}
        overrideBusy={false}
        onChangeGpu={vi.fn()}
        onSaveNvidiaOverride={vi.fn()}
        {...props}
      />
    )
  }

  it("says when no supported GPU was found, or why detection failed", () => {
    const { rerender } = render(nvidiaCard({ gpu: null, activeAdapter: null }))
    expect(screen.getByText("No supported GPU detected")).toBeInTheDocument()

    rerender(
      nvidiaCard({
        gpu: gpu({
          available: false,
          error: "GPU blew up",
          adapters: [],
          vendor: null,
        }),
        activeVendor: null,
        activeAdapter: null,
      })
    )
    expect(screen.getByText("GPU blew up")).toBeInTheDocument()
  })

  it("shows the NVIDIA card's VRAM, driver and the build the user chose; Change GPU asks to change it", async () => {
    const user = userEvent.setup()
    const onChangeGpu = vi.fn()
    render(
      nvidiaCard({
        gpu: gpu({ adapters: [nvidiaAdapter], nvidiaVariant: "cu126" }),
        installedBuild: "nvidiaCu126",
        expectedBuild: "nvidiaCu126",
        nvidiaOverride: "cu126",
        canChangeVendor: true,
        onChangeGpu,
      })
    )
    expect(screen.getByText("NVIDIA")).toBeInTheDocument()
    expect(screen.getByText("VRAM: 24 GB")).toBeInTheDocument()
    expect(screen.getByText("Driver: 560")).toBeInTheDocument()
    expect(screen.getByText(/for older cards/)).toBeInTheDocument()
    expect(screen.getByText(/\(your choice\)/)).toBeInTheDocument()

    await user.click(screen.getByRole("button", { name: /Change GPU/i }))
    expect(onChangeGpu).toHaveBeenCalled()
  })

  it("the NVIDIA build picker saves the pick, and Automatic as no override", async () => {
    const user = userEvent.setup()
    const onSaveNvidiaOverride = vi.fn()
    render(nvidiaCard({ nvidiaOverride: "cu126", onSaveNvidiaOverride }))

    await user.click(screen.getByRole("combobox", { name: "NVIDIA build" }))
    await user.click(
      await screen.findByRole("option", { name: "Automatic (recommended)" })
    )
    expect(onSaveNvidiaOverride).toHaveBeenLastCalledWith("")

    await user.click(screen.getByRole("combobox", { name: "NVIDIA build" }))
    await user.click(
      await screen.findByRole("option", { name: "Newer cards (CUDA 13)" })
    )
    expect(onSaveNvidiaOverride).toHaveBeenLastCalledWith("modern")
  })

  it("an AMD card shows its build, with no NVIDIA picker and no VRAM or driver it doesn't know", () => {
    render(
      <SettingsGpuCard
        gpu={gpu({
          adapters: [amdAdapter],
          vendor: "amd",
          nvidiaVariant: null,
        })}
        activeVendor="amd"
        activeAdapter={{
          ...amdAdapter,
          memoryTotal: null,
          driverVersion: null,
        }}
        installedBuild={null}
        expectedBuild="amd"
        nvidiaOverride=""
        canChangeVendor={false}
        overrideBusy
        onChangeGpu={vi.fn()}
        onSaveNvidiaOverride={vi.fn()}
      />
    )
    expect(screen.getByText(/ComfyUI build:/)).toBeInTheDocument()
    expect(screen.getAllByText("AMD").length).toBeGreaterThan(0)
    expect(screen.queryByText(/NVIDIA build/)).toBeNull()
    expect(screen.queryByText(/VRAM:/)).toBeNull()
    expect(screen.queryByText(/Driver:/)).toBeNull()
  })

  it("with no GPU chosen yet the vendor reads Unknown", () => {
    render(nvidiaCard({ activeVendor: null }))
    expect(screen.getByText("Unknown")).toBeInTheDocument()
  })

  it("an override value it doesn't know shows as Automatic", () => {
    render(nvidiaCard({ nvidiaOverride: "bogus" as "" | "modern" | "cu126" }))
    expect(
      screen.getByRole("combobox", { name: "NVIDIA build" })
    ).toHaveTextContent("Automatic (recommended)")
  })

  it("shows the build actually installed, and the next one when it differs", () => {
    const card = (
      installedBuild: PortableKind | null,
      expectedBuild: PortableKind | null,
      nvidiaOverride: "" | NvidiaVariant = ""
    ) => (
      <SettingsGpuCard
        gpu={gpu({ adapters: [nvidiaAdapter], nvidiaVariant: "modern" })}
        activeVendor="nvidia"
        activeAdapter={nvidiaAdapter}
        installedBuild={installedBuild}
        expectedBuild={expectedBuild}
        nvidiaOverride={nvidiaOverride}
        canChangeVendor={false}
        overrideBusy={false}
        onChangeGpu={() => {}}
        onSaveNvidiaOverride={() => {}}
      />
    )

    // GTX 10-series: cu126 on disk even though plain detection data says "modern".
    const { rerender } = render(card("nvidiaCu126", "nvidiaCu126", "cu126"))
    expect(screen.getByText(/ComfyUI build:/)).toHaveTextContent(
      "ComfyUI build: NVIDIA, for older cards (CUDA 12.6) (your choice)"
    )
    expect(screen.queryByText(/After reinstall:/)).toBeNull()
    expect(screen.queryByText(/Not in use yet/)).toBeNull()
    expect(screen.queryByText(/newer cards/)).toBeNull()

    // A new choice is saved but not in use: it must not look like it is.
    rerender(card("nvidiaCu126", "nvidiaModern", "modern"))
    expect(screen.getByText(/ComfyUI build:/)).toHaveTextContent(
      "ComfyUI build: NVIDIA, for older cards (CUDA 12.6)"
    )
    expect(screen.getByText(/ComfyUI build:/)).not.toHaveTextContent(
      "your choice"
    )
    expect(screen.getByText(/After reinstall:/)).toHaveTextContent(
      "After reinstall: NVIDIA, for newer cards (CUDA 13) (your choice)"
    )
    expect(screen.getByText(/Not in use yet/)).toHaveTextContent(
      "Reinstall ComfyUI below to switch"
    )

    // Nothing installed yet: the next install simply uses it.
    rerender(card(null, "nvidiaCu126"))
    expect(screen.getByText(/ComfyUI build:/)).toHaveTextContent(
      "ComfyUI build: NVIDIA, for older cards (CUDA 12.6)"
    )
    expect(screen.queryByText(/After reinstall:/)).toBeNull()
    expect(screen.queryByText(/Not in use yet/)).toBeNull()

    // Pins not loaded (or no GPU chosen yet): say nothing rather than guess.
    rerender(card(null, null))
    expect(screen.queryByText(/ComfyUI build:/)).toBeNull()
  })

  it("says why ComfyUI can't run on the card in use", () => {
    const reason =
      "Radeon RX 580 is too old for ComfyUI's AMD build, which needs a Radeon RX 7000-series card or newer (RDNA 3)."
    const oldAmd: GpuAdapter = {
      ...amdAdapter,
      name: "Radeon RX 580",
      unsupportedReason: reason,
    }
    const { rerender } = render(
      <SettingsGpuCard
        gpu={gpu({
          adapters: [oldAmd],
          vendor: "amd",
          unsupportedReason: reason,
        })}
        activeVendor="amd"
        activeAdapter={oldAmd}
        installedBuild="amd"
        expectedBuild="amd"
        nvidiaOverride=""
        canChangeVendor={false}
        overrideBusy={false}
        onChangeGpu={() => {}}
        onSaveNvidiaOverride={() => {}}
      />
    )
    expect(screen.getByText(/Not supported:/)).toHaveTextContent(
      `Not supported: ${reason}`
    )

    // A card that can run a build says nothing.
    rerender(
      <SettingsGpuCard
        gpu={gpu({ adapters: [nvidiaAdapter] })}
        activeVendor="nvidia"
        activeAdapter={nvidiaAdapter}
        installedBuild="nvidiaModern"
        expectedBuild="nvidiaModern"
        nvidiaOverride=""
        canChangeVendor={false}
        overrideBusy={false}
        onChangeGpu={() => {}}
        onSaveNvidiaOverride={() => {}}
      />
    )
    expect(screen.queryByText(/Not supported:/)).toBeNull()
  })

  it("falls back to the detected vendor's reason only for that vendor", () => {
    const info = gpu({
      adapters: [amdAdapter, nvidiaAdapter],
      vendor: "amd",
      unsupportedReason: "No AMD card here can run ComfyUI.",
    })
    expect(gpuCardUnsupportedReason(info, "amd", amdAdapter)).toBe(
      "No AMD card here can run ComfyUI."
    )
    // The user picked the NVIDIA card instead: the AMD reason is not about it.
    expect(gpuCardUnsupportedReason(info, "nvidia", nvidiaAdapter)).toBeNull()
    expect(gpuCardUnsupportedReason(null, null, null)).toBeNull()
  })
})
