/** @vitest-environment jsdom */
import { createContext, useContext } from "react"
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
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
    model: "",
    models: [],
    onModelChange: vi.fn(),
    strength: 0.8,
    onStrengthChange: vi.fn(),
    onFile: vi.fn(),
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
        /No ControlNet models yet\. Put a ControlNet made for SDXL/
      )
    ).toBeInTheDocument()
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
})
