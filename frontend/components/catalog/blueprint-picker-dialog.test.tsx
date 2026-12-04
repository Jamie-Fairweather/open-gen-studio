import { describe, expect, it, vi } from "vitest"
import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { Blueprint } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    packThumbnailSrc: (p: string) => `asset://${p}`,
  })
})

import { BlueprintPickerDialog } from "./blueprint-picker-dialog"

function bp(partial: Partial<Blueprint>): Blueprint {
  return {
    id: "bp1",
    name: "Flux Pack",
    category: "image",
    description: "desc",
    arch: "flux",
    runtime: "comfy",
    source: "official",
    minimumVramGb: 8,
    modelCount: 2,
    modelsReady: 0,
    totalSizeBytes: 1000,
    localSizeBytes: 100,
    dir: "/d",
    thumbnailPath: null,
    ...partial,
  }
}

describe("BlueprintPickerDialog", () => {
  it("searches, pills, select/install branches", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onInstall = vi.fn()
    const onOpenChange = vi.fn()
    const items = [
      bp({
        id: "mine",
        name: "Mine BP",
        source: "mine",
        modelsReady: 2,
        modelCount: 2,
        thumbnailPath: "/t.png",
        requiresHfToken: true,
        requiresCivitaiToken: true,
        totalSizeBytes: null,
        localSizeBytes: 50,
      }),
      bp({
        id: "inst",
        name: "Installed",
        modelsReady: 2,
        modelCount: 2,
        localSizeBytes: 0,
        totalSizeBytes: null,
      }),
      bp({
        id: "part",
        name: "Partial",
        modelsReady: 1,
        modelCount: 2,
        arch: "unknown-arch",
      }),
      bp({
        id: "fresh",
        name: "Fresh",
        modelsReady: 0,
        modelCount: 2,
        description: "",
        minimumVramGb: null,
        requiresCivitaiToken: true,
      }),
    ]

    render(
      <BlueprintPickerDialog
        open
        onOpenChange={onOpenChange}
        blueprints={items}
        selectedId="inst"
        installingId="part"
        queuedIds={["fresh"]}
        sizesProbing
        onSelect={onSelect}
        onInstall={onInstall}
        onUninstall={() => {}}
      />
    )

    expect(screen.getByText("Mine")).toBeTruthy()
    expect(screen.getAllByText("Official").length).toBeGreaterThan(0)
    expect(
      screen.getByRole("heading", { level: 3, name: "Installed" })
    ).toBeTruthy()
    expect(
      screen.getByRole("heading", { level: 3, name: "Not installed" })
    ).toBeTruthy()
    expect(screen.getAllByText(/checking size/).length).toBeGreaterThan(0)
    expect(screen.getAllByText("Downloading").length).toBeGreaterThan(0)
    expect(screen.getByText("Queued")).toBeTruthy()

    await user.type(
      screen.getByRole("textbox", { name: "Search blueprints" }),
      "zzzz-no-match"
    )
    expect(screen.getByText(/No blueprints match/)).toBeTruthy()
    await user.clear(screen.getByRole("textbox", { name: "Search blueprints" }))
    await user.type(
      screen.getByRole("textbox", { name: "Search blueprints" }),
      "Mine"
    )
    expect(screen.getByText("Mine BP")).toBeTruthy()

    await user.click(screen.getByRole("button", { name: /^Select$/i }))
    expect(onSelect).toHaveBeenCalled()
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it("selects official installed and closes", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onOpenChange = vi.fn()
    render(
      <BlueprintPickerDialog
        open
        onOpenChange={onOpenChange}
        blueprints={[
          bp({
            id: "inst2",
            name: "Installed Two",
            modelsReady: 1,
            modelCount: 1,
          }),
        ]}
        selectedId={null}
        installingId={null}
        sizesProbing={false}
        onSelect={onSelect}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    await user.click(screen.getByRole("button", { name: /^Select$/i }))
    expect(onSelect).toHaveBeenCalledWith("inst2")
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it("install/resume/uninstall buttons", async () => {
    const user = userEvent.setup()
    const onInstall = vi.fn()
    const onUninstall = vi.fn()
    render(
      <BlueprintPickerDialog
        open
        onOpenChange={() => {}}
        blueprints={[
          bp({
            id: "a",
            name: "A",
            modelsReady: 0,
            modelCount: 1,
            requiresHfToken: true,
          }),
          bp({
            id: "b",
            name: "B",
            modelsReady: 1,
            modelCount: 1,
          }),
          bp({
            id: "c",
            name: "C",
            modelsReady: 1,
            modelCount: 2,
          }),
        ]}
        selectedId={null}
        installingId={null}
        sizesProbing={false}
        onSelect={() => {}}
        onInstall={onInstall}
        onUninstall={onUninstall}
      />
    )
    // A Blueprint that shares a model with another one was never started: it says
    // Install, not Resume.
    expect(screen.queryByRole("button", { name: /Resume/i })).toBeNull()
    const installs = screen.getAllByRole("button", { name: /^Install$/i })
    expect(installs).toHaveLength(2)
    await user.click(installs[0])
    expect(onInstall).toHaveBeenCalledWith("a")
    await user.click(screen.getByRole("button", { name: /^Uninstall$/i }))
    expect(screen.getByText(/Uninstall blueprint\?/)).toBeTruthy()
    await user.click(
      screen.getAllByRole("button", { name: /^Uninstall$/i }).at(-1)!
    )
    expect(onUninstall).toHaveBeenCalledWith("b")
    await user.click(screen.getAllByRole("button", { name: /^Install$/i })[1])
    expect(onInstall).toHaveBeenCalledWith("c")
  })

  it("warns before uninstalling the last Official Blueprint", async () => {
    const user = userEvent.setup()
    const onUninstall = vi.fn()
    const props = {
      open: true,
      onOpenChange: () => {},
      blueprints: [
        bp({ id: "last", name: "Last", modelsReady: 2, modelCount: 2 }),
      ],
      selectedId: null,
      installingId: null,
      sizesProbing: false,
      onSelect: () => {},
      onInstall: () => {},
      onUninstall,
    }
    const { rerender } = render(
      <BlueprintPickerDialog {...props} soleOfficialId="last" />
    )
    await user.click(screen.getByRole("button", { name: /^Uninstall$/i }))
    expect(screen.getByText("Last Official Blueprint")).toBeInTheDocument()
    expect(screen.getByText(/setup won.t run again/i)).toBeInTheDocument()
    await user.click(
      screen.getAllByRole("button", { name: /^Uninstall$/i }).at(-1)!
    )
    expect(onUninstall).toHaveBeenCalledWith("last")

    // Not the last one: no warning.
    rerender(<BlueprintPickerDialog {...props} soleOfficialId={null} />)
    await user.click(screen.getByRole("button", { name: /^Uninstall$/i }))
    expect(screen.getByText(/Uninstall blueprint\?/)).toBeTruthy()
    expect(screen.queryByText("Last Official Blueprint")).toBeNull()
  })

  it("compares each card's VRAM need with the detected GPU", () => {
    const props = {
      open: true,
      onOpenChange: () => {},
      blueprints: [
        bp({ id: "small", name: "Small", minimumVramGb: 8 }),
        bp({ id: "big", name: "Big", minimumVramGb: 16 }),
        bp({ id: "unknown", name: "Unknown", minimumVramGb: null }),
      ],
      selectedId: null,
      installingId: null,
      sizesProbing: false,
      onSelect: () => {},
      onInstall: () => {},
      onUninstall: () => {},
    }
    const { rerender } = render(
      <BlueprintPickerDialog {...props} vramGb={8188 / 1024} />
    )
    const card = (name: string) =>
      screen.getByRole("heading", { name }).closest("article")!
    expect(within(card("Small")).getByText("Fits your GPU")).toBeTruthy()
    expect(within(card("Big")).getByText("Needs more VRAM")).toBeTruthy()
    expect(within(card("Big")).getByText(/16 GB VRAM/)).toBeTruthy()
    expect(within(card("Unknown")).queryByText(/your GPU|more VRAM/)).toBeNull()

    // VRAM unknown: requirement text stays, badges go.
    rerender(<BlueprintPickerDialog {...props} />)
    expect(screen.queryByText("Fits your GPU")).toBeNull()
    expect(screen.queryByText("Needs more VRAM")).toBeNull()
    expect(within(card("Small")).getByText(/8 GB VRAM/)).toBeTruthy()
  })
})

describe("BlueprintPickerDialog accessibility", () => {
  const twoCards = (onSelect = vi.fn()) => (
    <BlueprintPickerDialog
      open
      onOpenChange={() => {}}
      blueprints={[
        bp({
          id: "alpha",
          name: "Alpha",
          thumbnailPath: "/t.png",
          requiresHfToken: true,
        }),
        bp({ id: "beta", name: "Beta", modelsReady: 2, modelCount: 2 }),
      ]}
      selectedId={null}
      installingId={null}
      sizesProbing={false}
      onSelect={onSelect}
      onInstall={() => {}}
      onUninstall={() => {}}
    />
  )

  it("gives each card only named buttons, no nameless picture button", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    render(twoCards(onSelect))
    const card = screen
      .getByRole("heading", { level: 4, name: /Alpha/ })
      .closest("article")!
    const buttons = within(card).getAllByRole("button")
    expect(buttons.map((b) => b.textContent)).toEqual(["Select", "Install"])
    for (const button of buttons) expect(button).toHaveAccessibleName()

    // The picture stays a mouse shortcut for Select, out of the accessibility tree.
    const picture = card.querySelector("img")!
    expect(picture.closest("[aria-hidden]")).not.toBeNull()
    await user.click(picture)
    expect(onSelect).toHaveBeenCalledWith("alpha")
  })

  it("has no axe violations", async () => {
    render(twoCards())
    await expectNoAxeViolations()
  })
})
