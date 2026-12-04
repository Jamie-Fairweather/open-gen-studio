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
vi.mock("@/components/ui/select", () => ({
  Select: ({
    onValueChange,
    disabled,
    children,
  }: {
    onValueChange?: (item: { value: string } | null) => void
    disabled?: boolean
    children?: React.ReactNode
  }) => (
    <div data-testid="mock-select" data-disabled={disabled ? "" : undefined}>
      <button type="button" onClick={() => onValueChange?.(null)}>
        mock-sel-null
      </button>
      {children}
    </div>
  ),
  SelectTrigger: ({ children }: { children?: React.ReactNode }) => (
    <div>{children}</div>
  ),
  SelectValue: () => null,
  SelectPopup: ({ children }: { children?: React.ReactNode }) => (
    <div>{children}</div>
  ),
  SelectItem: ({ children }: { children?: React.ReactNode }) => (
    <div>{children}</div>
  ),
}))
vi.mock("./creator-thumbnail-field", () => ({
  CreatorThumbnailField: ({
    onPick,
    onClear,
  }: {
    onPick: (p: {
      bytes: number[]
      ext: string
      previewUrl: string
    }) => void | Promise<void>
    onClear: () => void | Promise<void>
  }) => (
    <div>
      <button
        type="button"
        onClick={() =>
          void onPick({ bytes: [2], ext: "png", previewUrl: "blob:n" })
        }
      >
        pick
      </button>
      <button type="button" onClick={() => void onClear()}>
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
        pendingThumb={{ bytes: [1], ext: "png", previewUrl: "blob:old" }}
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
        pendingThumb={{ bytes: [1], ext: "png", previewUrl: "blob:old" }}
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

  it("models and defaults branches", () => {
    const arch = ARCHES[0]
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
    const urlInput = screen.getAllByLabelText(/download URL/i)[0]
    fireEvent.change(urlInput, { target: { value: "https://y/g.safetensors" } })
    fireEvent.blur(urlInput)
    expect(updateModelUrl).toHaveBeenCalled()
    expect(resolveModelRow).toHaveBeenCalled()

    render(
      <RecipeModelsSection
        arch={arch}
        models={[]}
        updateModelUrl={updateModelUrl}
        resolveModelRow={resolveModelRow}
      />
    )

    const setAllowNegative = vi.fn()
    const flux = ARCHES.find((a) => a.id === "flux2")!
    const { rerender } = render(
      <RecipeDefaultsSection
        archId="flux2"
        arch={flux}
        sampler={flux.sampler}
        setSampler={vi.fn()}
        scheduler={flux.scheduler}
        setScheduler={vi.fn()}
        steps={10}
        setSteps={vi.fn()}
        cfg={1}
        setCfg={vi.fn()}
        guidance={3}
        setGuidance={vi.fn()}
        allowNegative={false}
        setAllowNegative={setAllowNegative}
      />
    )
    expect(screen.getByText(/Flux2Scheduler/i)).toBeInTheDocument()

    const ideo = ARCHES.find((a) => a.id === "ideogram4")!
    rerender(
      <RecipeDefaultsSection
        archId="ideogram4"
        arch={ideo}
        sampler={ideo.sampler}
        setSampler={vi.fn()}
        scheduler={ideo.scheduler}
        setScheduler={vi.fn()}
        steps={10}
        setSteps={vi.fn()}
        cfg={1}
        setCfg={vi.fn()}
        guidance={3}
        setGuidance={vi.fn()}
        allowNegative={false}
        setAllowNegative={setAllowNegative}
      />
    )
    expect(screen.getByText(/Ideogram4Scheduler/i)).toBeInTheDocument()

    const negArch = ARCHES.find(
      (a) => a.capabilities.negative && !a.usesGuidance
    )!
    rerender(
      <RecipeDefaultsSection
        archId={negArch.id}
        arch={negArch}
        sampler={negArch.sampler}
        setSampler={vi.fn()}
        scheduler={negArch.scheduler}
        setScheduler={vi.fn()}
        steps={10}
        setSteps={vi.fn()}
        cfg={5}
        setCfg={vi.fn()}
        guidance={3}
        setGuidance={vi.fn()}
        allowNegative
        setAllowNegative={setAllowNegative}
      />
    )
    fireEvent.click(screen.getByRole("checkbox"))
    expect(setAllowNegative).toHaveBeenCalled()

    const guideArch = ARCHES.find(
      (a) => a.usesGuidance && a.id !== "flux2" && a.id !== "ideogram4"
    )!
    rerender(
      <RecipeDefaultsSection
        archId={guideArch.id}
        arch={guideArch}
        sampler={guideArch.sampler}
        setSampler={vi.fn()}
        scheduler={guideArch.scheduler}
        setScheduler={vi.fn()}
        steps={10}
        setSteps={vi.fn()}
        cfg={1}
        setCfg={vi.fn()}
        guidance={3.5}
        setGuidance={vi.fn()}
        allowNegative={false}
        setAllowNegative={setAllowNegative}
      />
    )
    expect(screen.getByText("Guidance")).toBeInTheDocument()
  })

  it("handles select null and optional model slots", async () => {
    const setSampler = vi.fn()
    const arch = ARCHES[0]
    const { unmount: u1 } = render(
      <RecipeDefaultsSection
        archId={arch.id}
        arch={arch}
        sampler={arch.sampler}
        setSampler={setSampler}
        scheduler={arch.scheduler}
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
    await userEvent.click(screen.getAllByText("mock-sel-null")[0]!)
    expect(setSampler).not.toHaveBeenCalled()
    u1()

    const optionalArch = ARCHES.find((a) => a.slots.some((s) => !s.required))!
    const models = optionalArch.slots.map((s) => ({
      role: s.role,
      path: s.path,
      filename: s.required ? "req.safetensors" : "",
      url: s.required ? "https://x/req.safetensors" : "",
    }))
    const { unmount: u2 } = render(
      <RecipeModelsSection
        arch={optionalArch}
        models={models}
        updateModelUrl={vi.fn()}
        resolveModelRow={vi.fn(async () => {})}
      />
    )
    expect(screen.getAllByLabelText(/download URL/i).length).toBeGreaterThan(0)
    u2()

    const applyArch = vi.fn()
    render(
      <RecipeIdentitySection
        editing={false}
        busy={false}
        loadingEdit={false}
        thumbnailPath={null}
        pendingThumb={null}
        onPickThumbnail={vi.fn()}
        onClearThumbnail={vi.fn()}
        name=""
        setName={vi.fn()}
        id=""
        setIdTouched={vi.fn()}
        setIdManual={vi.fn()}
        archId={"not-in-items" as typeof arch.id}
        applyArch={applyArch}
        description=""
        setDescription={vi.fn()}
      />
    )
    await userEvent.click(screen.getAllByText("mock-sel-null")[0]!)
    expect(applyArch).not.toHaveBeenCalled()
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
    const picker = () => screen.getByTestId("mock-select")
    const { rerender } = render(identity({ busy: false, loadingEdit: true }))
    expect(picker().hasAttribute("data-disabled")).toBe(true)
    rerender(identity({ busy: true, loadingEdit: false }))
    expect(picker().hasAttribute("data-disabled")).toBe(true)
    rerender(identity({ busy: false, loadingEdit: false }))
    expect(picker().hasAttribute("data-disabled")).toBe(false)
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
