/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { useState, type ComponentProps } from "react"

vi.mock("@/lib/notify", async () => {
  const { createNotifyMock } = await import("@/test/mocks/notify")
  return createNotifyMock()
})
vi.mock("./refine-controls", () => ({ RefineControls: () => null }))
vi.mock("@/components/catalog", () => ({ LoraStack: () => null }))
vi.mock("./controlnet-controls", () => ({
  ControlNetControls: ({ arch }: { arch: string | null }) => (
    <p>ControlNet frame for {arch}</p>
  ),
}))
vi.mock("./style-reference-controls", () => ({
  StyleReferenceControls: ({ arch }: { arch: string | null }) => (
    <p>Style frame for {arch}</p>
  ),
}))

import { AdvancedControls } from "./advanced-controls"
import { notifySuccess } from "@/lib/notify"
import type { BlueprintControl } from "@/lib/host"
import { makeControl } from "@/test/fixtures"

// Shapes as Rust sends them for a turbo Blueprint (see `recipe::controls`).
const seed = makeControl({
  id: "seed",
  type: "number",
  label: "Seed (0 = random)",
  group: "core",
  default: 0,
  min: 0,
  max: Number.MAX_SAFE_INTEGER,
  step: 1,
  integer: true,
})
const steps = makeControl({
  id: "steps",
  type: "number",
  label: "Steps",
  group: "core",
  default: 8,
  min: 1,
  max: 16,
  step: 1,
  integer: true,
})
const cfg = makeControl({
  id: "cfg",
  type: "number",
  label: "CFG",
  group: "core",
  default: 1,
  min: 1,
  max: 10,
  step: 0.1,
  integer: false,
})
const guidance = makeControl({
  id: "guidance",
  type: "number",
  label: "Guidance",
  group: "core",
  default: 3.5,
  min: 1,
  max: 10,
  step: 0.1,
  integer: false,
})
const width = makeControl({
  id: "width",
  type: "number",
  label: "Width",
  group: "core",
  default: 1024,
  min: 64,
  max: 16384,
  step: 8,
  integer: true,
})

/** Renders the rail with real state, so typed values round-trip like in the app. */
function renderControls(
  controls: BlueprintControl[],
  initial: Record<string, unknown>,
  extra: Partial<ComponentProps<typeof AdvancedControls>> = {}
) {
  const seen: { values: Record<string, unknown> } = { values: initial }
  function Harness() {
    const [values, setValues] = useState(initial)
    seen.values = values
    return (
      <AdvancedControls
        controls={controls}
        controlValues={values}
        setControlValues={setValues}
        gallerySeed={42}
        supportsLoras={false}
        activeArch={null}
        loraPacks={[]}
        loraStack={[]}
        onLoraStackChange={vi.fn()}
        loraInstallingKey={null}
        loraQueuedKeys={[]}
        onOpenLoraLibrary={vi.fn()}
        onInstallLoraVariant={vi.fn()}
        showInstallHint={false}
        showRefine={false}
        upscaleEnabled={false}
        onUpscaleEnabledChange={vi.fn()}
        upscaleModelId=""
        onUpscaleModelIdChange={vi.fn()}
        usduEnabled={false}
        onUsduEnabledChange={vi.fn()}
        usduScale={2}
        onUsduScaleChange={vi.fn()}
        usduSteps={8}
        onUsduStepsChange={vi.fn()}
        usduDenoise={0.15}
        onUsduDenoiseChange={vi.fn()}
        upscaleModels={[]}
        usduReady={false}
        upscaleInstallingId={null}
        upscaleQueuedIds={[]}
        upscalePendingIds={[]}
        onInstallUpscaler={vi.fn()}
        onEnsureUsdu={vi.fn()}
        {...extra}
      />
    )
  }
  render(<Harness />)
  return seen
}

/**
 * The range input of the slider named `name`. Base UI hides the thumb in jsdom,
 * and hidden elements compute no name, so match the input's own aria-label.
 */
function sliderInput(name: string): HTMLInputElement {
  const input = screen
    .getAllByRole("slider", { hidden: true })
    .find((el) => el.getAttribute("aria-label") === name)
  if (!(input instanceof HTMLInputElement)) {
    throw new Error(`No slider named "${name}"`)
  }
  return input
}

describe("AdvancedControls number validation", () => {
  it("a click on the Seed caption focuses the input and keeps a pinned seed", async () => {
    const seen = renderControls([seed], { seed: 1234 })
    await userEvent.click(screen.getByText("Seed (0 = random)"))
    expect(seen.values.seed).toBe(1234)
    expect(screen.getByLabelText("Seed (0 = random)")).toHaveFocus()
    expect(screen.getByLabelText("Seed (0 = random)").tagName).toBe("INPUT")
  })

  it("the seed takes only non-negative whole numbers", async () => {
    const seen = renderControls([seed], { seed: 1234 })
    const input = screen.getByLabelText("Seed (0 = random)")

    // With min 0 the field refuses the minus sign outright.
    await userEvent.clear(input)
    await userEvent.type(input, "-5")
    await userEvent.tab()
    expect(seen.values.seed).toBe(5)
    expect(input).toHaveValue("5")

    await userEvent.clear(input)
    await userEvent.type(input, "12.7")
    await userEvent.tab()
    expect(seen.values.seed).toBe(13)
    expect(input).toHaveValue("13")
  })

  it("a free-text control keeps what is typed, named by its id when it has no label", async () => {
    const style = makeControl({
      id: "style",
      type: "text",
      label: "Style",
      default: "",
    })
    const bare = makeControl({ id: "bare_text", type: "text" })
    const seen = renderControls([style, bare], { style: "ink" })

    const styleInput = screen.getByRole("textbox", { name: "Style" })
    expect(styleInput).toHaveValue("ink")
    await userEvent.clear(styleInput)
    await userEvent.type(styleInput, "oil paint")
    expect(seen.values.style).toBe("oil paint")

    await userEvent.type(
      screen.getByRole("textbox", { name: "bare_text" }),
      "x"
    )
    expect(seen.values).toMatchObject({ style: "oil paint", bare_text: "x" })
  })

  it("clearing a number field restores its default, not 0", async () => {
    const seen = renderControls([seed, width], { seed: 77, width: 640 })
    const widthInput = screen.getByLabelText("Width")
    await userEvent.clear(widthInput)
    await userEvent.tab()
    expect(seen.values.width).toBe(1024)
    expect(widthInput).toHaveValue("1,024")

    const seedInput = screen.getByLabelText("Seed (0 = random)")
    await userEvent.clear(seedInput)
    await userEvent.tab()
    expect(seen.values.seed).toBe(0)
    expect(seedInput).toHaveValue("0")
  })

  it("a typed number past the range is clamped to it", async () => {
    const seen = renderControls([width], { width: 1024 })
    const input = screen.getByLabelText("Width")
    await userEvent.clear(input)
    await userEvent.type(input, "99999")
    await userEvent.tab()
    expect(seen.values.width).toBe(16384)
    await userEvent.clear(input)
    await userEvent.type(input, "10")
    await userEvent.tab()
    expect(seen.values.width).toBe(64)
  })

  it("sliders use the model's range and show what is stored", async () => {
    renderControls([steps, cfg], { steps: 30, cfg: 0.8 })
    const stepsSlider = sliderInput("Steps")
    expect(stepsSlider).toHaveAttribute("max", "16")
    expect(stepsSlider).toHaveAttribute("min", "1")
    // Out-of-range values display at the bound they are clamped to.
    expect(stepsSlider).toHaveValue("16")
    expect(screen.getByText("16")).toBeInTheDocument()
    const cfgSlider = sliderInput("CFG")
    expect(cfgSlider).toHaveAttribute("step", "0.1")
    expect(cfgSlider).toHaveAttribute("max", "10")
    expect(cfgSlider).toHaveValue("1")
  })

  it("a slider stores only in-range values", async () => {
    const seen = renderControls([steps], { steps: 16 })
    sliderInput("Steps").focus()
    await userEvent.keyboard("{ArrowRight}")
    expect(seen.values.steps).toBe(16)
    await userEvent.keyboard("{Home}")
    expect(seen.values.steps).toBe(1)
  })

  it("a slow model's slider reaches past its own default (Krea 2 RAW is 52 steps)", () => {
    // As Rust sends it for `krea2-raw`: twice the default, so 52 is not clamped.
    const slow = { ...steps, default: 52, max: 104 }
    const seen = renderControls([slow], { steps: 52 })
    const slider = sliderInput("Steps")
    expect(slider).toHaveAttribute("max", "104")
    expect(slider).toHaveValue("52")
    expect(seen.values.steps).toBe(52)
  })

  it("a sampling control without a range from Rust is a number field, not a slider", () => {
    const bare = makeControl({
      id: "steps",
      type: "number",
      label: "Steps",
      default: 52,
      integer: true,
    })
    renderControls([bare], { steps: 52 })
    expect(screen.queryAllByRole("slider", { hidden: true })).toHaveLength(0)
    expect(screen.getByText("More")).toBeInTheDocument()
    // No made-up cap: the Blueprint's own 52 stays.
    expect(screen.getByLabelText("Steps")).toHaveValue("52")
  })

  it("picks the sampler and scheduler from the ComfyUI lists, starting at the Blueprint's", async () => {
    const user = userEvent.setup()
    const sampler = makeControl({
      id: "sampler",
      type: "sampler",
      label: "Sampler",
      group: "core",
      default: "euler_ancestral",
    })
    const scheduler = makeControl({
      id: "scheduler",
      type: "scheduler",
      label: "Scheduler",
      group: "core",
      default: "karras",
    })
    const seen = renderControls([seed, steps, sampler, scheduler], {})
    // In Sampling, as pickers: never a free-text box under More.
    expect(screen.queryByText("More")).not.toBeInTheDocument()
    const samplerPick = screen.getByRole("combobox", { name: "Sampler" })
    expect(samplerPick).toHaveTextContent("Euler Ancestral")
    expect(
      screen.getByRole("combobox", { name: "Scheduler" })
    ).toHaveTextContent("Karras")

    await user.click(samplerPick)
    await user.click(await screen.findByRole("option", { name: "DPM++ 2M" }))
    expect(seen.values.sampler).toBe("dpmpp_2m")
    expect(samplerPick).toHaveTextContent("DPM++ 2M")
  })

  it("keeps a Blueprint's own sampler that the list lacks", () => {
    const custom = makeControl({
      id: "sampler",
      type: "sampler",
      label: "Sampler",
      group: "core",
      default: "my_custom_sampler",
    })
    renderControls([custom], {})
    expect(screen.getByRole("combobox", { name: "Sampler" })).toHaveTextContent(
      "My Custom Sampler"
    )
  })

  it("Flux guidance is a decimal slider in Sampling, not a whole-number box", () => {
    renderControls([seed, guidance], { guidance: 3.5 })
    const slider = sliderInput("Guidance")
    expect(slider).toHaveAttribute("step", "0.1")
    expect(screen.getByText("3.5")).toBeInTheDocument()
    expect(screen.queryByText("More")).not.toBeInTheDocument()
  })

  it("shows the ControlNet frame when it is given one, in place of the empty note", () => {
    renderControls([], {})
    expect(
      screen.getByText("No advanced controls for this blueprint.")
    ).toBeInTheDocument()
    expect(screen.queryByText(/ControlNet frame/)).not.toBeInTheDocument()

    renderControls(
      [],
      {},
      {
        controlNet: {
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
        },
      }
    )
    expect(screen.getByText("ControlNet frame for sdxl")).toBeInTheDocument()
    expect(
      screen.getAllByText("No advanced controls for this blueprint.")
    ).toHaveLength(1)
  })

  it("shows the style reference frame when it is given one, in place of the empty note", () => {
    renderControls(
      [],
      {},
      {
        styleReference: {
          arch: "flux",
          imageSrc: null,
          strength: 0.6,
          onStrengthChange: vi.fn(),
          onFile: vi.fn(),
          onPasteImage: vi.fn(),
          onClear: vi.fn(),
          catalog: null,
          busyIds: [],
          onInstallModel: vi.fn(),
          onLoadCatalog: vi.fn(),
        },
      }
    )
    expect(screen.getByText("Style frame for flux")).toBeInTheDocument()
    expect(
      screen.queryByText("No advanced controls for this blueprint.")
    ).not.toBeInTheDocument()
  })
})

describe("AdvancedControls seed buttons and notes", () => {
  it("Random seed sets the seed to 0, random each generate", async () => {
    const seen = renderControls([seed], { seed: 1234 })
    await userEvent.click(screen.getByLabelText("Random seed"))
    expect(seen.values.seed).toBe(0)
  })

  it("Use seed from selected image locks that image's seed and says so", async () => {
    const seen = renderControls([seed], { seed: 0 })
    await userEvent.click(screen.getByLabelText("Use seed from selected image"))
    expect(seen.values.seed).toBe(42)
    expect(notifySuccess).toHaveBeenCalledWith(
      "Seed locked",
      expect.stringContaining("Seed 42 is now locked")
    )
  })

  it("Use seed from selected image is off when no image is picked", () => {
    renderControls([seed], { seed: 1 }, { gallerySeed: null })
    expect(
      screen.getByLabelText("Use seed from selected image")
    ).toHaveAttribute("aria-disabled", "true")
  })

  it("says when the Blueprint's models are not installed yet", () => {
    renderControls([seed], { seed: 1 }, { showInstallHint: true })
    expect(screen.getByText(/Models not installed yet/i)).toBeInTheDocument()
  })
})
