/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const handleSave = vi.fn(async () => {})
const convertUnknownArch = vi.fn()
const formState = {
  busy: false,
  loadingEdit: false,
  editing: true,
  footerStatus: "ready",
  unknownArch: null as string | null,
  convertedFrom: null as string | null,
}

vi.mock("./use-recipe-blueprint-form", () => ({
  useRecipeBlueprintForm: () => ({
    ...formState,
    thumbnailPath: null,
    pendingThumb: null,
    setPendingThumb: vi.fn(),
    setThumbnailPath: vi.fn(),
    name: "N",
    setName: vi.fn(),
    id: "n",
    setIdTouched: vi.fn(),
    setIdManual: vi.fn(),
    archId: "z-image",
    applyArch: vi.fn(),
    convertUnknownArch,
    description: "",
    setDescription: vi.fn(),
    arch: {
      slots: [],
      label: "Z",
      usesGuidance: false,
      capabilities: { negative: false },
    },
    models: [],
    updateModelUrl: vi.fn(),
    resolveModelRow: vi.fn(),
    sampler: "euler",
    setSampler: vi.fn(),
    scheduler: "normal",
    setScheduler: vi.fn(),
    steps: 8,
    setSteps: vi.fn(),
    cfg: 1,
    setCfg: vi.fn(),
    guidance: 3,
    setGuidance: vi.fn(),
    allowNegative: false,
    setAllowNegative: vi.fn(),
    handleSave,
  }),
}))
vi.mock("./recipe-identity-section", () => ({
  RecipeIdentitySection: () => <div>identity</div>,
}))
vi.mock("./recipe-models-section", () => ({
  RecipeModelsSection: () => <div>models</div>,
}))
vi.mock("./recipe-defaults-section", () => ({
  RecipeDefaultsSection: () => <div>defaults</div>,
}))

import { RecipeBlueprintForm } from "./recipe-blueprint-form"

describe("RecipeBlueprintForm", () => {
  it("an edited Blueprint offers Delete and Save changes, and both act", async () => {
    Object.assign(formState, { busy: false, loadingEdit: false, editing: true })
    const onDelete = vi.fn()
    render(
      <RecipeBlueprintForm
        onSaved={vi.fn()}
        editBlueprintId="bp1"
        onDelete={onDelete}
      />
    )
    expect(screen.getByText(/Editing/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    expect(onDelete).toHaveBeenCalled()
    await userEvent.click(screen.getByRole("button", { name: /Save changes/i }))
    expect(handleSave).toHaveBeenCalled()
  })

  it("while loading or saving it says so and Save can't be pressed again", () => {
    Object.assign(formState, { busy: true, loadingEdit: true, editing: false })
    render(<RecipeBlueprintForm onSaved={vi.fn()} />)
    expect(screen.getByText("Loading blueprint…")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Saving…" })).toBeDisabled()
  })

  it("a new Blueprint's button says Save blueprint", () => {
    Object.assign(formState, {
      busy: false,
      loadingEdit: false,
      editing: false,
    })
    render(<RecipeBlueprintForm onSaved={vi.fn()} />)
    expect(
      screen.getByRole("button", { name: "Save blueprint" })
    ).toBeInTheDocument()
  })

  it("shows an unknown arch as a read-only warning, with Save off and Delete on", async () => {
    Object.assign(formState, {
      busy: false,
      loadingEdit: false,
      editing: true,
      unknownArch: "hidream",
    })
    const onDelete = vi.fn()
    render(
      <RecipeBlueprintForm
        onSaved={vi.fn()}
        editBlueprintId="bp1"
        onDelete={onDelete}
      />
    )
    expect(screen.getByText("Unknown model family")).toBeInTheDocument()
    expect(screen.getByText(/"hidream"/)).toBeInTheDocument()
    // No Z-Image slots or defaults standing in for the unknown family.
    expect(screen.queryByText("identity")).not.toBeInTheDocument()
    expect(screen.queryByText("models")).not.toBeInTheDocument()
    expect(screen.queryByText("defaults")).not.toBeInTheDocument()
    expect(screen.getByRole("button", { name: /Save changes/i })).toBeDisabled()
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    expect(onDelete).toHaveBeenCalled()
    formState.unknownArch = null
  })

  it("offers converting an unknown arch to a picked family", async () => {
    const user = userEvent.setup()
    Object.assign(formState, { editing: true, unknownArch: "hidream" })
    render(<RecipeBlueprintForm onSaved={vi.fn()} editBlueprintId="bp1" />)
    await user.click(screen.getByRole("combobox", { name: "Convert to" }))
    await user.click(await screen.findByRole("option", { name: "SDXL" }))
    await user.click(screen.getByRole("button", { name: "Convert…" }))
    await user.click(await screen.findByRole("button", { name: "Convert" }))
    expect(convertUnknownArch).toHaveBeenCalledWith("sdxl")
    formState.unknownArch = null
  })

  it("after a conversion shows the form, says what it came from, and lets Save write it", () => {
    Object.assign(formState, {
      editing: true,
      unknownArch: null,
      convertedFrom: "hidream",
    })
    render(<RecipeBlueprintForm onSaved={vi.fn()} editBlueprintId="bp1" />)
    expect(screen.getByText("Converting to Z")).toBeInTheDocument()
    expect(screen.getByText(/saved with "hidream"/)).toBeInTheDocument()
    expect(screen.getByText("identity")).toBeInTheDocument()
    expect(screen.getByRole("button", { name: /Save changes/i })).toBeEnabled()
    formState.convertedFrom = null
  })
})
