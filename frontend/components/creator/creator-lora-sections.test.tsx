/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"

const { setUserLoraThumbnail, clearUserLoraThumbnail, notifySuccess } =
  vi.hoisted(() => ({
    setUserLoraThumbnail: vi.fn(async () => "/lt.png"),
    clearUserLoraThumbnail: vi.fn(async () => {}),
    notifySuccess: vi.fn(),
  }))

vi.mock("@/lib/host", () => ({
  setUserLoraThumbnail: (...a: Parameters<typeof setUserLoraThumbnail>) =>
    setUserLoraThumbnail(...a),
  clearUserLoraThumbnail: (...a: Parameters<typeof clearUserLoraThumbnail>) =>
    clearUserLoraThumbnail(...a),
}))
vi.mock("@/lib/notify", () => ({
  notifySuccess: (...a: Parameters<typeof notifySuccess>) =>
    notifySuccess(...a),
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
            onPick({ bytes: new Uint8Array([1]), previewUrl: "blob:n" })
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

import { RECIPE_ARCHES } from "@/lib/arch"
import { CreatorLoraIdentitySection } from "./creator-lora-identity-section"
import { CreatorLoraVariantsSection } from "./creator-lora-variants-section"

describe("creator lora sections", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
  })

  it("identity pick/clear only update the form, and edits inputs", async () => {
    const onPickThumbnail = vi.fn()
    const onClearThumbnail = vi.fn()
    const setName = vi.fn()
    const setIdTouched = vi.fn()
    const setIdManual = vi.fn()
    const setTriggerWords = vi.fn()

    const { rerender } = render(
      <CreatorLoraIdentitySection
        editing={false}
        busy={false}
        loadingEdit={false}
        thumbnailPath={null}
        pendingThumb={null}
        onPickThumbnail={onPickThumbnail}
        onClearThumbnail={onClearThumbnail}
        name=""
        setName={setName}
        id=""
        setIdTouched={setIdTouched}
        setIdManual={setIdManual}
        triggerWords=""
        setTriggerWords={setTriggerWords}
      />
    )
    await userEvent.click(screen.getByText("pick"))
    expect(onPickThumbnail).toHaveBeenCalledWith(
      expect.objectContaining({ previewUrl: "blob:n" })
    )
    await userEvent.click(screen.getByText("clear"))
    expect(onClearThumbnail).toHaveBeenCalledTimes(1)
    fireEvent.change(screen.getByPlaceholderText("Name"), {
      target: { value: "N" },
    })
    fireEvent.change(screen.getByPlaceholderText("Id"), {
      target: { value: "i" },
    })
    fireEvent.change(screen.getByLabelText("Trigger words"), {
      target: { value: "dtl, crisp" },
    })
    expect(setName).toHaveBeenCalledWith("N")
    expect(setIdTouched).toHaveBeenCalledWith(true)
    expect(setIdManual).toHaveBeenCalledWith("i")
    expect(setTriggerWords).toHaveBeenCalledWith("dtl, crisp")

    rerender(
      <CreatorLoraIdentitySection
        editing
        busy={false}
        loadingEdit={false}
        thumbnailPath="/t.png"
        pendingThumb={{ bytes: new Uint8Array([1]), previewUrl: "blob:o" }}
        onPickThumbnail={onPickThumbnail}
        onClearThumbnail={onClearThumbnail}
        name="N"
        setName={setName}
        id="l1"
        setIdTouched={setIdTouched}
        setIdManual={setIdManual}
        triggerWords="dtl"
        setTriggerWords={setTriggerWords}
      />
    )
    expect(screen.getByPlaceholderText("Id")).toBeDisabled()
    // Editing too: the change waits for Save.
    await userEvent.click(screen.getByText("pick"))
    await userEvent.click(screen.getByText("clear"))
    expect(onPickThumbnail).toHaveBeenCalledTimes(2)
    expect(onClearThumbnail).toHaveBeenCalledTimes(2)
    expect(setUserLoraThumbnail).not.toHaveBeenCalled()
    expect(clearUserLoraThumbnail).not.toHaveBeenCalled()
    expect(notifySuccess).not.toHaveBeenCalled()
  })

  it("variants add/remove, and never expand on paste or blur", async () => {
    let variants = [
      { key: "k1", arch: "z-image", url: "", triggerWords: "" },
      { key: "k2", arch: "custom-arch", url: "https://x", triggerWords: "" },
    ]
    const setVariants = vi.fn((fn) => {
      variants = typeof fn === "function" ? fn(variants) : fn
    })
    const updateVariant = vi.fn()
    const fillFromCivitai = vi.fn(async () => {})
    render(
      <CreatorLoraVariantsSection
        variants={variants}
        setVariants={setVariants}
        usedArches={new Set(["z-image", "custom-arch"])}
        busy={false}
        loadingEdit={false}
        expanding={false}
        updateVariant={updateVariant}
        fillFromCivitai={fillFromCivitai}
      />
    )
    const selects = document.querySelectorAll("select")
    fireEvent.change(selects[0], { target: { value: "flux" } })
    expect(updateVariant).toHaveBeenCalled()
    const url0 = screen.getByPlaceholderText(/CivitAI model/i)
    fireEvent.change(url0, { target: { value: "https://x/a.safetensors" } })
    expect(updateVariant).toHaveBeenCalled()
    fireEvent.paste(url0, {
      clipboardData: { getData: () => "https://civitai.com/models/1" },
    })
    fireEvent.blur(url0)
    const url1 = screen.getByPlaceholderText("Download URL")
    fireEvent.change(url1, { target: { value: "https://y/b.safetensors" } })
    fireEvent.paste(url1, {
      clipboardData: { getData: () => "https://civitai.com/models/2" },
    })
    fireEvent.blur(url1)
    await new Promise((r) => setTimeout(r, 0))
    expect(fillFromCivitai).not.toHaveBeenCalled()
    expect(screen.queryByRole("button", { name: /Fill/ })).toBeNull()
    await userEvent.click(
      screen.getAllByRole("button", { name: /Remove model family/i })[0]
    )
    expect(setVariants).toHaveBeenCalled()
    expect(variants.some((r) => r.key === "k1")).toBe(false)
    await userEvent.click(
      screen.getByRole("button", { name: /Add model family/i })
    )
    expect(setVariants).toHaveBeenCalled()
    expect(variants).toHaveLength(2)
  })

  it("identity offers the suggested free id after a taken id", async () => {
    const onUseSuggestedId = vi.fn()
    const props = {
      editing: false,
      busy: false,
      loadingEdit: false,
      thumbnailPath: null,
      pendingThumb: null,
      onPickThumbnail: vi.fn(),
      onClearThumbnail: vi.fn(),
      name: "Detail",
      setName: vi.fn(),
      id: "detail",
      setIdTouched: vi.fn(),
      setIdManual: vi.fn(),
      triggerWords: "",
      setTriggerWords: vi.fn(),
      onUseSuggestedId,
    }
    const { rerender } = render(<CreatorLoraIdentitySection {...props} />)
    expect(screen.queryByRole("button", { name: /^Use / })).toBeNull()

    rerender(
      <CreatorLoraIdentitySection
        {...props}
        idSuggestion={{ taken: "detail", suggestion: "detail-2" }}
      />
    )
    expect(screen.getByText(/is taken/)).toHaveTextContent("detail is taken.")
    await userEvent.click(screen.getByRole("button", { name: "Use detail-2" }))
    expect(onUseSuggestedId).toHaveBeenCalledTimes(1)

    rerender(
      <CreatorLoraIdentitySection
        {...props}
        busy
        idSuggestion={{ taken: "detail", suggestion: "detail-2" }}
      />
    )
    expect(screen.getByRole("button", { name: "Use detail-2" })).toBeDisabled()
  })

  it("each variant row edits its own trigger words", () => {
    const updateVariant = vi.fn()
    render(
      <CreatorLoraVariantsSection
        variants={[
          {
            key: "k1",
            arch: "flux",
            url: "https://x/f",
            triggerWords: "f_word",
          },
          { key: "k2", arch: "sdxl", url: "https://x/s", triggerWords: "" },
        ]}
        setVariants={vi.fn()}
        usedArches={new Set(["flux", "sdxl"])}
        busy={false}
        loadingEdit={false}
        expanding={false}
        updateVariant={updateVariant}
        fillFromCivitai={vi.fn()}
      />
    )
    const flux = screen.getByLabelText("Flux.1 trigger words")
    expect(flux).toHaveValue("f_word")
    expect(screen.getByLabelText("SDXL trigger words")).toHaveValue("")
    fireEvent.change(screen.getByLabelText("SDXL trigger words"), {
      target: { value: "s_word, crisp" },
    })
    expect(updateVariant).toHaveBeenCalledWith("k2", {
      triggerWords: "s_word, crisp",
    })
  })

  it("trigger word inputs wait while a pack loads or CivitAI fills", () => {
    render(
      <CreatorLoraVariantsSection
        variants={[{ key: "k1", arch: "flux", url: "", triggerWords: "" }]}
        setVariants={vi.fn()}
        usedArches={new Set(["flux"])}
        busy={false}
        loadingEdit
        expanding={false}
        updateVariant={vi.fn()}
        fillFromCivitai={vi.fn()}
      />
    )
    expect(screen.getByLabelText("Flux.1 trigger words")).toBeDisabled()
  })

  it("shows Fill only for a CivitAI model page row", async () => {
    const fillFromCivitai = vi.fn(async () => {})
    const props = {
      setVariants: vi.fn(),
      usedArches: new Set(["sdxl", "flux", "pony"]),
      busy: false,
      loadingEdit: false,
      updateVariant: vi.fn(),
      fillFromCivitai,
    }
    const { rerender } = render(
      <CreatorLoraVariantsSection
        {...props}
        expanding={false}
        variants={[
          {
            key: "page",
            arch: "sdxl",
            url: "https://civitai.com/models/5/x",
            triggerWords: "",
          },
          {
            key: "version",
            arch: "flux",
            url: "https://civitai.com/models/5/x?modelVersionId=9",
            triggerWords: "",
          },
          {
            key: "dl",
            arch: "pony",
            url: "https://civitai.com/api/download/models/9",
            triggerWords: "",
          },
        ]}
      />
    )
    const fill = screen.getAllByRole("button", { name: /Fill/ })
    expect(fill).toHaveLength(1)
    await userEvent.click(fill[0])
    expect(fillFromCivitai).toHaveBeenCalledWith("page")

    rerender(
      <CreatorLoraVariantsSection
        {...props}
        expanding
        variants={[
          {
            key: "page",
            arch: "sdxl",
            url: "https://civitai.com/models/5/x",
            triggerWords: "",
          },
        ]}
      />
    )
    expect(screen.getByRole("button", { name: /Filling/ })).toBeDisabled()
  })

  it("single row hides remove and caps add at recipe arch count", async () => {
    let variants = [{ key: "only", arch: "z-image", url: "", triggerWords: "" }]
    const setVariants = vi.fn((fn) => {
      variants = typeof fn === "function" ? fn(variants) : fn
    })
    const { rerender } = render(
      <CreatorLoraVariantsSection
        variants={variants}
        setVariants={setVariants}
        usedArches={new Set(["z-image"])}
        busy={false}
        loadingEdit={false}
        expanding={false}
        updateVariant={vi.fn()}
        fillFromCivitai={vi.fn()}
      />
    )
    expect(
      screen.queryByRole("button", { name: /Remove model family/i })
    ).toBeNull()
    await userEvent.click(
      screen.getByRole("button", { name: /Add model family/i })
    )
    expect(variants).toHaveLength(2)

    variants = RECIPE_ARCHES.map((arch, i) => ({
      key: `k${i}`,
      arch,
      url: "",
      triggerWords: "",
    }))
    rerender(
      <CreatorLoraVariantsSection
        variants={variants}
        setVariants={setVariants}
        usedArches={new Set(RECIPE_ARCHES)}
        busy={false}
        loadingEdit={false}
        expanding={false}
        updateVariant={vi.fn()}
        fillFromCivitai={vi.fn()}
      />
    )
    expect(
      screen.getByRole("button", { name: /Add model family/i })
    ).toBeDisabled()
  })

  it("add architecture uses first arch when all are used", async () => {
    let variants = [{ key: "only", arch: "z-image", url: "", triggerWords: "" }]
    const setVariants = vi.fn((fn) => {
      variants = typeof fn === "function" ? fn(variants) : fn
    })
    render(
      <CreatorLoraVariantsSection
        variants={variants}
        setVariants={setVariants}
        usedArches={new Set(RECIPE_ARCHES)}
        busy={false}
        loadingEdit={false}
        expanding={false}
        updateVariant={vi.fn()}
        fillFromCivitai={vi.fn()}
      />
    )
    await userEvent.click(
      screen.getByRole("button", { name: /Add model family/i })
    )
    expect(variants).toHaveLength(2)
    expect(variants[1]?.arch).toBe(RECIPE_ARCHES[0])
  })

  it("falls back to krea2 when no recipe arches remain", async () => {
    vi.resetModules()
    vi.doMock("@/lib/arch", () => ({
      RECIPE_ARCHES: [] as string[],
      isRecipeArch: () => false,
      archLabel: (a: string) => a,
    }))
    const { CreatorLoraVariantsSection: Section } =
      await import("./creator-lora-variants-section")
    let variants = [{ key: "only", arch: "legacy", url: "", triggerWords: "" }]
    const setVariants = vi.fn((fn) => {
      variants = typeof fn === "function" ? fn(variants) : fn
    })
    render(
      <Section
        variants={variants}
        setVariants={setVariants}
        usedArches={new Set(["legacy"])}
        busy={false}
        loadingEdit={false}
        expanding={false}
        updateVariant={vi.fn()}
        fillFromCivitai={vi.fn()}
      />
    )
    await userEvent.click(
      screen.getByRole("button", { name: /Add model family/i })
    )
    expect(variants[1]?.arch).toBe("krea2")
    vi.doUnmock("@/lib/arch")
    vi.resetModules()
  })

  it("shows legacy arch option when row arch is not a recipe arch", () => {
    render(
      <CreatorLoraVariantsSection
        variants={[
          { key: "legacy", arch: "legacy-arch", url: "", triggerWords: "" },
        ]}
        setVariants={vi.fn()}
        usedArches={new Set(["legacy-arch"])}
        busy={false}
        loadingEdit={false}
        expanding={false}
        updateVariant={vi.fn()}
        fillFromCivitai={vi.fn()}
      />
    )
    expect(screen.getByRole("option", { name: "legacy-arch" })).toBeTruthy()
  })
})
