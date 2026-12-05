/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"
import { makeControlModel, makeLicense } from "@/test/fixtures"

vi.mock("@/components/ui/slider", () => ({
  Slider: ({
    onValueChange,
    "aria-label": label,
  }: {
    onValueChange?: (v: number[]) => void
    "aria-label"?: string
  }) => (
    <button type="button" onClick={() => onValueChange?.([0.9])}>
      {label}
    </button>
  ),
}))

import {
  StyleReferenceControls,
  type StyleReferenceControlsProps,
} from "./style-reference-controls"

const sdxlRow = makeControlModel({
  id: "style-ipadapter-sdxl",
  name: "IP-Adapter Plus (SDXL)",
  description: "Style reference for SDXL",
  kind: "styleReference",
  family: null,
  controlTypes: [],
  styleReference: "ipAdapterSdxl",
  filename: null,
})

function props(
  over: Partial<StyleReferenceControlsProps> = {}
): StyleReferenceControlsProps {
  return {
    arch: "sdxl",
    imageSrc: null,
    strength: 0.6,
    onStrengthChange: vi.fn(),
    onFile: vi.fn(),
    onPasteImage: vi.fn(),
    onClear: vi.fn(),
    catalog: [sdxlRow],
    busyIds: [],
    onInstallModel: vi.fn(),
    onLoadCatalog: vi.fn(),
    ...over,
  }
}

describe("StyleReferenceControls", () => {
  it("adds a picture when there is none", async () => {
    const p = props()
    const { container } = render(<StyleReferenceControls {...p} />)
    const input = screen.getByLabelText("Style reference picture")
    expect(input).toHaveAttribute("accept", "image/png,image/jpeg,image/webp")
    expect(
      screen.getByRole("button", { name: "Add a picture" })
    ).toBeInTheDocument()
    await userEvent.upload(
      input as HTMLInputElement,
      new File([new Uint8Array([1])], "look.png", { type: "image/png" })
    )
    expect(p.onFile).toHaveBeenCalledWith(expect.any(File))
    await expectNoAxeViolations(container)
  })

  it("sets the strength and downloads the models it needs", async () => {
    const p = props({ imageSrc: "asset://C:/gallery/look.png" })
    const { container } = render(<StyleReferenceControls {...p} />)
    expect(screen.getByAltText("Take the look of this")).toHaveAttribute(
      "src",
      "asset://C:/gallery/look.png"
    )
    expect(screen.getByText("60%")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Style strength" })
    )
    expect(p.onStrengthChange).toHaveBeenCalledWith(0.9)
    expect(
      screen.getByText("IP-Adapter needs its models before you Generate.")
    ).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("button", { name: "Download IP-Adapter Plus (SDXL)" })
    )
    expect(p.onInstallModel).toHaveBeenCalledWith("style-ipadapter-sdxl")
    await userEvent.click(screen.getByRole("button", { name: "Remove" }))
    expect(p.onClear).toHaveBeenCalled()
    await expectNoAxeViolations(container)
  })

  it("says what runs it once its models are in, and shows a download in progress", () => {
    const { rerender } = render(
      <StyleReferenceControls
        {...props({
          arch: "pony",
          imageSrc: "asset://a.png",
          catalog: [{ ...sdxlRow, ready: true }],
        })}
      />
    )
    expect(screen.getByText("Runs IP-Adapter.")).toBeInTheDocument()
    expect(screen.queryByRole("list")).not.toBeInTheDocument()
    rerender(
      <StyleReferenceControls
        {...props({
          imageSrc: "asset://a.png",
          busyIds: ["style-ipadapter-sdxl"],
        })}
      />
    )
    expect(
      screen.getByRole("button", { name: "Downloading IP-Adapter Plus (SDXL)" })
    ).toBeDisabled()
  })

  it("shows the style models' license on the download, and once installed", () => {
    const redux = makeControlModel({
      id: "style-flux-redux",
      name: "Flux Redux",
      kind: "styleReference",
      family: null,
      controlTypes: [],
      styleReference: "fluxRedux",
      filename: null,
      license: makeLicense({
        name: "FLUX.1 [dev] Non-Commercial License",
        commercialUse: "no",
        terms: "Non-commercial license for the model.",
      }),
    })
    const licenseLink = () =>
      screen.getAllByRole("button", {
        name: "Open the FLUX.1 [dev] Non-Commercial License license",
      })
    const { rerender } = render(
      <StyleReferenceControls
        {...props({
          arch: "flux",
          imageSrc: "asset://a.png",
          catalog: [redux],
        })}
      />
    )
    // Not installed: the Download row names it, badged like a Blueprint card.
    const row = screen.getByRole("list", { name: "Models to download" })
    expect(row).toHaveTextContent("Non-commercial")
    expect(licenseLink()).toHaveLength(1)
    rerender(
      <StyleReferenceControls
        {...props({
          arch: "flux",
          imageSrc: "asset://a.png",
          catalog: [{ ...redux, ready: true }],
        })}
      />
    )
    expect(screen.queryByRole("list")).not.toBeInTheDocument()
    expect(licenseLink()).toHaveLength(1)
    expect(screen.getByText("Non-commercial")).toBeInTheDocument()
  })

  it("lists the catalog the first time, only for an arch that takes one", () => {
    const onLoadCatalog = vi.fn()
    const { rerender } = render(
      <StyleReferenceControls {...props({ catalog: null, onLoadCatalog })} />
    )
    expect(onLoadCatalog).toHaveBeenCalledTimes(1)
    rerender(
      <StyleReferenceControls {...props({ catalog: [], onLoadCatalog })} />
    )
    expect(onLoadCatalog).toHaveBeenCalledTimes(1)
    const other = vi.fn()
    render(
      <StyleReferenceControls
        {...props({ arch: "z-image", catalog: null, onLoadCatalog: other })}
      />
    )
    expect(other).not.toHaveBeenCalled()
  })

  it("offers the IP-Adapter node's Uninstall while it is on disk, never on Flux", async () => {
    const onUninstall = vi.fn(async () => {})
    const node = {
      name: "IP-Adapter node",
      description: "Installs again with the next style reference.",
      onUninstall,
    }
    const { container, rerender } = render(
      <StyleReferenceControls {...props({ ipAdapterNode: node })} />
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Uninstall IP-Adapter node" })
    )
    await userEvent.click(
      await screen.findByRole("button", { name: "Uninstall" })
    )
    expect(onUninstall).toHaveBeenCalled()
    await expectNoAxeViolations(container)

    // Not installed: nothing to offer.
    rerender(<StyleReferenceControls {...props({ ipAdapterNode: null })} />)
    expect(
      screen.queryByRole("button", { name: "Uninstall IP-Adapter node" })
    ).toBeNull()
    // Flux Redux runs on ComfyUI's own nodes.
    rerender(
      <StyleReferenceControls
        {...props({ arch: "flux", ipAdapterNode: node })}
      />
    )
    expect(
      screen.queryByRole("button", { name: "Uninstall IP-Adapter node" })
    ).toBeNull()
  })

  it("offers Flux.1's two ways to run it, with the picked one's models", async () => {
    const reduxRow = makeControlModel({
      ...sdxlRow,
      id: "style-flux-redux",
      name: "Flux Redux",
      styleReference: "fluxRedux",
      ready: true,
    })
    const usoRow = makeControlModel({
      ...sdxlRow,
      id: "style-flux-uso",
      name: "USO",
      styleReference: "fluxUso",
    })
    const onMethodChange = vi.fn()
    const flux = props({
      arch: "flux",
      imageSrc: "asset://a.png",
      catalog: [reduxRow, usoRow],
      onMethodChange,
    })
    const { container, rerender } = render(<StyleReferenceControls {...flux} />)
    // Nothing picked: Redux, which is installed.
    expect(screen.getByText("Runs Flux Redux.")).toBeInTheDocument()
    await userEvent.click(
      screen.getByRole("combobox", { name: "Style reference model" })
    )
    await userEvent.click(await screen.findByRole("option", { name: "USO" }))
    expect(onMethodChange).toHaveBeenCalledWith("fluxUso")
    rerender(<StyleReferenceControls {...flux} method="fluxUso" />)
    expect(
      screen.getByText("USO needs its models before you Generate.")
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: /Download USO/ })
    ).toBeInTheDocument()
    await expectNoAxeViolations(container)

    // One way only: no picker; a pick from Flux.1 doesn't carry over.
    rerender(
      <StyleReferenceControls
        {...props({ imageSrc: "asset://a.png", method: "fluxUso" })}
      />
    )
    expect(
      screen.queryByRole("combobox", { name: "Style reference model" })
    ).toBeNull()
    expect(
      screen.getByText("IP-Adapter needs its models before you Generate.")
    ).toBeInTheDocument()
  })

  it("pastes a picture with Paste, or Ctrl+V while the frame has focus", async () => {
    const p = props()
    const { rerender } = render(<StyleReferenceControls {...p} />)
    await userEvent.click(screen.getByRole("button", { name: "Paste" }))
    expect(p.onPasteImage).toHaveBeenCalledTimes(1)
    // Ctrl+V on the focused Add button: taken here, not left to the page.
    const add = screen.getByRole("button", { name: "Add a picture" })
    add.focus()
    expect(fireEvent.paste(add)).toBe(false)
    expect(p.onPasteImage).toHaveBeenCalledTimes(2)

    // With a picture, Paste sits beside Change and Remove.
    rerender(<StyleReferenceControls {...p} imageSrc="asset://a.png" />)
    await userEvent.click(screen.getByRole("button", { name: "Paste" }))
    expect(p.onPasteImage).toHaveBeenCalledTimes(3)
    fireEvent.paste(screen.getByRole("button", { name: "Change" }))
    expect(p.onPasteImage).toHaveBeenCalledTimes(4)
  })

  it("takes no paste while disabled, or on an arch without a style reference", () => {
    const p = props({ imageSrc: "asset://a.png", disabled: true })
    const { rerender } = render(<StyleReferenceControls {...p} />)
    expect(screen.getByRole("button", { name: "Paste" })).toBeDisabled()
    expect(
      fireEvent.paste(screen.getByRole("button", { name: "Remove" }))
    ).toBe(true)

    // Like Upload, there is no Paste where the arch takes no style reference.
    rerender(<StyleReferenceControls {...p} arch="flux2" disabled={false} />)
    expect(screen.queryByRole("button", { name: "Paste" })).toBeNull()
    fireEvent.paste(screen.getByRole("button", { name: "Remove" }))
    expect(p.onPasteImage).not.toHaveBeenCalled()
  })

  it("says when the Blueprint's arch takes none, and still lets the picture go", async () => {
    const p = props({ arch: "flux2", imageSrc: "asset://a.png" })
    const { container } = render(<StyleReferenceControls {...p} />)
    expect(
      screen.getByText(/A style reference doesn't work with Flux\.2 models yet/)
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Remove" }))
    expect(p.onClear).toHaveBeenCalled()
    await expectNoAxeViolations(container)
    render(<StyleReferenceControls {...props({ arch: null })} />)
    expect(
      screen.getByText("Pick a Blueprint to use a style reference.")
    ).toBeInTheDocument()
  })
})
