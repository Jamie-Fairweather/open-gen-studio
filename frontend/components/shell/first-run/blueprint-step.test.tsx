/** @vitest-environment jsdom */
import { render, screen, within } from "@testing-library/react"
import { describe, expect, it, vi } from "vitest"
import type { Blueprint } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import { makeBlueprint } from "@/test/fixtures"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock()
})

import { BlueprintStep } from "./blueprint-step"

const GB = 1024 ** 3

const catalog: Blueprint[] = [
  makeBlueprint({
    id: "krea2-turbo",
    name: "Krea 2 Turbo",
    minimumVramGb: 8,
    totalSizeBytes: 12 * GB,
  }),
  makeBlueprint({
    id: "flux2-dev",
    name: "Flux.2 Dev",
    minimumVramGb: 16,
    totalSizeBytes: 30 * GB,
  }),
  makeBlueprint({
    id: "sdxl-base",
    name: "RealVisXL V5.0",
    minimumVramGb: 8,
    totalSizeBytes: null,
  }),
]

function renderStep(vramGb: number | null, sizesProbing = false) {
  return render(
    <BlueprintStep
      catalog={catalog}
      catalogError={null}
      vramGb={vramGb}
      sizesProbing={sizesProbing}
      selectedId="krea2-turbo"
      onSelect={() => {}}
      onRetryCatalog={async () => {}}
      onContinue={() => {}}
      onBack={() => {}}
    />
  )
}

function section(title: string) {
  return screen.getByText(title).closest("section")!
}

function card(name: string) {
  return screen.getByText(name).closest("button")!
}

describe("BlueprintStep", () => {
  it("has no axe violations", async () => {
    renderStep(8)
    await expectNoAxeViolations()
  })

  it("never recommends a Blueprint that needs more VRAM than the GPU has", () => {
    renderStep(8)
    const recommended = section("Recommended")
    expect(within(recommended).getByText("Krea 2 Turbo")).toBeInTheDocument()
    expect(within(recommended).queryByText("Flux.2 Dev")).toBeNull()
    expect(
      within(section("More Official")).getByText("Flux.2 Dev")
    ).toBeInTheDocument()
  })

  it("shows download size, VRAM need and a fit badge on each card", () => {
    renderStep(8, true)
    expect(within(card("Krea 2 Turbo")).getByText("Fits your GPU")).toBeTruthy()
    expect(
      within(card("Krea 2 Turbo")).getByText("12.00 GB download · 8 GB VRAM")
    ).toBeTruthy()
    expect(within(card("Flux.2 Dev")).getByText("Needs more VRAM")).toBeTruthy()
    // Size still being looked up.
    expect(
      within(card("RealVisXL V5.0")).getByText("Checking size… · 8 GB VRAM")
    ).toBeTruthy()
  })

  it("hides fit badges and keeps every featured pick when VRAM is unknown", () => {
    renderStep(null)
    expect(screen.queryByText("Fits your GPU")).toBeNull()
    expect(screen.queryByText("Needs more VRAM")).toBeNull()
    expect(
      within(section("Recommended")).getByText("Flux.2 Dev")
    ).toBeInTheDocument()
  })

  it("says so when none of the featured picks fit", () => {
    renderStep(4)
    expect(screen.queryByText("Recommended")).toBeNull()
    expect(screen.getByText(/None of our usual picks fit/)).toBeInTheDocument()
  })
})
