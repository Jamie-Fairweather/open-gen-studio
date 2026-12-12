/** @vitest-environment jsdom */
import type React from "react"
import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import type { Blueprint } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import { makeBlueprint, makeLicense } from "@/test/fixtures"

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
    requiresHfToken: true,
    minimumVramGb: 8,
    totalSizeBytes: 12 * GB,
  }),
  makeBlueprint({
    id: "flux3-image-klein",
    name: "FLUX 3 Image Klein",
    requiresHfToken: true,
    license: makeLicense({ commercialUse: "no" }),
    minimumVramGb: 16,
    totalSizeBytes: 30 * GB,
  }),
  makeBlueprint({
    id: "sdxl-base",
    name: "RealVisXL V5.0",
    minimumVramGb: 8,
    totalSizeBytes: null,
  }),
  makeBlueprint({
    id: "z-image-turbo",
    name: "Z-Image Turbo",
    minimumVramGb: 8,
    totalSizeBytes: 10 * GB,
  }),
]

function renderStep(
  vramGb: number | null,
  sizesProbing = false,
  props: Partial<React.ComponentProps<typeof BlueprintStep>> = {}
) {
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
      {...props}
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
    expect(within(recommended).queryByText("FLUX 3 Image Klein")).toBeNull()
    expect(
      within(section("More Official")).getByText("FLUX 3 Image Klein")
    ).toBeInTheDocument()
  })

  it("shows download size, VRAM need and a fit badge on each card", () => {
    renderStep(8, true)
    expect(within(card("Krea 2 Turbo")).getByText("Fits your GPU")).toBeTruthy()
    expect(
      within(card("Krea 2 Turbo")).getByText("12.00 GB download · 8 GB VRAM")
    ).toBeTruthy()
    expect(
      within(card("FLUX 3 Image Klein")).getByText("Needs more VRAM")
    ).toBeTruthy()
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
      within(section("Recommended")).getByText("FLUX 3 Image Klein")
    ).toBeInTheDocument()
  })

  it("shows token-needing picks with a free-account note and their licence", () => {
    renderStep(24)
    const flux = card("FLUX 3 Image Klein")
    expect(
      within(flux).getByText("Needs a free Hugging Face account")
    ).toBeInTheDocument()
    expect(within(flux).getByText("Non-commercial")).toBeInTheDocument()
    expect(within(card("Z-Image Turbo")).queryByText(/Needs a free/)).toBeNull()
  })

  it("suggests the no-account pick after the user backs out of the token dialogs", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    // 8 GB: FLUX 3 Image Klein (16 GB here) doesn't fit, so the Z-Image Turbo backup is
    // recommended, and it is the featured pick that needs no account.
    const { rerender } = renderStep(8, false, {
      selectedId: "krea2-turbo",
      onSelect,
    })
    // Nothing declined yet: no suggestion.
    expect(screen.queryByText(/No Hugging Face account\?/)).toBeNull()

    rerender(
      <BlueprintStep
        catalog={catalog}
        catalogError={null}
        vramGb={8}
        sizesProbing={false}
        selectedId="krea2-turbo"
        accountDeclined
        onSelect={onSelect}
        onRetryCatalog={async () => {}}
        onContinue={() => {}}
        onBack={() => {}}
      />
    )
    expect(screen.getByText("No Hugging Face account?")).toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: "Use Z-Image Turbo" }))
    expect(onSelect).toHaveBeenCalledWith("z-image-turbo")
  })

  it("holds Continue, Back and the picks while the pick's account is being checked", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    renderStep(24, false, {
      selectedId: "flux3-image-klein",
      checkingAccount: true,
      accountDeclined: true,
      onSelect,
    })
    expect(screen.getByRole("button", { name: "Checking…" })).toBeDisabled()
    expect(screen.getByRole("button", { name: "Back" })).toBeDisabled()
    // The pick can't change under the check, so Continue moves on with the one checked.
    await user.click(card("Z-Image Turbo"))
    expect(onSelect).not.toHaveBeenCalled()
    expect(screen.queryByText("No Hugging Face account?")).toBeNull()
  })

  it("says so when none of the featured picks fit", () => {
    renderStep(4)
    expect(screen.queryByText("Recommended")).toBeNull()
    expect(screen.getByText(/None of our usual picks fit/)).toBeInTheDocument()
  })
})
