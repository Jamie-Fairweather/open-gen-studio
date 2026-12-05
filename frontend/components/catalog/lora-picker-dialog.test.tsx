import { describe, expect, it, vi } from "vitest"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import {
  listBrokenLoras,
  openExternalUrl,
  type LoraPack,
  type LoraVariantInfo,
} from "@/lib/host"
import { expectNoAxeViolations } from "@/test/axe"
import { makeLicense } from "@/test/fixtures"

vi.mock("@/lib/host", async () => {
  const { createHostMock } = await import("@/test/mocks/host")
  return createHostMock({
    packThumbnailSrc: (p: string) => `asset://${p}`,
    openExternalUrl: vi.fn(async () => {}),
  })
})

import { LoraPickerDialog } from "./lora-picker-dialog"

function pack(partial: Partial<LoraPack>): LoraPack {
  return {
    id: "l1",
    name: "Pack",
    description: "desc",
    source: "official",
    triggerWords: ["trig"],
    defaultStrength: 1,
    strengthMin: 0,
    strengthMax: 2,
    arches: ["flux"],
    variants: [
      {
        arch: "flux",
        filename: "f.safetensors",
        path: "/f",
        url: "u",
        ready: false,
        triggerWords: [],
        license: null,
      },
    ],
    variantsReady: 0,
    variantCount: 1,
    thumbnailPath: null,
    ...partial,
  }
}

describe("LoraPickerDialog", () => {
  it("filters by arch/search and install/select flows", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onInstall = vi.fn()
    const onOpenChange = vi.fn()
    const packs = [
      pack({
        id: "mine",
        name: "Mine Lora",
        source: "mine",
        thumbnailPath: "/t.png",
        variants: [
          {
            arch: "flux",
            filename: "m.safetensors",
            path: "/m",
            url: "u",
            ready: true,
            triggerWords: [],
            license: null,
          },
        ],
        variantsReady: 1,
      }),
      pack({ id: "avail", name: "Avail", description: "" }),
      pack({
        id: "many",
        name: "Many",
        arches: ["a", "b", "c", "d"],
        variants: [
          {
            arch: "flux",
            filename: "x",
            path: "",
            url: "",
            ready: false,
            triggerWords: [],
            license: null,
          },
        ],
      }),
      pack({
        id: "sd",
        name: "SD Only",
        arches: ["sdxl"],
        variants: [
          {
            arch: "sdxl",
            filename: "s",
            path: "",
            url: "",
            ready: false,
            triggerWords: [],
            license: null,
          },
        ],
      }),
    ]

    render(
      <LoraPickerDialog
        open
        onOpenChange={onOpenChange}
        packs={packs}
        arch="flux"
        selectedIds={["mine"]}
        installingKey="avail:flux"
        queuedKeys={["many:flux"]}
        onSelect={onSelect}
        onInstall={onInstall}
        onUninstall={() => {}}
      />
    )
    expect(screen.getByText(/LoRA packs for Flux.1./)).toBeTruthy()
    expect(
      screen.getByRole("heading", { level: 3, name: "Installed" })
    ).toBeTruthy()
    expect(
      screen.getByRole("heading", { level: 3, name: "Not installed" })
    ).toBeTruthy()
    expect(screen.getByText("In stack")).toBeTruthy()
    expect(screen.getByText("Downloading")).toBeTruthy()
    expect(screen.getByText("Queued")).toBeTruthy()

    await user.type(
      screen.getByRole("textbox", { name: "Search LoRAs" }),
      "nope-xxx"
    )
    expect(screen.getByText(/No LoRA packs for Flux.1/)).toBeTruthy()
    await user.clear(screen.getByRole("textbox", { name: "Search LoRAs" }))
    await user.type(
      screen.getByRole("textbox", { name: "Search LoRAs" }),
      "Avail"
    )
    await user.click(screen.getByRole("button", { name: /^Add$/i }))
    expect(onSelect).toHaveBeenCalledWith("avail")
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it("selects mine and official ready closing dialog", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onOpenChange = vi.fn()
    const packs = [
      pack({
        id: "mine2",
        name: "My Ready",
        source: "mine",
        variants: [
          {
            arch: "flux",
            filename: "m",
            path: "/m",
            url: "u",
            ready: true,
            triggerWords: [],
            license: null,
          },
        ],
        variantsReady: 1,
      }),
      pack({
        id: "ready2",
        name: "Off Ready",
        variants: [
          {
            arch: "flux",
            filename: "r",
            path: "/r",
            url: "u",
            ready: true,
            triggerWords: [],
            license: null,
          },
        ],
        variantsReady: 1,
      }),
    ]
    const { rerender } = render(
      <LoraPickerDialog
        open
        onOpenChange={onOpenChange}
        packs={packs}
        arch="flux"
        onSelect={onSelect}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    // Installed Official "Add" (second Add when Mine + Official are both ready)
    await user.click(screen.getAllByRole("button", { name: /^Add$/i })[1]!)
    expect(onSelect).toHaveBeenCalledWith("ready2")
    expect(onOpenChange).toHaveBeenCalledWith(false)

    onSelect.mockClear()
    onOpenChange.mockClear()
    rerender(
      <LoraPickerDialog
        open
        onOpenChange={onOpenChange}
        packs={[packs[0]!]}
        arch="flux"
        onSelect={onSelect}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    await user.click(screen.getByRole("button", { name: /^Add$/i }))
    expect(onSelect).toHaveBeenCalledWith("mine2")
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it("no arch mode and install/uninstall flows", async () => {
    const user = userEvent.setup()
    const onInstall = vi.fn()
    const onUninstall = vi.fn()
    render(
      <LoraPickerDialog
        open
        onOpenChange={() => {}}
        packs={[
          pack({
            id: "r",
            name: "ReadyPack",
            variants: [
              {
                arch: "flux",
                filename: "f",
                path: "/f",
                url: "u",
                ready: true,
                triggerWords: [],
                license: null,
              },
            ],
            variantsReady: 1,
          }),
          pack({ id: "i", name: "InstallMe", description: "" }),
        ]}
        onSelect={() => {}}
        onInstall={onInstall}
        onUninstall={onUninstall}
      />
    )
    expect(screen.getByText(/LoRA packs steer the style/)).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(onInstall).toHaveBeenCalledWith("i", "flux")
    await user.click(screen.getByRole("button", { name: /^Uninstall$/i }))
    expect(screen.getByText(/Uninstall LoRA\?/)).toBeTruthy()
    await user.click(
      screen.getAllByRole("button", { name: /^Uninstall$/i }).at(-1)!
    )
    expect(onUninstall).toHaveBeenCalledWith("r", "flux")

    await user.type(
      screen.getByRole("textbox", { name: "Search LoRAs" }),
      "zzz"
    )
    expect(screen.getByText(/No LoRA packs match/)).toBeTruthy()
  })

  it("a LoRA made for many model families shows how many, and its trigger words", () => {
    render(
      <LoraPickerDialog
        open
        onOpenChange={() => {}}
        packs={[
          pack({
            id: "wide",
            name: "Wide",
            description: "",
            triggerWords: ["style"],
            arches: ["a", "b", "c", "d", "e"],
            variants: [
              {
                arch: "flux",
                filename: "f.safetensors",
                path: "",
                url: "",
                ready: false,
                triggerWords: [],
                license: null,
              },
            ],
          }),
        ]}
        onSelect={() => {}}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    expect(screen.getByText("5 model families")).toBeTruthy()
    expect(screen.getByText(/Trigger: style/)).toBeTruthy()
  })

  it("names model families on LoRA cards, never the raw ids", () => {
    const file = (arch: string) => ({
      arch,
      filename: "style.safetensors",
      path: "",
      url: "",
      ready: false,
      triggerWords: [],
      license: null,
    })
    const view = render(
      <LoraPickerDialog
        open
        onOpenChange={() => {}}
        packs={[
          pack({
            id: "zi",
            name: "Zi",
            arches: ["z-image", "sdxl"],
            variants: [file("z-image"), file("sdxl")],
          }),
        ]}
        onSelect={() => {}}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    expect(screen.getByText("Z-Image, SDXL")).toBeTruthy()
    expect(screen.queryByText(/z-image/)).toBeNull()

    // Opened for a Pony model: the SDXL file it loads is named, not `sdxl`.
    view.rerender(
      <LoraPickerDialog
        open
        onOpenChange={() => {}}
        arch="pony"
        packs={[
          pack({
            id: "sd",
            name: "Sd",
            arches: ["sdxl"],
            variants: [file("sdxl")],
          }),
        ]}
        onSelect={() => {}}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    expect(screen.getByText("SDXL")).toBeTruthy()
    expect(screen.getByText(/LoRA packs for Pony\./)).toBeTruthy()
    expect(screen.queryByText(/\bsdxl\b|\bpony\b/)).toBeNull()
  })

  it("shows the trigger word of the open arch's variant", () => {
    const variant = (arch: string, triggerWords: string[]) => ({
      arch,
      filename: `${arch}.safetensors`,
      path: "",
      url: "",
      ready: false,
      triggerWords,
      license: null,
    })
    const packs = [
      pack({
        id: "cine",
        name: "Cine",
        description: "",
        triggerWords: ["pack_word"],
        arches: ["flux", "krea2"],
        variants: [variant("flux", []), variant("krea2", ["zy_cinematic"])],
      }),
    ]
    const props = {
      open: true,
      onOpenChange: () => {},
      packs,
      onSelect: () => {},
      onInstall: () => {},
      onUninstall: () => {},
    }
    const view = render(<LoraPickerDialog {...props} arch="krea2" />)
    expect(screen.getByText("Trigger: zy_cinematic")).toBeTruthy()
    view.rerender(<LoraPickerDialog {...props} arch="flux" />)
    expect(screen.getByText("Trigger: pack_word")).toBeTruthy()
    expect(screen.queryByText(/zy_cinematic/)).toBeNull()
  })

  it("uses first variant when arch is unset and pack has no ready variant", () => {
    render(
      <LoraPickerDialog
        open
        onOpenChange={() => {}}
        packs={[
          pack({
            id: "bare",
            name: "Bare",
            description: "LoRA pack",
            triggerWords: [],
            variants: [],
            variantCount: 0,
            variantsReady: 0,
          }),
        ]}
        onSelect={() => {}}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    expect(screen.getByText("Bare")).toBeTruthy()
  })

  it("with no arch, install, readiness and Downloading/Queued all use the same variant", async () => {
    const user = userEvent.setup()
    const onInstall = vi.fn()
    const variant = (arch: string, ready: boolean) => ({
      arch,
      filename: `${arch}.safetensors`,
      path: "",
      url: "u",
      ready,
      triggerWords: [],
      license: null,
    })
    // `arches` lists sdxl first, but the first variant (the one shown) is flux.
    const mixed = (id: string, name: string) =>
      pack({
        id,
        name,
        description: "",
        arches: ["sdxl", "flux"],
        variants: [variant("flux", false), variant("sdxl", true)],
        variantsReady: 1,
        variantCount: 2,
      })
    const props = {
      open: true,
      onOpenChange: () => {},
      onSelect: () => {},
      onInstall,
      onUninstall: () => {},
    }

    const view = render(
      <LoraPickerDialog {...props} packs={[mixed("a", "Alpha")]} />
    )
    // The flux file is not installed, so the card is not installed either.
    expect(
      screen.queryByRole("heading", { level: 3, name: "Installed" })
    ).toBeNull()
    await user.click(screen.getByRole("button", { name: /^Install$/i }))
    expect(onInstall).toHaveBeenCalledWith("a", "flux")

    view.rerender(
      <LoraPickerDialog
        {...props}
        packs={[mixed("a", "Alpha"), mixed("b", "Beta")]}
        installingKey="a:flux"
        queuedKeys={["b:flux"]}
      />
    )
    expect(screen.getByText("Downloading")).toBeTruthy()
    expect(screen.getByText("Queued")).toBeTruthy()
    expect(screen.queryByRole("button", { name: /^Install$/i })).toBeNull()

    // Keys for another variant (or the old `id:null`) do not count.
    view.rerender(
      <LoraPickerDialog
        {...props}
        packs={[mixed("a", "Alpha")]}
        installingKey="a:null"
        queuedKeys={["a:sdxl"]}
      />
    )
    expect(screen.queryByText("Downloading")).toBeNull()
    expect(screen.queryByText("Queued")).toBeNull()
  })

  it("lists Mine and Official packs that share an id as two cards", async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    render(
      <LoraPickerDialog
        open
        onOpenChange={() => {}}
        packs={[
          pack({ id: "detail", name: "Detail", source: "mine" }),
          pack({ id: "official@detail", name: "Detail", source: "official" }),
        ]}
        arch="flux"
        selectedIds={["official@detail"]}
        onSelect={onSelect}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    expect(screen.getAllByText("Detail")).toHaveLength(2)
    expect(screen.getByText("Mine")).toBeTruthy()
    expect(screen.getByText("Official")).toBeTruthy()
    // Only the Official copy is on the stack; adding the other picks the Mine id.
    expect(screen.getByText("In stack")).toBeTruthy()
    await user.click(screen.getByRole("button", { name: /^Add$/i }))
    expect(onSelect).toHaveBeenCalledWith("detail")
  })

  it("shows packs that can't load with the reason", async () => {
    const user = userEvent.setup()
    vi.mocked(listBrokenLoras).mockResolvedValue([
      {
        folder: "old-style",
        source: "mine",
        reason: "LoRA 'old-style': invalid manifest.json (expected value)",
      },
      {
        folder: "renamed",
        source: "official",
        reason: "LoRA manifest id 'old' does not match folder 'renamed'",
      },
    ])
    render(
      <LoraPickerDialog
        open
        onOpenChange={() => {}}
        packs={[]}
        arch="flux"
        onSelect={() => {}}
        onInstall={() => {}}
        onUninstall={() => {}}
      />
    )
    const section = await screen.findByRole("region", {
      name: "LoRA packs that can't load",
    })
    expect(screen.getByText(/No LoRA packs for Flux.1/)).toBeTruthy()
    expect(within(section).getByText("old-style")).toBeTruthy()
    expect(within(section).getByText(/invalid manifest.json/)).toBeTruthy()
    expect(within(section).getByText("Mine")).toBeTruthy()
    expect(within(section).getByText("renamed")).toBeTruthy()
    expect(within(section).getByText("Official")).toBeTruthy()

    // Search narrows them like the cards.
    await user.type(
      screen.getByRole("textbox", { name: "Search LoRAs" }),
      "does not match"
    )
    expect(within(section).queryByText("old-style")).toBeNull()
    expect(within(section).getByText("renamed")).toBeTruthy()
    vi.mocked(listBrokenLoras).mockResolvedValue([])
  })

  it("asks for broken packs only while open, and again when the list reloads", async () => {
    vi.mocked(listBrokenLoras).mockClear()
    const props = {
      onOpenChange: () => {},
      onSelect: () => {},
      onInstall: () => {},
      onUninstall: () => {},
    }
    const view = render(<LoraPickerDialog {...props} open={false} packs={[]} />)
    expect(listBrokenLoras).not.toHaveBeenCalled()
    view.rerender(<LoraPickerDialog {...props} open packs={[]} />)
    await waitFor(() => expect(listBrokenLoras).toHaveBeenCalledTimes(1))
    view.rerender(
      <LoraPickerDialog {...props} open packs={[pack({ id: "new" })]} />
    )
    await waitFor(() => expect(listBrokenLoras).toHaveBeenCalledTimes(2))
    expect(
      screen.queryByRole("region", { name: "LoRA packs that can't load" })
    ).toBeNull()
  })
})

describe("LoraPickerDialog accessibility", () => {
  const twoCards = (onSelect = vi.fn()) => (
    <LoraPickerDialog
      open
      onOpenChange={() => {}}
      packs={[
        pack({ id: "alpha", name: "Alpha", thumbnailPath: "/t.png" }),
        pack({ id: "beta", name: "Beta" }),
      ]}
      arch="flux"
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
      .getByRole("heading", { level: 4, name: "Alpha" })
      .closest("article")!
    const buttons = within(card).getAllByRole("button")
    expect(buttons.map((b) => b.textContent)).toEqual(["Add", "Install"])
    for (const button of buttons) expect(button).toHaveAccessibleName()

    // The picture stays a mouse shortcut for Add, out of the accessibility tree.
    const picture = card.querySelector("img")!
    expect(picture.closest("[aria-hidden]")).not.toBeNull()
    await user.click(picture)
    expect(onSelect).toHaveBeenCalledWith("alpha")
  })

  it("has no axe violations", async () => {
    render(twoCards())
    await waitFor(() => expect(listBrokenLoras).toHaveBeenCalled())
    await expectNoAxeViolations()
  })
})

describe("LoraPickerDialog licenses", () => {
  const variant = (arch: string, license: LoraVariantInfo["license"]) => ({
    arch,
    filename: `${arch}.safetensors`,
    path: "loras",
    url: "u",
    ready: false,
    triggerWords: [],
    license,
  })
  const official = pack({
    id: "cine",
    name: "Cinematic",
    arches: ["flux", "z-image"],
    variants: [
      variant(
        "flux",
        makeLicense({
          name: "FLUX.1 [dev] Non-Commercial License",
          commercialUse: "no",
          terms: "Built on Flux.1 Dev.",
        })
      ),
      variant("z-image", makeLicense({ terms: "You may sell images." })),
    ],
  })
  const mine = pack({
    id: "mine",
    name: "Mine",
    source: "mine",
    arches: ["flux"],
    variants: [variant("flux", null)],
  })
  const picker = (arch: string) => (
    <LoraPickerDialog
      open
      onOpenChange={() => {}}
      arch={arch}
      packs={[official, mine]}
      onSelect={() => {}}
      onInstall={() => {}}
      onUninstall={() => {}}
    />
  )

  it("shows the license of the file the open arch installs, badged like a Blueprint", async () => {
    const user = userEvent.setup()
    const view = render(picker("flux"))
    const card = screen
      .getByRole("heading", { level: 4, name: "Cinematic" })
      .closest("article")!
    expect(within(card).getByText("Non-commercial")).toBeTruthy()
    expect(within(card).getByText(/Built on Flux\.1 Dev\./)).toBeTruthy()
    await user.click(
      within(card).getByRole("button", {
        name: "Open the FLUX.1 [dev] Non-Commercial License license",
      })
    )
    expect(openExternalUrl).toHaveBeenCalledWith(
      "https://www.apache.org/licenses/LICENSE-2.0"
    )

    // On Z-Image the same pack installs another file, under its own license.
    view.rerender(picker("z-image"))
    const zCard = screen
      .getByRole("heading", { level: 4, name: "Cinematic" })
      .closest("article")!
    expect(within(zCard).queryByText("Non-commercial")).toBeNull()
    expect(within(zCard).getByText(/You may sell images\./)).toBeTruthy()
  })

  it("shows no license on a Mine pack", () => {
    render(picker("flux"))
    const card = screen
      .getByRole("heading", { level: 4, name: "Mine" })
      .closest("article")!
    expect(within(card).queryByRole("button", { name: /license$/ })).toBeNull()
    expect(within(card).queryByText("Non-commercial")).toBeNull()
  })
})
