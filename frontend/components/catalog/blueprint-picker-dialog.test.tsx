import { describe, expect, it, vi } from "vitest"
import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import type { Blueprint } from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    packThumbnailSrc: (p: string) => `asset://${p}`,
    openExternalUrl: vi.fn(async () => {}),
  })
})

import { openExternalUrl } from "@/lib/host"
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
  /** Four cards: Mine and Official installed, one half-installed, one fresh. */
  const catalog = () => [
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

  function renderCatalog(
    props: Partial<Parameters<typeof BlueprintPickerDialog>[0]> = {}
  ) {
    render(
      <BlueprintPickerDialog
        open
        onOpenChange={() => {}}
        blueprints={catalog()}
        selectedId={null}
        installingId={null}
        sizesProbing={false}
        onSelect={() => {}}
        onInstall={() => {}}
        onUninstall={() => {}}
        {...props}
      />
    )
  }

  const card = (name: RegExp) =>
    screen.getByRole("heading", { level: 4, name }).closest("article")!
  /** The group heading a card is listed under. */
  const groupOf = (name: RegExp) =>
    card(name).closest("section")!.querySelector("h3")!.textContent

  it("lists installed Blueprints apart from the ones still to install, each with its origin", () => {
    renderCatalog()
    expect(groupOf(/Mine BP/)).toBe("Installed")
    expect(groupOf(/^Installed$/)).toBe("Installed")
    expect(groupOf(/Partial/)).toBe("Not installed")
    expect(groupOf(/Fresh/)).toBe("Not installed")

    expect(within(card(/Mine BP/)).getByText("Mine")).toBeInTheDocument()
    expect(
      within(card(/^Installed$/)).getByText("Official")
    ).toBeInTheDocument()
    expect(within(card(/Fresh/)).getByText("No description.")).toBeTruthy()
  })

  it("shows which Blueprint is downloading or queued, and sizes still being checked", () => {
    renderCatalog({
      installingId: "part",
      queuedIds: ["fresh"],
      sizesProbing: true,
    })
    expect(within(card(/Partial/)).getByText("Downloading")).toBeTruthy()
    expect(within(card(/Fresh/)).queryByText("Downloading")).toBeNull()
    expect(within(card(/Fresh/)).getByText("Queued")).toBeTruthy()
    // Only cards whose total size is still unknown wait on the size check.
    expect(within(card(/Mine BP/)).getByText(/checking size/)).toBeTruthy()
    expect(within(card(/Partial/)).queryByText(/checking size/)).toBeNull()
  })

  it("search narrows the cards, says when nothing matches, and Select picks the card found", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onOpenChange = vi.fn()
    renderCatalog({ selectedId: "inst", onSelect, onOpenChange })
    const search = screen.getByRole("textbox", { name: "Search blueprints" })

    await user.type(search, "zzzz-no-match")
    expect(screen.getByText(/No blueprints match/)).toBeTruthy()
    expect(screen.queryAllByRole("article")).toHaveLength(0)

    await user.clear(search)
    await user.type(search, "Mine")
    expect(
      screen.getAllByRole("heading", { level: 4 }).map((h) => h.textContent)
    ).toEqual(["Mine BP"])

    await user.click(screen.getByRole("button", { name: /^Select$/i }))
    expect(onSelect).toHaveBeenCalledWith("mine")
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

  it("shows each Official Blueprint's license, badging any that isn't plainly commercial-OK", async () => {
    const user = userEvent.setup()
    const license = (
      commercialUse: "yes" | "no" | "revenueCap",
      name: string
    ) => ({
      name,
      url: `https://example.com/${name}`,
      commercialUse,
      terms: `${name} terms.`,
    })
    render(
      <BlueprintPickerDialog
        open
        onOpenChange={() => {}}
        blueprints={[
          bp({
            id: "open",
            name: "Open",
            license: license("yes", "Apache-2.0"),
          }),
          bp({ id: "nc", name: "NC", license: license("no", "NC License") }),
          bp({
            id: "cap",
            name: "Cap",
            license: license("revenueCap", "Cap License"),
          }),
          bp({ id: "mine", name: "Mine", source: "mine", license: null }),
        ]}
        selectedId={null}
        installingId={null}
        sizesProbing={false}
        onSelect={() => {}}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    const card = (name: string) =>
      screen.getByRole("heading", { name }).closest("article")!

    expect(within(card("Open")).getByText(/Apache-2.0 terms/)).toBeTruthy()
    expect(within(card("Open")).queryByText("Non-commercial")).toBeNull()
    expect(within(card("NC")).getByText("Non-commercial")).toBeTruthy()
    expect(within(card("Cap")).getByText("Revenue cap")).toBeTruthy()
    expect(within(card("Mine")).queryByText(/terms/)).toBeNull()

    await user.click(
      within(card("NC")).getByRole("button", {
        name: "Open the NC License license",
      })
    )
    expect(vi.mocked(openExternalUrl)).toHaveBeenCalledWith(
      "https://example.com/NC License"
    )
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
