/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { ARCHES } from "@/lib/creator-arches"

const setUserBlueprintThumbnail = vi.fn(async () => "/new.png")
const clearUserBlueprintThumbnail = vi.fn(async () => {})

vi.mock("@/lib/host", () => ({
  setUserBlueprintThumbnail: (
    ...a: Parameters<typeof setUserBlueprintThumbnail>
  ) => setUserBlueprintThumbnail(...a),
  clearUserBlueprintThumbnail: (
    ...a: Parameters<typeof clearUserBlueprintThumbnail>
  ) => clearUserBlueprintThumbnail(...a),
  packThumbnailSrc: (p: string) => `asset://${p}`,
}))
vi.mock("./creator-thumbnail-field", () => ({
  CreatorThumbnailField: ({
    onPick,
    onClear,
  }: {
    onPick: (p: {
      bytes: Uint8Array
      previewUrl: string
    }) => void | Promise<void>
    onClear: () => void | Promise<void>
  }) => (
    <div>
      <button
        type="button"
        onClick={() => {
          // Like the real field, which awaits it: the form's handler shows its own failure.
          Promise.resolve(
            onPick({ bytes: new Uint8Array([2]), previewUrl: "blob:n" })
          ).catch(() => {})
        }}
      >
        pick
      </button>
      <button
        type="button"
        onClick={() => {
          Promise.resolve(onClear()).catch(() => {})
        }}
      >
        clear
      </button>
    </div>
  ),
}))

import { RecipeIdentitySection } from "./recipe-identity-section"
import { RecipeModelsSection } from "./recipe-models-section"
import { RecipeDefaultsSection } from "./recipe-defaults-section"

describe("recipe sections", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
  })

  it("identity offers the suggested free id outside the Id label", async () => {
    const onUseSuggestedId = vi.fn()
    render(
      <RecipeIdentitySection
        editing={false}
        busy={false}
        loadingEdit={false}
        thumbnailPath={null}
        pendingThumb={null}
        onPickThumbnail={vi.fn()}
        onClearThumbnail={vi.fn()}
        name="My Flux"
        setName={vi.fn()}
        id="my-flux"
        setIdTouched={vi.fn()}
        setIdManual={vi.fn()}
        idSuggestion={{ taken: "my-flux", suggestion: "my-flux-2" }}
        onUseSuggestedId={onUseSuggestedId}
        archId="z-image"
        applyArch={vi.fn()}
        description=""
        setDescription={vi.fn()}
      />
    )
    const use = screen.getByRole("button", { name: "Use my-flux-2" })
    expect(use.closest("label")).toBeNull()
    await userEvent.click(use)
    expect(onUseSuggestedId).toHaveBeenCalledTimes(1)
  })

  it("identity pick/clear only update the form, never disk", async () => {
    const onPickThumbnail = vi.fn()
    const onClearThumbnail = vi.fn()
    const setName = vi.fn()
    const setIdTouched = vi.fn()
    const setIdManual = vi.fn()
    const setDescription = vi.fn()

    const { rerender } = render(
      <RecipeIdentitySection
        editing={false}
        busy={false}
        loadingEdit={false}
        thumbnailPath={null}
        pendingThumb={{ bytes: new Uint8Array([1]), previewUrl: "blob:old" }}
        onPickThumbnail={onPickThumbnail}
        onClearThumbnail={onClearThumbnail}
        name=""
        setName={setName}
        id="auto"
        setIdTouched={setIdTouched}
        setIdManual={setIdManual}
        archId="z-image"
        applyArch={vi.fn()}
        description=""
        setDescription={setDescription}
      />
    )
    await userEvent.click(screen.getByText("pick"))
    expect(onPickThumbnail).toHaveBeenCalledWith(
      expect.objectContaining({ previewUrl: "blob:n" })
    )
    await userEvent.click(screen.getByText("clear"))
    expect(onClearThumbnail).toHaveBeenCalledTimes(1)

    fireEvent.change(screen.getByPlaceholderText("My realism pack"), {
      target: { value: "Hello" },
    })
    expect(setName).toHaveBeenCalledWith("Hello")
    fireEvent.change(screen.getByPlaceholderText("my-realism-pack"), {
      target: { value: "id" },
    })
    expect(setIdTouched).toHaveBeenCalledWith(true)
    expect(setIdManual).toHaveBeenCalledWith("id")
    fireEvent.change(screen.getByPlaceholderText("Optional notes"), {
      target: { value: "note" },
    })
    expect(setDescription).toHaveBeenCalledWith("note")

    rerender(
      <RecipeIdentitySection
        editing
        busy={false}
        loadingEdit={false}
        thumbnailPath="/t.png"
        pendingThumb={{ bytes: new Uint8Array([1]), previewUrl: "blob:old" }}
        onPickThumbnail={onPickThumbnail}
        onClearThumbnail={onClearThumbnail}
        name="N"
        setName={setName}
        id="bp1"
        setIdTouched={setIdTouched}
        setIdManual={setIdManual}
        archId="z-image"
        applyArch={vi.fn()}
        description=""
        setDescription={setDescription}
      />
    )
    // Editing too: the change waits for Save.
    await userEvent.click(screen.getByText("pick"))
    await userEvent.click(screen.getByText("clear"))
    expect(onPickThumbnail).toHaveBeenCalledTimes(2)
    expect(onClearThumbnail).toHaveBeenCalledTimes(2)
    expect(setUserBlueprintThumbnail).not.toHaveBeenCalled()
    expect(clearUserBlueprintThumbnail).not.toHaveBeenCalled()
  })

  it("typing a model URL updates that slot, and leaving the field resolves it", () => {
    const arch = ARCHES[0]!
    const updateModelUrl = vi.fn()
    const resolveModelRow = vi.fn(async () => {})
    render(
      <RecipeModelsSection
        arch={arch}
        models={arch.slots.map((s) => ({
          role: s.role,
          path: s.path,
          filename: "f.safetensors",
          url: "https://x/f.safetensors",
        }))}
        updateModelUrl={updateModelUrl}
        resolveModelRow={resolveModelRow}
      />
    )
    const urlInput = screen.getAllByLabelText(/download URL/i)[0]!
    fireEvent.change(urlInput, { target: { value: "https://y/g.safetensors" } })
    expect(updateModelUrl).toHaveBeenCalledWith(0, "https://y/g.safetensors")
    expect(resolveModelRow).not.toHaveBeenCalled()

    fireEvent.blur(urlInput)
    expect(resolveModelRow).toHaveBeenCalledWith(0, "https://x/f.safetensors")
  })

  it("a slot with no model row has no URL field", () => {
    render(
      <RecipeModelsSection
        arch={ARCHES[0]!}
        models={[]}
        updateModelUrl={vi.fn()}
        resolveModelRow={vi.fn(async () => {})}
      />
    )
    expect(screen.queryAllByLabelText(/download URL/i)).toHaveLength(0)
  })

  it("the negative prompt box shows only for models that take one, and toggles it", () => {
    const setAllowNegative = vi.fn()
    const defaults = (
      arch: (typeof ARCHES)[number],
      allowNegative: boolean
    ) => (
      <RecipeDefaultsSection
        archId={arch.id}
        arch={arch}
        sampler={arch.sampler}
        setSampler={vi.fn()}
        scheduler={arch.scheduler}
        setScheduler={vi.fn()}
        steps={10}
        setSteps={vi.fn()}
        cfg={5}
        setCfg={vi.fn()}
        guidance={3}
        setGuidance={vi.fn()}
        allowNegative={allowNegative}
        setAllowNegative={setAllowNegative}
      />
    )
    const negArch = ARCHES.find((a) => a.capabilities.negative)!
    const { rerender } = render(defaults(negArch, true))
    const box = screen.getByRole("checkbox", {
      name: /Negative prompt when CFG > 1/,
    })
    expect(box).toBeChecked()
    fireEvent.click(box)
    expect(setAllowNegative).toHaveBeenCalledWith(false)

    rerender(
      defaults(
        ARCHES.find((a) => !a.capabilities.negative)!,
        false
      )
    )
    expect(screen.queryByRole("checkbox")).toBeNull()
  })

  it("an optional model slot still gets a download URL field", () => {
    const optionalArch = ARCHES.find((a) => a.slots.some((s) => !s.required))!
    const models = optionalArch.slots.map((s) => ({
      role: s.role,
      path: s.path,
      filename: s.required ? "req.safetensors" : "",
      url: s.required ? "https://x/req.safetensors" : "",
    }))
    render(
      <RecipeModelsSection
        arch={optionalArch}
        models={models}
        updateModelUrl={vi.fn()}
        resolveModelRow={vi.fn(async () => {})}
      />
    )
    expect(screen.getAllByLabelText(/download URL/i)).toHaveLength(
      optionalArch.slots.length
    )
  })

  it("renders unknown sampler and scheduler values", () => {
    const arch = ARCHES.find((a) => a.id !== "flux2" && a.id !== "ideogram4")!
    render(
      <RecipeDefaultsSection
        archId={arch.id}
        arch={arch}
        sampler="not-in-list"
        setSampler={vi.fn()}
        scheduler="also-custom"
        setScheduler={vi.fn()}
        steps={10}
        setSteps={vi.fn()}
        cfg={5}
        setCfg={vi.fn()}
        guidance={3}
        setGuidance={vi.fn()}
        allowNegative={false}
        setAllowNegative={vi.fn()}
      />
    )
    expect(screen.getByText("Sampler")).toBeTruthy()
    expect(screen.getByText("Scheduler")).toBeTruthy()
  })

  it("disables the architecture picker while loading or saving, and shows the arch hint", () => {
    const illustrious = ARCHES.find((a) => a.id === "illustrious")!
    const identity = (props: { busy: boolean; loadingEdit: boolean }) => (
      <RecipeIdentitySection
        {...props}
        editing={false}
        thumbnailPath={null}
        pendingThumb={null}
        onPickThumbnail={vi.fn()}
        onClearThumbnail={vi.fn()}
        name=""
        setName={vi.fn()}
        id=""
        setIdTouched={vi.fn()}
        setIdManual={vi.fn()}
        archId="illustrious"
        applyArch={vi.fn()}
        archHint={illustrious.hint}
        description=""
        setDescription={vi.fn()}
      />
    )
    const picker = () => screen.getByRole("combobox")
    const { rerender } = render(identity({ busy: false, loadingEdit: true }))
    expect(picker()).toBeDisabled()
    rerender(identity({ busy: true, loadingEdit: false }))
    expect(picker()).toBeDisabled()
    rerender(identity({ busy: false, loadingEdit: false }))
    expect(picker()).toBeEnabled()
    expect(screen.getByText(/pick SDXL instead/)).toBeTruthy()
  })

  it("shows the Hugging Face token hint for SD 3.5's models", () => {
    const sd35 = ARCHES.find((a) => a.id === "sd3.5")!
    render(
      <RecipeModelsSection
        arch={sd35}
        models={sd35.slots.map((s) => ({
          role: s.role,
          path: s.path,
          filename: "",
          url: s.defaultUrl ?? "",
        }))}
        updateModelUrl={vi.fn()}
        resolveModelRow={vi.fn(async () => {})}
      />
    )
    expect(screen.getByText(/Hugging Face token in Settings/)).toBeTruthy()
  })

  it("marks an empty or out-of-range Steps or CFG as invalid, with the reason", () => {
    const sdxl = ARCHES.find((a) => a.id === "sdxl")!
    const defaults = (steps: number | null, cfg: number | null) => (
      <RecipeDefaultsSection
        archId="sdxl"
        arch={sdxl}
        sampler="euler"
        setSampler={vi.fn()}
        scheduler="normal"
        setScheduler={vi.fn()}
        steps={steps}
        setSteps={vi.fn()}
        cfg={cfg}
        setCfg={vi.fn()}
        guidance={3}
        setGuidance={vi.fn()}
        allowNegative={false}
        setAllowNegative={vi.fn()}
      />
    )
    const { rerender } = render(defaults(null, 0))
    expect(screen.getByText("Steps needs a value from 1 to 150")).toBeTruthy()
    expect(screen.getByText("CFG must be from 1 to 30")).toBeTruthy()
    expect(
      screen
        .getAllByRole("textbox")
        .filter((el) => el.getAttribute("aria-invalid") === "true")
    ).toHaveLength(2)

    rerender(defaults(20, 7))
    expect(screen.queryByText(/must be|needs a value/)).toBeNull()
    expect(
      screen
        .getAllByRole("textbox")
        .some((el) => el.getAttribute("aria-invalid") === "true")
    ).toBe(false)
  })
})
