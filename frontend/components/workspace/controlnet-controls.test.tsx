/** @vitest-environment jsdom */
import { createContext, useContext } from "react"
import { describe, expect, it, vi } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { expectNoAxeViolations } from "@/test/axe"

type Item = { value: string; label: string }
type SelectState = {
  items: Item[]
  value: Item | null
  onValueChange: (item: Item | null) => void
}
const SelectContext = createContext<SelectState | null>(null)

// A native <select> stands in for the coss Select, named by its trigger.
vi.mock("@/components/ui/select", () => ({
  Select: ({
    children,
    ...state
  }: SelectState & { children?: React.ReactNode }) => (
    <SelectContext.Provider value={state}>{children}</SelectContext.Provider>
  ),
  SelectTrigger: ({ "aria-label": label }: { "aria-label"?: string }) => {
    const state = useContext(SelectContext)!
    return (
      <select
        aria-label={label}
        value={state.value?.value ?? ""}
        onChange={(e) =>
          state.onValueChange(
            state.items.find((i) => i.value === e.target.value) ?? null
          )
        }
      >
        <option value="" disabled>
          Pick
        </option>
        {state.items.map((item) => (
          <option key={item.value} value={item.value}>
            {item.label}
          </option>
        ))}
      </select>
    )
  },
  SelectValue: () => null,
  SelectPopup: () => null,
  SelectItem: () => null,
}))
vi.mock("@/components/ui/slider", () => ({
  Slider: ({
    onValueChange,
    "aria-label": label,
  }: {
    onValueChange?: (v: number[]) => void
    "aria-label"?: string
  }) => (
    <button type="button" onClick={() => onValueChange?.([1.25])}>
      {label}
    </button>
  ),
}))

import { makeControlModel, makeLicense } from "@/test/fixtures"
import {
  ControlNetControls,
  type ControlNetControlsProps,
} from "./controlnet-controls"

function png(name = "pose.png") {
  return new File([new Uint8Array([1])], name, { type: "image/png" })
}

function props(
  over: Partial<ControlNetControlsProps> = {}
): ControlNetControlsProps {
  return {
    arch: "sdxl",
    imageSrc: null,
    controlType: "canny",
    onControlTypeChange: vi.fn(),
    preprocess: false,
    onPreprocessChange: vi.fn(),
    catalog: [],
    busyIds: [],
    onInstallModel: vi.fn(),
    onLoadCatalog: vi.fn(),
    model: "",
    models: [],
    onModelChange: vi.fn(),
    strength: 0.8,
    onStrengthChange: vi.fn(),
    onFile: vi.fn(),
    onPasteImage: vi.fn(),
    onClear: vi.fn(),
    onRefreshModels: vi.fn(),
    onOpenModelsFolder: vi.fn(),
    ...over,
  }
}

describe("ControlNetControls", () => {
  it("adds a control image when there is none", async () => {
    const p = props()
    const { container } = render(<ControlNetControls {...p} />)
    const input = screen.getByLabelText("Control image")
    expect(input).toHaveAttribute("accept", "image/png,image/jpeg,image/webp")
    expect(
      screen.getByRole("button", { name: "Add a control image" })
    ).toBeInTheDocument()
    // Nothing to set until there is an image.
    expect(screen.queryByLabelText("The image shows")).not.toBeInTheDocument()

    await userEvent.upload(input as HTMLInputElement, png())
    expect(p.onFile).toHaveBeenCalledWith(expect.any(File))
    // Cleared, so picking the same file again still fires.
    expect((input as HTMLInputElement).value).toBe("")
    await expectNoAxeViolations(container)
  })

  it("sets what the image shows, the model and the strength", async () => {
    const p = props({
      imageSrc: "asset://C:/uploads/upload_1.png",
      controlType: "depth",
      model: "union.safetensors",
      models: ["depth.safetensors", "union.safetensors"],
    })
    const { container } = render(<ControlNetControls {...p} />)
    expect(screen.getByAltText("Steer with this")).toHaveAttribute(
      "src",
      "asset://C:/uploads/upload_1.png"
    )
    expect(screen.getByText(/near is light, far is dark/)).toBeInTheDocument()
    expect(screen.getByText("Use one made for SDXL.")).toBeInTheDocument()

    await userEvent.selectOptions(
      screen.getByLabelText("The image shows"),
      "pose"
    )
    expect(p.onControlTypeChange).toHaveBeenCalledWith("pose")
    await userEvent.selectOptions(
      screen.getByLabelText("ControlNet model"),
      "depth.safetensors"
    )
    expect(p.onModelChange).toHaveBeenCalledWith("depth.safetensors")
    await userEvent.click(
      screen.getByRole("button", { name: "ControlNet strength" })
    )
    expect(p.onStrengthChange).toHaveBeenCalledWith(1.25)

    await userEvent.click(
      screen.getByRole("button", { name: "Look for new ControlNet models" })
    )
    expect(p.onRefreshModels).toHaveBeenCalled()
    await userEvent.click(
      screen.getByRole("button", { name: "Open the models folder" })
    )
    expect(p.onOpenModelsFolder).toHaveBeenCalled()
    await userEvent.click(screen.getByRole("button", { name: "Remove" }))
    expect(p.onClear).toHaveBeenCalled()
    await expectNoAxeViolations(container)
  })

  it("offers the family's files and the user's own, never another family's", async () => {
    const p = props({
      imageSrc: "asset://a.png",
      catalog: [
        makeControlModel({ id: "sdxl-union-promax", ready: true }),
        makeControlModel({
          id: "sd15-canny",
          family: "sd15",
          filename: "sd15_canny.safetensors",
          ready: true,
        }),
      ],
      models: [
        "mine.safetensors",
        "sd15_canny.safetensors",
        "union.safetensors",
      ],
    })
    render(<ControlNetControls {...p} />)
    const picker = screen.getByLabelText("ControlNet model")
    const options = [...picker.querySelectorAll("option")]
      .filter((o) => o.value)
      .map((o) => o.textContent)
    expect(options).toEqual([
      "mine.safetensors (Your file)",
      "union.safetensors",
    ])
    // Nothing picked: the user's own file is picked by hand only.
    expect(picker).toHaveValue("")
    await userEvent.selectOptions(picker, "mine.safetensors")
    expect(p.onModelChange).toHaveBeenCalledWith("mine.safetensors")
  })

  it("says where models go when none is installed, naming the family", () => {
    // Pony runs SDXL ControlNets.
    render(
      <ControlNetControls
        {...props({ arch: "pony", imageSrc: "asset://a.png", models: [] })}
      />
    )
    expect(screen.queryByLabelText("ControlNet model")).not.toBeInTheDocument()
    expect(
      screen.getByText(
        /No ControlNet models yet\. Download one below, or put a ControlNet made for SDXL/
      )
    ).toBeInTheDocument()
  })

  it("offers the family's catalog models to download, the one that reads this type first", async () => {
    const onInstallModel = vi.fn()
    const catalog = [
      makeControlModel({
        id: "sd15-canny",
        name: "SD 1.5 Canny",
        family: "sd15",
        controlTypes: ["canny"],
      }),
      makeControlModel({
        id: "sdxl-canny",
        name: "SDXL Canny",
        family: "sdxl",
        controlTypes: ["canny"],
      }),
      makeControlModel({
        id: "sdxl-union",
        name: "SDXL Union",
        family: "sdxl",
        controlTypes: ["canny", "depth"],
      }),
      makeControlModel({
        id: "sdxl-done",
        name: "SDXL Done",
        family: "sdxl",
        controlTypes: ["pose"],
        ready: true,
      }),
      makeControlModel({
        id: "style-ipadapter-sdxl",
        name: "IP-Adapter Plus (SDXL)",
        kind: "styleReference",
        family: null,
        styleReference: "ipAdapterSdxl",
      }),
    ]
    const { container } = render(
      <ControlNetControls
        {...props({
          arch: "illustrious",
          imageSrc: "asset://a.png",
          controlType: "depth",
          models: ["mine.safetensors"],
          model: "mine.safetensors",
          catalog,
          busyIds: ["sdxl-canny"],
          onInstallModel,
        })}
      />
    )
    const list = screen.getByRole("list", { name: "Models to download" })
    // SDXL's only, installed and style rows left out, the depth reader first.
    expect(
      [...list.querySelectorAll("li p.truncate")].map((p) => p.textContent)
    ).toEqual(["SDXL Union", "SDXL Canny"])
    expect(
      screen.getByText(/SDXL Union reads this kind of image: download it below/)
    ).toBeInTheDocument()
    expect(
      screen.getByRole("button", { name: "Downloading SDXL Canny" })
    ).toBeDisabled()
    await userEvent.click(
      screen.getByRole("button", { name: "Download SDXL Union" })
    )
    expect(onInstallModel).toHaveBeenCalledWith("sdxl-union")
    await expectNoAxeViolations(container)
  })

  it("offers the preprocessors' Uninstall while they are on disk", async () => {
    const onUninstall = vi.fn(async () => {})
    const preprocessors = {
      name: "ControlNet preprocessors",
      description: "Installs again with the next photo.",
      onUninstall,
    }
    const { container, rerender } = render(
      <ControlNetControls {...props({ preprocessors })} />
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Uninstall ControlNet preprocessors" })
    )
    expect(
      await screen.findByText("Installs again with the next photo.")
    ).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Uninstall" }))
    expect(onUninstall).toHaveBeenCalled()
    await expectNoAxeViolations(container)

    // A disabled panel disables it too.
    rerender(
      <ControlNetControls {...props({ preprocessors, disabled: true })} />
    )
    expect(
      screen.getByRole("button", { name: "Uninstall ControlNet preprocessors" })
    ).toBeDisabled()

    rerender(<ControlNetControls {...props({ preprocessors: null })} />)
    expect(
      screen.queryByRole("button", {
        name: "Uninstall ControlNet preprocessors",
      })
    ).toBeNull()
  })

  it("Add a control image and Change both open the file picker", async () => {
    const click = vi.spyOn(HTMLInputElement.prototype, "click")
    const p = props()
    const { rerender } = render(<ControlNetControls {...p} />)
    await userEvent.click(
      screen.getByRole("button", { name: "Add a control image" })
    )
    expect(click).toHaveBeenCalledTimes(1)
    expect(click.mock.contexts[0]).toBe(screen.getByLabelText("Control image"))

    rerender(<ControlNetControls {...p} imageSrc="asset://a.png" />)
    await userEvent.click(screen.getByRole("button", { name: "Change" }))
    expect(click).toHaveBeenCalledTimes(2)
    click.mockRestore()
  })

  it("pastes a control image with Paste, or Ctrl+V while the frame has focus", async () => {
    const p = props()
    const { rerender } = render(<ControlNetControls {...p} />)
    await userEvent.click(screen.getByRole("button", { name: "Paste" }))
    expect(p.onPasteImage).toHaveBeenCalledTimes(1)
    // Ctrl+V on the focused Add button: taken here, not left to the page.
    const add = screen.getByRole("button", { name: "Add a control image" })
    add.focus()
    expect(fireEvent.paste(add)).toBe(false)
    expect(p.onPasteImage).toHaveBeenCalledTimes(2)

    // With an image, Paste sits beside Change and Remove, and Ctrl+V on any
    // of the frame's controls replaces it.
    rerender(<ControlNetControls {...p} imageSrc="asset://a.png" />)
    await userEvent.click(screen.getByRole("button", { name: "Paste" }))
    expect(p.onPasteImage).toHaveBeenCalledTimes(3)
    fireEvent.paste(screen.getByLabelText("The image shows"))
    expect(p.onPasteImage).toHaveBeenCalledTimes(4)
  })

  it("takes no paste while disabled, on an arch without ControlNet, or from a dialog it opened", async () => {
    const p = props({ imageSrc: "asset://a.png", disabled: true })
    const { rerender } = render(<ControlNetControls {...p} />)
    expect(screen.getByRole("button", { name: "Paste" })).toBeDisabled()
    expect(
      fireEvent.paste(screen.getByRole("button", { name: "Remove" }))
    ).toBe(true)

    // Like Upload, there is no Paste where the arch takes no ControlNet.
    rerender(<ControlNetControls {...p} arch="flux2" disabled={false} />)
    expect(screen.queryByRole("button", { name: "Paste" })).toBeNull()
    fireEvent.paste(screen.getByRole("button", { name: "Remove" }))

    // Ctrl+V in the Uninstall confirm (portalled out of the frame) is not for it.
    const preprocessors = {
      name: "ControlNet preprocessors",
      description: "Installs again with the next photo.",
      onUninstall: vi.fn(async () => {}),
    }
    rerender(
      <ControlNetControls
        {...p}
        disabled={false}
        preprocessors={preprocessors}
      />
    )
    await userEvent.click(
      screen.getByRole("button", { name: "Uninstall ControlNet preprocessors" })
    )
    fireEvent.paste(
      await screen.findByText("Installs again with the next photo.")
    )
    expect(p.onPasteImage).not.toHaveBeenCalled()
  })

  it("a file picker closed without a file changes nothing", () => {
    const p = props()
    render(<ControlNetControls {...p} />)
    fireEvent.change(screen.getByLabelText("Control image"), {
      target: { files: [] },
    })
    expect(p.onFile).not.toHaveBeenCalled()
  })

  it("shows the license of the picked catalog model, never of a file the user added", () => {
    const canny = makeControlModel({
      id: "flux-canny",
      name: "Flux.1 Canny",
      family: "flux",
      filename: "instantx-flux1-dev-controlnet-canny.safetensors",
      ready: true,
      license: makeLicense({
        name: "FLUX.1 [dev] Non-Commercial License",
        commercialUse: "no",
        terms: "Non-commercial license for the model.",
      }),
    })
    const { rerender } = render(
      <ControlNetControls
        {...props({
          arch: "flux",
          imageSrc: "asset://a.png",
          catalog: [canny],
          models: [canny.filename!, "mine.safetensors"],
          model: canny.filename!,
        })}
      />
    )
    expect(
      screen.getByRole("button", {
        name: "Open the FLUX.1 [dev] Non-Commercial License license",
      })
    ).toBeInTheDocument()
    expect(screen.getByText("Non-commercial")).toBeInTheDocument()
    rerender(
      <ControlNetControls
        {...props({
          arch: "flux",
          imageSrc: "asset://a.png",
          catalog: [canny],
          models: [canny.filename!, "mine.safetensors"],
          model: "mine.safetensors",
        })}
      />
    )
    expect(
      screen.queryByRole("button", { name: /license$/ })
    ).not.toBeInTheDocument()
  })

  it("says it is looking while the model list loads", () => {
    render(
      <ControlNetControls
        {...props({ imageSrc: "asset://a.png", models: null })}
      />
    )
    expect(
      screen.getByText("Looking for ControlNet models…")
    ).toBeInTheDocument()
    expect(screen.queryByLabelText("ControlNet model")).not.toBeInTheDocument()
  })

  it("lists the catalog the first time a ControlNet Blueprint shows", () => {
    const onLoadCatalog = vi.fn()
    const { rerender } = render(
      <ControlNetControls {...props({ catalog: null, onLoadCatalog })} />
    )
    expect(onLoadCatalog).toHaveBeenCalledTimes(1)
    rerender(<ControlNetControls {...props({ catalog: [], onLoadCatalog })} />)
    expect(onLoadCatalog).toHaveBeenCalledTimes(1)
  })

  it("offers to make a map from a photo only for depth, pose and line art", async () => {
    const onPreprocessChange = vi.fn()
    const { rerender, container } = render(
      <ControlNetControls
        {...props({
          imageSrc: "asset://a.png",
          controlType: "pose",
          onPreprocessChange,
        })}
      />
    )
    const toggle = screen.getByRole("switch", { name: "Make it from a photo" })
    expect(toggle).not.toBeChecked()
    expect(screen.getByText(/works out the pose first/)).toBeInTheDocument()
    await userEvent.click(toggle)
    expect(onPreprocessChange).toHaveBeenCalledWith(true, expect.anything())
    await expectNoAxeViolations(container)

    for (const controlType of ["canny", "tile"] as const) {
      rerender(
        <ControlNetControls
          {...props({
            imageSrc: "asset://a.png",
            controlType,
            preprocess: true,
          })}
        />
      )
      expect(
        screen.queryByRole("switch", { name: "Make it from a photo" })
      ).not.toBeInTheDocument()
    }
  })

  it("lists the models the first time, and only then", () => {
    const onRefreshModels = vi.fn()
    const { rerender } = render(
      <ControlNetControls {...props({ models: null, onRefreshModels })} />
    )
    expect(onRefreshModels).toHaveBeenCalledTimes(1)
    rerender(<ControlNetControls {...props({ models: [], onRefreshModels })} />)
    expect(onRefreshModels).toHaveBeenCalledTimes(1)
    // A Blueprint that takes none lists nothing.
    const other = vi.fn()
    render(
      <ControlNetControls
        {...props({ arch: "flux2", models: null, onRefreshModels: other })}
      />
    )
    expect(other).not.toHaveBeenCalled()
  })

  it("lists again for an arch whose ControlNets are in another folder", () => {
    const onRefreshModels = vi.fn()
    // SDXL's list, from `controlnet`, is not Z-Image's.
    const { rerender } = render(
      <ControlNetControls
        {...props({
          arch: "z-image",
          imageSrc: "asset://a.png",
          models: ["union.safetensors"],
          modelsDir: "controlnet",
          onRefreshModels,
        })}
      />
    )
    expect(onRefreshModels).toHaveBeenCalledTimes(1)
    expect(
      screen.getByText("Looking for ControlNet models…")
    ).toBeInTheDocument()
    rerender(
      <ControlNetControls
        {...props({
          arch: "z-image",
          imageSrc: "asset://a.png",
          models: [],
          modelsDir: "model_patches",
          onRefreshModels,
        })}
      />
    )
    expect(onRefreshModels).toHaveBeenCalledTimes(1)
    expect(
      screen.getByText(
        /put a ControlNet made for Z-Image in the model_patches folder/
      )
    ).toBeInTheDocument()
  })

  it("says when the Blueprint's arch takes no ControlNet, and still lets the image go", async () => {
    const p = props({ arch: "flux2", imageSrc: "asset://a.png" })
    const { container } = render(<ControlNetControls {...p} />)
    expect(
      screen.getByText(/ControlNet doesn't work with Flux\.2 models yet/)
    ).toBeInTheDocument()
    expect(screen.getByText(/SDXL/)).toBeInTheDocument()
    expect(screen.queryByLabelText("Control image")).not.toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Remove" }))
    expect(p.onClear).toHaveBeenCalled()
    await expectNoAxeViolations(container)

    render(<ControlNetControls {...props({ arch: null })} />)
    expect(
      screen.getByText("Pick a Blueprint to use ControlNet.")
    ).toBeInTheDocument()
  })

  it("says SD 3.5 takes no ControlNet and offers none to download, though old files remain", () => {
    // SD 3.5's catalog ControlNets are gone; a user's SD 3.5 Blueprint gets the
    // same message as any arch without one, even with an old file still on disk.
    const p = props({
      arch: "sd3.5",
      imageSrc: "asset://a.png",
      catalog: [makeControlModel()],
      models: ["sd3.5_large_controlnet_canny.safetensors"],
      model: "sd3.5_large_controlnet_canny.safetensors",
    })
    render(<ControlNetControls {...p} />)
    expect(
      screen.getByText(/ControlNet doesn't work with SD 3\.5 models yet/)
    ).toBeInTheDocument()
    expect(screen.queryByLabelText("Control image")).not.toBeInTheDocument()
    expect(
      screen.queryByRole("button", { name: /Download/ })
    ).not.toBeInTheDocument()
  })
})
