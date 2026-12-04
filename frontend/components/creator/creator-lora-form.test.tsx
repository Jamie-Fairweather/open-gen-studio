/** @vitest-environment jsdom */
import { describe, expect, it, vi } from "vitest"
import { render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const handleSave = vi.fn(async () => {})
const formState = {
  busy: false,
  loadingEdit: false,
  expanding: false,
  editing: true,
}

vi.mock("./use-creator-lora-form", () => ({
  useCreatorLoraForm: () => ({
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
    variants: [],
    setVariants: vi.fn(),
    usedArches: new Set(),
    updateVariant: vi.fn(),
    fillFromCivitai: vi.fn(),
    handleSave,
  }),
}))
vi.mock("./creator-lora-identity-section", () => ({
  CreatorLoraIdentitySection: () => <div>id</div>,
}))
vi.mock("./creator-lora-variants-section", () => ({
  CreatorLoraVariantsSection: () => <div>vars</div>,
}))

import { CreatorLoraForm } from "./creator-lora-form"

/** Form state the hook reports; anything not given is idle and new. */
function setForm(patch: Partial<typeof formState>) {
  Object.assign(formState, {
    busy: false,
    loadingEdit: false,
    expanding: false,
    editing: false,
    ...patch,
  })
}

describe("CreatorLoraForm", () => {
  it("an edited LoRA shows where it lives, and Delete and Save changes act on it", async () => {
    setForm({ editing: true })
    const onDelete = vi.fn()
    render(
      <CreatorLoraForm editLoraId="l1" onSaved={vi.fn()} onDelete={onDelete} />
    )
    expect(screen.getByText(/Editing · My LoRAs\/l1/)).toBeInTheDocument()
    await userEvent.click(screen.getByRole("button", { name: "Delete" }))
    expect(onDelete).toHaveBeenCalled()
    await userEvent.click(screen.getByRole("button", { name: /Save changes/i }))
    expect(handleSave).toHaveBeenCalled()
  })

  it("a new LoRA shows the folder it will be saved to", () => {
    setForm({})
    render(<CreatorLoraForm onSaved={vi.fn()} />)
    expect(screen.getByText(/New · My LoRAs\/n/)).toBeInTheDocument()
  })

  it.each([
    [{ loadingEdit: true }, "Loading LoRA…"],
    [{ expanding: true }, "Reading CivitAI model…"],
  ] as const)("says what it is waiting for (%o)", (state, message) => {
    setForm(state)
    render(<CreatorLoraForm onSaved={vi.fn()} />)
    expect(screen.getByText(message)).toBeInTheDocument()
  })

  it("Save can't be pressed twice while a save is running", () => {
    setForm({ busy: true })
    render(<CreatorLoraForm onSaved={vi.fn()} />)
    expect(screen.getByRole("button", { name: "Saving…" })).toBeDisabled()
  })
})
