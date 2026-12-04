/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { act, renderHook, waitFor } from "@testing-library/react"

const host = vi.hoisted(() => ({
  getLora: vi.fn(),
  expandCivitaiLoraUrl: vi.fn(),
  resolveModelUrl: vi.fn(async (url: string) => ({
    filename: "f.safetensors",
    downloadUrl: url,
  })),
  saveUserLora: vi.fn(
    async (p: {
      id: string
      name: string
    }): Promise<Record<string, unknown>> => ({
      id: p.id,
      name: p.name,
      triggerWords: [],
      source: "mine",
      arches: ["z-image"],
      variants: [],
      variantCount: 0,
      variantsReady: 0,
      thumbnailPath: null,
      defaultStrength: 1,
    })
  ),
  setUserLoraThumbnail: vi.fn(async () => "/lt.png"),
  clearUserLoraThumbnail: vi.fn(async () => {}),
}))
const notify = vi.hoisted(() => ({
  notifyError: vi.fn(),
  notifySuccess: vi.fn(),
}))

vi.mock("@/lib/host-error", async () => {
  const { createHostErrorMock } = await import("@/test/mocks/host-error")
  return createHostErrorMock()
})

vi.mock("@/lib/host", () => host)
vi.mock("@/lib/notify", () => notify)

import { useCreatorLoraForm } from "./use-creator-lora-form"

describe("useCreatorLoraForm", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    host.getLora.mockResolvedValue({
      id: "lora1",
      name: "Pack",
      triggerWords: [],
      variants: [
        { arch: "z-image", url: "https://x/a.safetensors", triggerWords: [] },
      ],
      thumbnailPath: "/t.png",
    })
    host.expandCivitaiLoraUrl.mockResolvedValue({
      name: "Expanded",
      triggerWords: [],
      variants: [{ arch: "z-image", url: "https://civitai.com/dl/1" }],
      skippedBaseModels: ["SD1.5"],
    })
  })

  it("loads, expands civitai, updates, saves with thumb", async () => {
    const onSaved = vi.fn()
    const { result } = renderHook(() =>
      useCreatorLoraForm({
        editLoraId: "lora1",
        onSaved,
        onEditCleared: vi.fn(),
      })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.name).toBe("Pack")

    act(() => {
      result.current.setName("")
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://civitai.com/models/1",
      })
    })
    // Loading an edit never expands anything.
    expect(host.expandCivitaiLoraUrl).not.toHaveBeenCalled()
    await act(async () => {
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(host.expandCivitaiLoraUrl).toHaveBeenCalledWith(
      "https://civitai.com/models/1"
    )
    expect(notify.notifySuccess).toHaveBeenCalled()
    expect(result.current.name).toBe("Expanded")
    expect(result.current.variants.map((v) => [v.arch, v.url])).toEqual([
      ["z-image", "https://civitai.com/dl/1"],
    ])

    // The row now holds a download link, which is never expanded.
    host.expandCivitaiLoraUrl.mockClear()
    await act(async () => {
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(host.expandCivitaiLoraUrl).not.toHaveBeenCalled()

    const key = result.current.variants[0].key
    act(() => {
      result.current.updateVariant(key, {
        url: "https://civitai.com/models/99",
      })
    })
    host.expandCivitaiLoraUrl.mockRejectedValueOnce(new Error("expand fail"))
    await act(async () => {
      await result.current.fillFromCivitai(key)
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("expand fail"),
      "Couldn't fill from CivitAI"
    )

    host.expandCivitaiLoraUrl.mockRejectedValueOnce("expand str")
    await act(async () => {
      await result.current.fillFromCivitai(key)
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("expand str"),
      "Couldn't fill from CivitAI"
    )
    expect(result.current.variants[0].url).toBe("https://civitai.com/models/99")

    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
    act(() => {
      result.current.setName("Saved")
      result.current.setIdTouched(true)
      result.current.setIdManual("saved")
      result.current.setVariants([
        {
          key: "k1",
          arch: "z-image",
          url: "https://x/a.safetensors",
          triggerWords: "",
        },
      ])
      result.current.pickThumbnail({
        bytes: new Uint8Array([1]),
        previewUrl: "blob:p",
      })
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(onSaved).toHaveBeenCalled()
    revoke.mockRestore()
  })

  it("validates and handles load/save errors", async () => {
    const onSaved = vi.fn()
    const cleared = vi.fn()
    host.getLora.mockRejectedValueOnce(new Error("load"))
    renderHook(() =>
      useCreatorLoraForm({
        editLoraId: "x",
        onSaved,
        onEditCleared: cleared,
      })
    )
    await waitFor(() => expect(cleared).toHaveBeenCalled())

    const { result } = renderHook(() => useCreatorLoraForm({ onSaved }))
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalledWith(
      "Name and id are required",
      "Save LoRA"
    )

    act(() => {
      result.current.setName("N")
      result.current.setIdTouched(true)
      result.current.setIdManual("n")
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalledWith(
      "Add a download URL for at least one model family",
      "Save LoRA"
    )

    act(() => {
      result.current.setVariants([
        {
          key: "a",
          arch: "z-image",
          url: "https://x/a.safetensors",
          triggerWords: "",
        },
        {
          key: "b",
          arch: "z-image",
          url: "https://x/b.safetensors",
          triggerWords: "",
        },
      ])
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalledWith(
      "Each model family can only appear once",
      "Save LoRA"
    )

    act(() => {
      result.current.setVariants([
        {
          key: "a",
          arch: "z-image",
          url: "https://x/a.safetensors",
          triggerWords: "",
        },
      ])
    })
    host.saveUserLora.mockRejectedValueOnce(new Error("save"))
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("save"),
      "Couldn't save the LoRA"
    )

    host.getLora.mockResolvedValueOnce({
      id: "empty",
      name: "E",
      triggerWords: [],
      variants: [],
      thumbnailPath: null,
    })
    const { result: r2 } = renderHook(() =>
      useCreatorLoraForm({ editLoraId: "empty", onSaved })
    )
    await waitFor(() => expect(r2.current.loadingEdit).toBe(false))
    expect(r2.current.variants).toHaveLength(1)
  })

  it("filling from CivitAI keeps a typed name and says which families it filled", async () => {
    host.expandCivitaiLoraUrl.mockResolvedValueOnce({
      name: "One",
      triggerWords: [],
      variants: [{ arch: "z-image", url: "https://civitai.com/dl/1" }],
      skippedBaseModels: [],
    })
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.setName("Keep")
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://civitai.com/models/1",
      })
    })
    await act(async () => {
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(result.current.name).toBe("Keep")
    expect(notify.notifySuccess).toHaveBeenCalledWith(
      "Filled 1 model family",
      "Z-Image"
    )
  })

  it("a link to one CivitAI version is used as it is, never expanded", async () => {
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://civitai.com/models/1/x?modelVersionId=5",
      })
    })
    await act(async () => {
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(host.expandCivitaiLoraUrl).not.toHaveBeenCalled()
    expect(result.current.variants[0].url).toBe(
      "https://civitai.com/models/1/x?modelVersionId=5"
    )
  })

  it("a fill names the base models it had to skip", async () => {
    host.expandCivitaiLoraUrl.mockResolvedValueOnce({
      name: "Skip",
      triggerWords: [],
      variants: [{ arch: "z-image", url: "https://civitai.com/dl/1" }],
      skippedBaseModels: ["SD1.5"],
    })
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://civitai.com/models/9",
      })
    })
    await act(async () => {
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(notify.notifySuccess).toHaveBeenCalledWith(
      "Filled 1 model family",
      expect.stringContaining("skipped SD1.5")
    )
  })

  it("closing the form while a LoRA loads leaves nothing behind", async () => {
    host.getLora.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          setTimeout(
            () =>
              resolve({
                id: "slow",
                name: "Slow",
                triggerWords: [],
                variants: [],
                thumbnailPath: null,
              }),
            50
          )
        })
    )
    const onEditCleared = vi.fn()
    const { unmount } = renderHook(() =>
      useCreatorLoraForm({
        editLoraId: "slow",
        onSaved: vi.fn(),
        onEditCleared,
      })
    )
    unmount()
    await act(async () => {
      await new Promise((r) => setTimeout(r, 60))
    })
    expect(onEditCleared).not.toHaveBeenCalled()
    expect(notifyHostError).not.toHaveBeenCalled()
  })

  it("a thumbnail picked while the LoRA loads gives way to the loaded one", async () => {
    host.getLora.mockResolvedValueOnce({
      id: "thumb",
      name: "T",
      triggerWords: [],
      variants: [
        { arch: "z-image", url: "https://x/a.safetensors", triggerWords: [] },
      ],
      thumbnailPath: null,
    })
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
    const { result } = renderHook(() =>
      useCreatorLoraForm({ editLoraId: "thumb", onSaved: vi.fn() })
    )
    act(() => {
      result.current.pickThumbnail({
        bytes: new Uint8Array([1]),
        previewUrl: "blob:pending",
      })
    })
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(revoke).toHaveBeenCalledWith("blob:pending")
    expect(result.current.pendingThumb).toBeNull()
    revoke.mockRestore()
  })

  it("a LoRA that fails to load says so", async () => {
    host.getLora.mockRejectedValueOnce("load string")
    renderHook(() =>
      useCreatorLoraForm({
        editLoraId: "bad",
        onSaved: vi.fn(),
        onEditCleared: vi.fn(),
      })
    )
    await waitFor(() =>
      expect(notifyHostError).toHaveBeenCalledWith(
        withErrorText("load string"),
        "Couldn't load the LoRA"
      )
    )
  })

  it("saves when the provider gives a download URL but no file name", async () => {
    host.resolveModelUrl.mockResolvedValueOnce({
      filename: "",
      downloadUrl: "https://x/a.safetensors",
    })
    const onSaved = vi.fn()
    const { result } = renderHook(() => useCreatorLoraForm({ onSaved }))
    act(() => {
      result.current.setName("Fallback")
      result.current.setIdTouched(true)
      result.current.setIdManual("fallback")
      result.current.setVariants([
        {
          key: "a",
          arch: "z-image",
          url: "https://x/a.safetensors",
          triggerWords: "",
        },
      ])
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(onSaved).toHaveBeenCalled()
  })

  it("fills only empty rows and keeps pinned or typed links", async () => {
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.setVariants([
        {
          key: "src",
          arch: "sdxl",
          url: "https://civitai.com/models/5",
          triggerWords: "",
        },
        {
          key: "pinned",
          arch: "flux",
          url: "https://civitai.com/api/download/models/111",
          triggerWords: "",
        },
        {
          key: "typed",
          arch: "pony",
          url: "https://x/my-pony.safetensors",
          triggerWords: "",
        },
      ])
    })
    host.expandCivitaiLoraUrl.mockResolvedValueOnce({
      name: "Many",
      variants: [
        { arch: "flux", url: "https://civitai.com/api/download/models/999" },
        { arch: "pony", url: "https://civitai.com/api/download/models/998" },
        { arch: "sdxl", url: "https://civitai.com/api/download/models/997" },
      ],
      skippedBaseModels: [],
    })
    await act(async () => {
      await result.current.fillFromCivitai("src")
    })
    expect(result.current.variants.map((v) => [v.arch, v.url])).toEqual([
      ["sdxl", "https://civitai.com/api/download/models/997"],
      ["flux", "https://civitai.com/api/download/models/111"],
      ["pony", "https://x/my-pony.safetensors"],
    ])
    expect(notify.notifySuccess).toHaveBeenCalledWith(
      "Filled 1 model family",
      "SDXL · kept your links for Flux.1, Pony"
    )

    // Nothing left to fill: the page link stays and the user is told why.
    act(() => {
      result.current.updateVariant("src", {
        url: "https://civitai.com/models/5",
      })
      result.current.updateVariant(result.current.variants[0].key, {
        arch: "sdxl",
      })
    })
    host.expandCivitaiLoraUrl.mockResolvedValueOnce({
      name: "Many",
      variants: [
        { arch: "flux", url: "https://civitai.com/api/download/models/999" },
      ],
      skippedBaseModels: [],
    })
    await act(async () => {
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(result.current.variants[0].url).toBe("https://civitai.com/models/5")
    expect(notify.notifyError).toHaveBeenCalledWith(
      "kept your links for Flux.1",
      "Nothing to fill: every model family already has a link"
    )
  })

  it("leaves pinning a model page to the save, which knows the row's family", async () => {
    const onSaved = vi.fn()
    const { result } = renderHook(() => useCreatorLoraForm({ onSaved }))
    act(() => {
      result.current.setName("Arch")
      result.current.setVariants([
        {
          key: "a",
          arch: "pony",
          url: "https://civitai.com/models/5",
          triggerWords: "",
        },
      ])
    })
    await act(async () => {
      await result.current.handleSave()
    })
    // Resolving here would ask for a Pony version only, and refuse an SDXL-only page.
    expect(host.resolveModelUrl).not.toHaveBeenCalled()
    expect(host.saveUserLora).toHaveBeenCalledWith(
      expect.objectContaining({
        variants: [
          {
            arch: "pony",
            filename: "arch-pony.safetensors",
            path: "loras",
            url: "https://civitai.com/models/5",
            triggerWords: [],
          },
        ],
      })
    )
  })

  it("fills each family's trigger words from CivitAI", async () => {
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.setVariants([
        {
          key: "src",
          arch: "sdxl",
          url: "https://civitai.com/models/5",
          triggerWords: "",
        },
      ])
    })
    host.expandCivitaiLoraUrl.mockResolvedValueOnce({
      name: "Words",
      variants: [
        {
          arch: "sdxl",
          url: "https://civitai.com/api/download/models/7",
          triggerWords: ["xl_style", "sharp"],
        },
      ],
      skippedBaseModels: [],
    })
    await act(async () => {
      await result.current.fillFromCivitai("src")
    })
    expect(
      result.current.variants.map((v) => [v.arch, v.triggerWords])
    ).toEqual([["sdxl", "xl_style, sharp"]])
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserLora).toHaveBeenCalledWith(
      expect.objectContaining({
        variants: [
          expect.objectContaining({
            arch: "sdxl",
            triggerWords: ["xl_style", "sharp"],
          }),
        ],
      })
    )
  })

  it("ignores expand no-ops and reports plural arch fill", async () => {
    const onSaved = vi.fn()
    const { result } = renderHook(() => useCreatorLoraForm({ onSaved }))

    act(() => {
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://example.com/file.safetensors",
      })
    })
    await act(async () => {
      await result.current.fillFromCivitai("missing-row")
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(host.expandCivitaiLoraUrl).not.toHaveBeenCalled()

    host.expandCivitaiLoraUrl.mockResolvedValueOnce({
      name: "Multi",
      triggerWords: [],
      variants: [
        { arch: "z-image", url: "https://civitai.com/dl/1" },
        { arch: "flux", url: "https://civitai.com/dl/2" },
      ],
      skippedBaseModels: [],
    })
    act(() => {
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://civitai.com/models/77",
      })
    })
    await act(async () => {
      await result.current.fillFromCivitai(result.current.variants[0].key)
    })
    expect(notify.notifySuccess).toHaveBeenCalledWith(
      "Filled 2 model families",
      "Z-Image, Flux.1"
    )
    expect(result.current.variants.map((v) => [v.arch, v.url])).toEqual([
      ["z-image", "https://civitai.com/dl/1"],
      ["flux", "https://civitai.com/dl/2"],
    ])

    host.saveUserLora.mockRejectedValueOnce("save str")
    act(() => {
      result.current.setName("S")
      result.current.setIdTouched(true)
      result.current.setIdManual("s")
      result.current.setVariants([
        {
          key: "a",
          arch: "z-image",
          url: "https://x/a.safetensors",
          triggerWords: "",
        },
      ])
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("save str"),
      "Couldn't save the LoRA"
    )
  })

  it("a family saved without a URL loads as an empty field", async () => {
    host.getLora.mockResolvedValueOnce({
      id: "nullurl",
      name: "NullUrl",
      triggerWords: [],
      variants: [
        { arch: "z-image", url: null as unknown as string, triggerWords: [] },
      ],
      thumbnailPath: null,
    })
    const { result } = renderHook(() =>
      useCreatorLoraForm({ editLoraId: "nullurl", onSaved: vi.fn() })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.variants[0]?.url).toBe("")
  })

  it("a load that fails after the form closed shows nothing", async () => {
    host.getLora.mockImplementationOnce(
      () =>
        new Promise((_resolve, reject) => {
          setTimeout(() => reject(new Error("late")), 50)
        })
    )
    const onEditCleared = vi.fn()
    const { unmount } = renderHook(() =>
      useCreatorLoraForm({
        editLoraId: "late",
        onSaved: vi.fn(),
        onEditCleared,
      })
    )
    unmount()
    await act(async () => {
      await new Promise((r) => setTimeout(r, 60))
    })
    expect(notifyHostError).not.toHaveBeenCalled()
    expect(onEditCleared).not.toHaveBeenCalled()
  })

  it("editing one family's URL leaves the others alone", () => {
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.setVariants([
        {
          key: "a",
          arch: "z-image",
          url: "https://x/a.safetensors",
          triggerWords: "",
        },
        {
          key: "b",
          arch: "flux",
          url: "https://x/b.safetensors",
          triggerWords: "",
        },
      ])
      result.current.updateVariant("a", {
        url: "https://x/updated.safetensors",
      })
      result.current.updateVariant("missing", { url: "nope" })
    })
    expect(result.current.variants.map((v) => v.url)).toEqual([
      "https://x/updated.safetensors",
      "https://x/b.safetensors",
    ])
  })

  it("saves the typed URL when the provider resolves no download URL", async () => {
    host.resolveModelUrl.mockResolvedValueOnce({
      filename: "",
      downloadUrl: "",
    })
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.setVariants([
        {
          key: "a",
          arch: "z-image",
          url: "https://x/updated.safetensors",
          triggerWords: "",
        },
      ])
      result.current.setName("Direct")
      result.current.setIdTouched(true)
      result.current.setIdManual("direct")
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserLora).toHaveBeenCalledWith(
      expect.objectContaining({
        variants: [
          expect.objectContaining({
            url: "https://x/updated.safetensors",
          }),
        ],
      })
    )
  })
})

describe("useCreatorLoraForm ids and single-shot save", () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it("derives a valid id from a non-Latin name and lowercases typed ids", () => {
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => result.current.setName("Пейзаж"))
    expect(result.current.id).toMatch(/^lora-[a-z0-9]+$/)

    act(() => {
      result.current.setIdTouched(true)
      result.current.setIdManual("Detail Boost")
    })
    expect(result.current.id).toBe("detail-boost")
  })

  it("offers the suggested free id when a new id is taken", async () => {
    host.resolveModelUrl.mockImplementation(async (url: string) => ({
      filename: "f.safetensors",
      downloadUrl: url,
    }))
    host.saveUserLora.mockRejectedValueOnce(
      "A LoRA with the id 'detail-boost' already exists. Pick another id, such as 'detail-boost-2'."
    )
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.setName("Detail Boost")
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://x/a.safetensors",
      })
    })
    expect(result.current.idSuggestion).toBeNull()
    await act(async () => {
      await result.current.handleSave()
    })
    expect(result.current.idSuggestion).toEqual({
      taken: "detail-boost",
      suggestion: "detail-boost-2",
    })

    act(() => result.current.applySuggestedId())
    expect(result.current.id).toBe("detail-boost-2")
    expect(result.current.idSuggestion).toBeNull()

    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserLora).toHaveBeenLastCalledWith(
      expect.objectContaining({ id: "detail-boost-2", createNew: true })
    )
  })

  it("drops the suggestion once the id is changed by hand", async () => {
    host.saveUserLora.mockRejectedValueOnce(
      new Error(
        "An Official LoRA with the id 'film' already exists. Pick another id, such as 'film-2'."
      )
    )
    const { result } = renderHook(() =>
      useCreatorLoraForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.setName("Film")
      result.current.updateVariant(result.current.variants[0].key, {
        url: "https://x/a.safetensors",
      })
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(result.current.idSuggestion?.suggestion).toBe("film-2")
    act(() => {
      result.current.setIdTouched(true)
      result.current.setIdManual("film-grain")
    })
    expect(result.current.idSuggestion).toBeNull()
  })

  it("saves a new pack once on double-click while URLs resolve", async () => {
    let releaseResolve = () => {}
    const gate = new Promise<void>((resolve) => {
      releaseResolve = resolve
    })
    host.resolveModelUrl.mockImplementation(async (url: string) => {
      await gate
      return { filename: "f.safetensors", downloadUrl: url }
    })
    const onSaved = vi.fn()
    const { result } = renderHook(() => useCreatorLoraForm({ onSaved }))
    act(() => {
      result.current.setName("Detail Boost")
      result.current.setVariants([
        {
          key: "a",
          arch: "z-image",
          url: "https://x/a.safetensors",
          triggerWords: "",
        },
      ])
    })

    let first: Promise<void> = Promise.resolve()
    let second: Promise<void> = Promise.resolve()
    act(() => {
      first = result.current.handleSave()
    })
    expect(result.current.busy).toBe(true)
    act(() => {
      second = result.current.handleSave()
    })
    await act(async () => {
      releaseResolve()
      await Promise.all([first, second])
    })

    expect(host.saveUserLora).toHaveBeenCalledTimes(1)
    expect(host.saveUserLora).toHaveBeenCalledWith(
      expect.objectContaining({ id: "detail-boost", createNew: true })
    )
    expect(onSaved).toHaveBeenCalledTimes(1)
  })

  it("saves edits in place", async () => {
    host.getLora.mockResolvedValue({
      id: "lora1",
      name: "Pack",
      triggerWords: [],
      variants: [
        { arch: "z-image", url: "https://x/a.safetensors", triggerWords: [] },
      ],
      thumbnailPath: null,
    })
    host.resolveModelUrl.mockImplementation(async (url: string) => ({
      filename: "f.safetensors",
      downloadUrl: url,
    }))
    const { result } = renderHook(() =>
      useCreatorLoraForm({ editLoraId: "lora1", onSaved: vi.fn() })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserLora).toHaveBeenCalledWith(
      expect.objectContaining({ id: "lora1", createNew: false })
    )
  })
})

describe("useCreatorLoraForm edits keep what the form does not show", () => {
  const savedPack = {
    id: "detail",
    name: "Detail",
    description: "Hand-written notes",
    source: "mine",
    triggerWords: ["dtl, sharp", "crisp"],
    defaultStrength: 0.7,
    strengthMin: -1,
    strengthMax: 1.5,
    arches: ["flux", "z-image"],
    variants: [
      {
        arch: "flux",
        filename: "detail_flux_v2.safetensors",
        path: "loras/flux",
        url: "https://cdn.example/detail-flux",
        ready: true,
        triggerWords: ["dtl_flux"],
      },
      {
        arch: "z-image",
        filename: "detail_z.safetensors",
        path: "loras",
        url: "https://cdn.example/detail-z",
        ready: false,
        triggerWords: [],
      },
    ],
    variantCount: 2,
    variantsReady: 1,
    thumbnailPath: "/saved/thumbnail.png",
  }

  beforeEach(() => {
    vi.clearAllMocks()
    host.getLora.mockResolvedValue(savedPack)
    host.saveUserLora.mockImplementation(async (p) => ({
      ...savedPack,
      ...p,
    }))
    host.resolveModelUrl.mockImplementation(async (url: string) => ({
      filename: "resolved.safetensors",
      downloadUrl: `${url}?resolved`,
    }))
  })

  async function loadEdit() {
    const onSaved = vi.fn()
    const view = renderHook(() =>
      useCreatorLoraForm({ editLoraId: "detail", onSaved })
    )
    await waitFor(() => expect(view.result.current.loadingEdit).toBe(false))
    return { ...view, onSaved }
  }

  function lastPayload() {
    return host.saveUserLora.mock.calls.at(-1)?.[0] as unknown as Record<
      string,
      unknown
    > & { variants: Array<Record<string, unknown>> }
  }

  it("keeps trigger words, strengths, description and unchanged variant files", async () => {
    const { result } = await loadEdit()
    expect(result.current.triggerWords).toBe("dtl, sharp, crisp")
    act(() => result.current.setName("Detail v2"))
    await act(async () => {
      await result.current.handleSave()
    })

    const payload = lastPayload()
    expect(payload).toMatchObject({
      id: "detail",
      name: "Detail v2",
      description: "Hand-written notes",
      // Unchanged text keeps the saved list exactly, comma inside a word and all.
      triggerWords: ["dtl, sharp", "crisp"],
      defaultStrength: 0.7,
      strengthMin: -1,
      strengthMax: 1.5,
      createNew: false,
    })
    expect(payload.variants).toEqual([
      {
        arch: "flux",
        filename: "detail_flux_v2.safetensors",
        path: "loras/flux",
        url: "https://cdn.example/detail-flux",
        // A variant's own trigger words survive an edit of the pack.
        triggerWords: ["dtl_flux"],
      },
      {
        arch: "z-image",
        filename: "detail_z.safetensors",
        path: "loras",
        url: "https://cdn.example/detail-z",
        triggerWords: [],
      },
    ])
    expect(host.resolveModelUrl).not.toHaveBeenCalled()
  })

  it("resolves only a changed variant and saves edited trigger words", async () => {
    const { result } = await loadEdit()
    act(() => {
      result.current.updateVariant(result.current.variants[1].key, {
        url: "https://cdn.example/detail-z-v3",
      })
      result.current.setTriggerWords(" dtl , crisp, ,dtl, glow ")
    })
    await act(async () => {
      await result.current.handleSave()
    })
    const payload = lastPayload()
    expect(payload.triggerWords).toEqual(["dtl", "crisp", "glow"])
    expect(payload.variants[0]).toMatchObject({ path: "loras/flux" })
    expect(payload.variants[1]).toEqual({
      arch: "z-image",
      filename: "resolved.safetensors",
      path: "loras",
      url: "https://cdn.example/detail-z-v3?resolved",
      triggerWords: [],
    })
    expect(host.resolveModelUrl).toHaveBeenCalledTimes(1)
  })

  it("edits each variant's trigger words", async () => {
    const { result } = await loadEdit()
    // Each row shows its own saved words; empty means the pack's apply.
    expect(result.current.variants.map((v) => v.triggerWords)).toEqual([
      "dtl_flux",
      "",
    ])
    expect(result.current.dirty).toBe(false)

    act(() => {
      result.current.updateVariant(result.current.variants[0].key, {
        triggerWords: "",
      })
      result.current.updateVariant(result.current.variants[1].key, {
        triggerWords: " zdtl, z_sharp ,zdtl ",
      })
    })
    expect(result.current.dirty).toBe(true)
    await act(async () => {
      await result.current.handleSave()
    })

    const payload = lastPayload()
    // Clearing a row's words hands that arch back to the pack's words.
    expect(payload.variants[0]).toMatchObject({
      arch: "flux",
      filename: "detail_flux_v2.safetensors",
      triggerWords: [],
    })
    expect(payload.variants[1]).toMatchObject({
      arch: "z-image",
      filename: "detail_z.safetensors",
      triggerWords: ["zdtl", "z_sharp"],
    })
    // Changing only words never re-resolves a link.
    expect(host.resolveModelUrl).not.toHaveBeenCalled()
    expect(payload.triggerWords).toEqual(["dtl, sharp", "crisp"])
  })

  it("keeps a variant word holding a comma while its text is unchanged", async () => {
    host.getLora.mockResolvedValue({
      ...savedPack,
      variants: [
        { ...savedPack.variants[0], triggerWords: ["dtl, flux", "crisp"] },
        savedPack.variants[1],
      ],
    })
    const { result } = await loadEdit()
    expect(result.current.variants[0].triggerWords).toBe("dtl, flux, crisp")
    await act(async () => {
      await result.current.handleSave()
    })
    expect(lastPayload().variants[0].triggerWords).toEqual([
      "dtl, flux",
      "crisp",
    ])
  })

  it("saves trigger words typed on a new variant", async () => {
    const { result } = await loadEdit()
    act(() => {
      result.current.setVariants((rows) => [
        ...rows,
        {
          key: "new",
          arch: "sdxl",
          url: "https://cdn.example/detail-sdxl",
          triggerWords: "dtl_xl",
        },
      ])
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(lastPayload().variants[2]).toEqual({
      arch: "sdxl",
      filename: "resolved.safetensors",
      path: "loras",
      url: "https://cdn.example/detail-sdxl?resolved",
      triggerWords: ["dtl_xl"],
    })
  })

  it("writes thumbnail changes only on Save", async () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
    const { result, onSaved } = await loadEdit()

    act(() =>
      result.current.pickThumbnail({
        bytes: new Uint8Array([9]),
        previewUrl: "blob:new",
      })
    )
    expect(host.setUserLoraThumbnail).not.toHaveBeenCalled()
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.setUserLoraThumbnail).toHaveBeenCalledWith(
      "detail",
      new Uint8Array([9])
    )
    expect(onSaved).toHaveBeenLastCalledWith(
      expect.objectContaining({ thumbnailPath: "/lt.png" })
    )
    expect(result.current.pendingThumb).toBeNull()

    act(() => result.current.clearThumbnail())
    expect(result.current.thumbnailPath).toBeNull()
    expect(host.clearUserLoraThumbnail).not.toHaveBeenCalled()
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.clearUserLoraThumbnail).toHaveBeenCalledWith("detail")
    expect(onSaved).toHaveBeenLastCalledWith(
      expect.objectContaining({ thumbnailPath: null })
    )
    revoke.mockRestore()
  })

  it("tracks unsaved changes from load to save", async () => {
    const { result, unmount } = await loadEdit()
    expect(result.current.dirty).toBe(false)
    act(() => result.current.setTriggerWords("other"))
    expect(result.current.dirty).toBe(true)
    act(() => result.current.setTriggerWords("dtl, sharp, crisp"))
    expect(result.current.dirty).toBe(false)

    act(() =>
      result.current.pickThumbnail({
        bytes: new Uint8Array([1]),
        previewUrl: "blob:x",
      })
    )
    expect(result.current.dirty).toBe(true)
    await act(async () => {
      await result.current.handleSave()
    })
    expect(result.current.dirty).toBe(false)
    unmount()
    expect(host.clearUserLoraThumbnail).not.toHaveBeenCalled()
  })
})
