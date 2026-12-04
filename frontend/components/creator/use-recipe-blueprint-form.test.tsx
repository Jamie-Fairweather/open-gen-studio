/** @vitest-environment jsdom */
import { describe, expect, it, vi, beforeEach } from "vitest"
import { notifyHostError } from "@/lib/host-error"
import { withErrorText } from "@/test/mocks/host-error"
import { act, renderHook, waitFor } from "@testing-library/react"

const host = vi.hoisted(() => ({
  getBlueprint: vi.fn(),
  resolveModelUrl: vi.fn(async (url: string) => ({
    filename: "from-provider.safetensors",
    downloadUrl: url,
  })),
  saveUserBlueprint: vi.fn(async (_payload: Record<string, unknown>) => {}),
  setUserBlueprintThumbnail: vi.fn(async () => "/t.png"),
  clearUserBlueprintThumbnail: vi.fn(async () => {}),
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

import { useRecipeBlueprintForm } from "./use-recipe-blueprint-form"
import { ARCHES } from "@/lib/creator-arches"

describe("useRecipeBlueprintForm", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    host.getBlueprint.mockResolvedValue({
      id: "edit-bp",
      name: "Edited",
      description: "desc",
      arch: "flux",
      sampler: "  ",
      scheduler: "  ",
      capabilities: { negative: true },
      defaults: { steps: "bad", cfg: "x", guidance: "y" },
      models: [
        {
          role: "unet",
          path: "diffusion_models",
          filename: "u.safetensors",
          url: "https://x/u.safetensors",
        },
      ],
      thumbnailPath: "/old.png",
    })
  })

  it("loads edit blueprint, applyArch, resolve, save paths", async () => {
    const onSaved = vi.fn()
    const onEditCleared = vi.fn()
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({
        onSaved,
        editBlueprintId: "edit-bp",
        onEditCleared,
      })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.name).toBe("Edited")
    expect(result.current.archId).toBe("flux")

    // The loaded pack has its own model URL: switching asks first.
    act(() => result.current.applyArch("z-image"))
    expect(result.current.archId).toBe("flux")
    expect(result.current.pendingArch).toBe("z-image")
    act(() => result.current.confirmArchChange())
    expect(result.current.archId).toBe("z-image")
    expect(result.current.pendingArch).toBeNull()

    act(() => {
      result.current.setName("My Pack")
      result.current.setIdTouched(true)
      result.current.setIdManual("my-pack")
      result.current.setDescription("notes")
      result.current.updateModelUrl(0, "https://civitai.com/models/1")
    })
    await act(async () => {
      await result.current.resolveModelRow(0, "https://civitai.com/models/1")
    })
    expect(result.current.models[0].filename).toBe("from-provider.safetensors")

    host.resolveModelUrl.mockRejectedValueOnce(new Error("resolve fail"))
    await act(async () => {
      await result.current.resolveModelRow(0, "https://civitai.com/models/1")
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("resolve fail"),
      "Could not resolve model URL"
    )

    act(() => {
      for (let i = 0; i < result.current.models.length; i++) {
        const slot = result.current.arch.slots[i]
        if (!slot) continue
        result.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://files.example/${slot.role}.safetensors`
        )
      }
    })

    const thumb = {
      bytes: [1],
      ext: "png",
      previewUrl: "blob:x",
    }
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
    act(() => result.current.pickThumbnail(thumb))

    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserBlueprint).toHaveBeenCalledWith(
      expect.objectContaining({ id: "my-pack", createNew: false })
    )
    expect(onSaved).toHaveBeenCalledWith("my-pack")
    revoke.mockRestore()
  })

  it("validates save and handles load/save errors", async () => {
    const onSaved = vi.fn()
    const { result } = renderHook(() => useRecipeBlueprintForm({ onSaved }))

    await act(async () => {
      await result.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalledWith("Name and id are required")

    act(() => {
      result.current.setName("N")
      result.current.setIdTouched(true)
      result.current.setIdManual("n")
      result.current.updateModelUrl(0, "")
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalled()

    act(() => {
      result.current.applyArch("z-image")
      result.current.setName("N")
      result.current.setIdManual("n")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        const slot = result.current.arch.slots[i]
        result.current.updateModelUrl(
          i,
          `https://files.example/${slot.role}.safetensors`
        )
      }
    })
    host.saveUserBlueprint.mockRejectedValueOnce(new Error("save fail"))
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("save fail"),
      "Couldn't save the Blueprint"
    )

    host.getBlueprint.mockRejectedValueOnce(new Error("load fail"))
    const cleared = vi.fn()
    renderHook(() =>
      useRecipeBlueprintForm({
        onSaved,
        editBlueprintId: "missing",
        onEditCleared: cleared,
      })
    )
    await waitFor(() => expect(cleared).toHaveBeenCalled())

    // provider resolve during save with bad filename
    const { result: r2 } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    act(() => {
      r2.current.setName("X")
      r2.current.setIdTouched(true)
      r2.current.setIdManual("x")
      r2.current.updateModelUrl(0, "https://civitai.com/models/9")
      // clear filename so save must resolve
      for (let i = 1; i < r2.current.models.length; i++) {
        const slot = r2.current.arch.slots[i]
        r2.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://f/${slot.role}.safetensors`
        )
      }
    })
    host.resolveModelUrl.mockResolvedValueOnce({
      filename: "",
      downloadUrl: "https://civitai.com/models/9",
    })
    await act(async () => {
      await r2.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalled()

    // guidance arch defaults branch
    const guidanceArch = ARCHES.find((a) => a.usesGuidance)
    if (guidanceArch) {
      act(() => r2.current.applyArch(guidanceArch.id))
      act(() => r2.current.confirmArchChange())
      act(() => {
        r2.current.setName("G")
        r2.current.setIdManual("g")
        for (let i = 0; i < r2.current.arch.slots.length; i++) {
          const slot = r2.current.arch.slots[i]
          r2.current.updateModelUrl(
            i,
            slot.defaultUrl ?? `https://f/${slot.role}.safetensors`
          )
        }
      })
      host.saveUserBlueprint.mockResolvedValueOnce(undefined)
      await act(async () => {
        await r2.current.handleSave()
      })
      const payload = host.saveUserBlueprint.mock.calls.at(-1)?.[0] as
        { defaults: Record<string, unknown> } | undefined
      expect(payload?.defaults.guidance).toBeDefined()
    }

    // resolve during save when filename lacks a dot
    const { result: r3 } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    act(() => {
      r3.current.applyArch("z-image")
      r3.current.setName("R")
      r3.current.setIdTouched(true)
      r3.current.setIdManual("r-resolve")
      for (let i = 0; i < r3.current.arch.slots.length; i++) {
        r3.current.updateModelUrl(i, `https://civitai.com/models/${i + 1}`)
      }
    })
    host.resolveModelUrl.mockResolvedValue({
      filename: "ok.safetensors",
      downloadUrl: "https://civitai.com/models/1",
    })
    host.saveUserBlueprint.mockResolvedValueOnce(undefined)
    await act(async () => {
      await r3.current.handleSave()
    })
    expect(host.resolveModelUrl).toHaveBeenCalled()

    host.resolveModelUrl.mockRejectedValueOnce(new Error("resolve save fail"))
    await act(async () => {
      await r3.current.handleSave()
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("resolve save fail"),
      "Could not resolve model URL"
    )

    // required filename with slash (from resolve)
    act(() => {
      r3.current.applyArch("z-image")
      r3.current.setName("Slash")
      r3.current.setIdManual("slash")
      for (let i = 0; i < r3.current.arch.slots.length; i++) {
        r3.current.updateModelUrl(i, `https://civitai.com/models/${i + 10}`)
      }
    })
    host.resolveModelUrl.mockResolvedValue({
      filename: "dir/model.safetensors",
      downloadUrl: "https://civitai.com/models/10",
    })
    await act(async () => {
      await r3.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalled()

    // save skips resolve for a version link whose filename already has an extension
    host.resolveModelUrl.mockClear()
    host.resolveModelUrl.mockResolvedValue({
      filename: "from-provider.safetensors",
      downloadUrl: "https://civitai.com/api/download/models/1",
    })
    const versionLink = (i: number) =>
      `https://civitai.com/models/${i + 20}?modelVersionId=${i + 30}`
    act(() => {
      r3.current.applyArch("z-image")
      r3.current.setName("Cached")
      r3.current.setIdManual("cached")
      for (let i = 0; i < r3.current.arch.slots.length; i++) {
        r3.current.updateModelUrl(i, versionLink(i))
      }
    })
    for (let i = 0; i < r3.current.arch.slots.length; i++) {
      await act(async () => {
        await r3.current.resolveModelRow(i, versionLink(i))
      })
    }
    expect(host.resolveModelUrl).toHaveBeenCalledWith(versionLink(0), "z-image")
    host.resolveModelUrl.mockClear()
    host.saveUserBlueprint.mockResolvedValueOnce(undefined)
    await act(async () => {
      await r3.current.handleSave()
    })
    expect(host.resolveModelUrl).not.toHaveBeenCalled()
    expect(host.saveUserBlueprint).toHaveBeenCalled()
  })

  it("saves a CivitAI model page as the version-pinned link for the arch", async () => {
    const onSaved = vi.fn()
    const { result } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    host.saveUserBlueprint.mockClear()
    host.resolveModelUrl.mockReset()
    host.resolveModelUrl.mockImplementation(async (url: string) => ({
      filename: `pinned-${url.split("/")[4]}.safetensors`,
      downloadUrl: `https://civitai.com/api/download/models/${url.split("/")[4]}00`,
    }))
    const page = (i: number) => `https://civitai.com/models/${i + 1}/name`
    act(() => {
      result.current.applyArch("sdxl")
      result.current.setName("Pinned")
      result.current.setIdTouched(true)
      result.current.setIdManual("pinned")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        result.current.updateModelUrl(i, page(i))
      }
    })
    // A filename already shown does not skip pinning a model page.
    for (let i = 0; i < result.current.arch.slots.length; i++) {
      await act(async () => {
        await result.current.resolveModelRow(i, page(i))
      })
    }
    expect(result.current.models[0].filename).toBe("pinned-1.safetensors")
    host.resolveModelUrl.mockClear()
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.resolveModelUrl).toHaveBeenCalledWith(page(0), "sdxl")
    const payload = host.saveUserBlueprint.mock.calls[0]?.[0] as {
      models: { url: string; filename: string }[]
    }
    expect(payload.models[0]).toMatchObject({
      url: "https://civitai.com/api/download/models/100",
      filename: "pinned-1.safetensors",
    })
    // The form now shows the saved link, so the next save keeps the same version.
    expect(result.current.models[0].url).toBe(
      "https://civitai.com/api/download/models/100"
    )
    expect(result.current.dirty).toBe(false)
  })

  it("rejects optional slot url with empty filename", async () => {
    const onSaved = vi.fn()
    const { result } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    notify.notifyError.mockClear()
    host.resolveModelUrl.mockReset()
    host.resolveModelUrl.mockResolvedValue({
      filename: "   ",
      downloadUrl: "https://files.example/",
    })
    act(() => {
      result.current.applyArch("sdxl")
    })
    act(() => {
      result.current.setName("Opt")
      result.current.setIdTouched(true)
      result.current.setIdManual("opt-empty")
      expect(result.current.arch.id).toBe("sdxl")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        const slot = result.current.arch.slots[i]
        if (slot.required) {
          result.current.updateModelUrl(
            i,
            `https://cdn.example/${slot.role}.safetensors`
          )
        } else {
          result.current.updateModelUrl(i, "https://files.example/")
        }
      }
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalledWith(
      expect.stringMatching(/could not read a filename/i)
    )
    expect(onSaved).not.toHaveBeenCalled()
  })

  it("covers load cancel, resolve skip, footer, and arch default fields", async () => {
    const onSaved = vi.fn()
    host.getBlueprint.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          setTimeout(
            () =>
              resolve({
                id: "slow",
                name: "Slow",
                arch: "z-image",
                models: [],
                defaults: {},
                capabilities: { negative: false },
                thumbnailPath: null,
              }),
            50
          )
        })
    )
    const { unmount } = renderHook(() =>
      useRecipeBlueprintForm({
        onSaved,
        editBlueprintId: "slow",
      })
    )
    unmount()

    const { result } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    act(() => {
      result.current.applyArch("chroma")
      result.current.setName("")
    })
    expect(result.current.footerStatus).toContain("needs a name")

    act(() => {
      result.current.setName("Chroma")
      result.current.setIdTouched(true)
      result.current.setIdManual("chroma")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        const slot = result.current.arch.slots[i]
        result.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://f/${slot.role}.safetensors`
        )
      }
    })
    expect(result.current.footerStatus).toContain("models ready")

    await act(async () => {
      await result.current.resolveModelRow(0, "   ")
    })
    expect(host.resolveModelUrl).not.toHaveBeenCalled()

    act(() => {
      result.current.updateModelUrl(0, "https://cdn.example/direct.safetensors")
    })
    await act(async () => {
      await result.current.resolveModelRow(
        0,
        "https://cdn.example/direct.safetensors"
      )
    })

    host.getBlueprint.mockResolvedValueOnce({
      id: "with-thumb",
      name: "WT",
      arch: "z-image",
      models: [],
      defaults: {},
      capabilities: { negative: false },
      thumbnailPath: "/t.png",
    })
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
    const { result: r2 } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved, editBlueprintId: "with-thumb" })
    )
    act(() => {
      r2.current.pickThumbnail({
        bytes: [1],
        ext: "png",
        previewUrl: "blob:x",
      })
    })
    await waitFor(() => expect(r2.current.loadingEdit).toBe(false))
    expect(revoke).toHaveBeenCalled()
    revoke.mockRestore()

    act(() => {
      r2.current.updateModelUrl(0, "https://civitai.com/models/1")
    })
    await act(async () => {
      await r2.current.resolveModelRow(0, "https://civitai.com/models/1")
    })
    act(() => {
      r2.current.updateModelUrl(0, "https://other.example/file.safetensors")
    })
    host.resolveModelUrl.mockResolvedValueOnce({
      filename: "late.safetensors",
      downloadUrl: "https://civitai.com/models/1",
    })
    await act(async () => {
      await r2.current.resolveModelRow(0, "https://civitai.com/models/1")
    })
  })

  it("covers load edge cases, invalid arch, and footer missing slots", async () => {
    const onSaved = vi.fn()
    const onEditCleared = vi.fn()

    host.getBlueprint.mockResolvedValueOnce({
      id: "rich",
      name: "Rich",
      description: null,
      arch: "not-real",
      sampler: "custom",
      scheduler: "custom",
      capabilities: null,
      defaults: { steps: 12, cfg: 6, guidance: 4 },
      models: [
        {
          role: "",
          path: "p",
          filename: "orphan.safetensors",
          url: "https://x/o.safetensors",
        },
        {
          role: "unet",
          path: "diffusion_models",
          filename: "u.safetensors",
          url: "https://x/u.safetensors",
        },
      ],
      thumbnailPath: null,
    })
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({
        onSaved,
        editBlueprintId: "rich",
        onEditCleared,
      })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.unknownArch).toBe("not-real")
    expect(result.current.description).toBe("")

    host.getBlueprint.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          setTimeout(
            () =>
              resolve({
                id: "slow",
                name: "Slow",
                arch: "z-image",
                models: [],
                defaults: {},
                capabilities: { negative: false },
                thumbnailPath: null,
              }),
            50
          )
        })
    )
    const { unmount } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved, editBlueprintId: "slow" })
    )
    unmount()
    await act(async () => {
      await new Promise((r) => setTimeout(r, 60))
    })

    host.getBlueprint.mockRejectedValueOnce("load string")
    renderHook(() =>
      useRecipeBlueprintForm({
        onSaved,
        editBlueprintId: "bad",
        onEditCleared,
      })
    )
    await waitFor(() => expect(onEditCleared).toHaveBeenCalled())

    const { result: r3 } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    act(() => r3.current.applyArch("not-an-arch" as never))
    expect(r3.current.archId).toBe("z-image")

    act(() => {
      r3.current.setName("Miss")
      r3.current.setIdTouched(true)
      r3.current.setIdManual("miss")
      r3.current.applyArch("z-image")
      r3.current.updateModelUrl(0, "")
    })
    expect(r3.current.footerStatus).toContain("model missing")
    expect(r3.current.missingSlots.length).toBeGreaterThan(0)

    act(() => {
      for (let i = 0; i < r3.current.arch.slots.length; i++) {
        const slot = r3.current.arch.slots[i]
        r3.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://cdn/${slot.role}.safetensors`
        )
      }
    })
    expect(r3.current.footerStatus).toContain("models ready")

    act(() => {
      r3.current.updateModelUrl(0, "https://civitai.com/models/no-ext")
    })
    expect(r3.current.models[0].filename).toBe("")

    host.resolveModelUrl.mockResolvedValueOnce({
      filename: "",
      downloadUrl: "https://civitai.com/models/no-ext",
    })
    await act(async () => {
      await r3.current.resolveModelRow(0, "https://civitai.com/models/no-ext")
    })

    host.resolveModelUrl.mockRejectedValueOnce("resolve str")
    await act(async () => {
      await r3.current.resolveModelRow(0, "https://civitai.com/models/1")
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("resolve str"),
      "Could not resolve model URL"
    )

    host.saveUserBlueprint.mockRejectedValueOnce("save str")
    act(() => {
      r3.current.setName("Save")
      r3.current.setIdManual("save")
      for (let i = 0; i < r3.current.arch.slots.length; i++) {
        const slot = r3.current.arch.slots[i]
        r3.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://cdn/${slot.role}.safetensors`
        )
      }
    })
    await act(async () => {
      await r3.current.handleSave()
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText("save str"),
      "Couldn't save the Blueprint"
    )

    const negArch = ARCHES.find((a) => !a.capabilities.negative)!
    act(() => {
      r3.current.applyArch(negArch.id)
      r3.current.setAllowNegative(true)
      r3.current.setName("Neg")
      r3.current.setIdManual("neg")
      for (let i = 0; i < r3.current.arch.slots.length; i++) {
        const slot = r3.current.arch.slots[i]
        r3.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://cdn/${slot.role}.safetensors`
        )
      }
    })
    host.saveUserBlueprint.mockResolvedValueOnce(undefined)
    await act(async () => {
      await r3.current.handleSave()
    })
    const negPayload = host.saveUserBlueprint.mock.calls.at(-1)?.[0] as
      { capabilities: { negative: boolean } } | undefined
    expect(negPayload?.capabilities.negative).toBe(false)

    host.getBlueprint.mockResolvedValueOnce({
      id: "edit2",
      name: "Edit2",
      arch: "z-image",
      models: [],
      defaults: {},
      capabilities: { negative: false },
      thumbnailPath: null,
    })
    const { result: r4 } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved, editBlueprintId: "edit2" })
    )
    await waitFor(() => expect(r4.current.loadingEdit).toBe(false))
    act(() => {
      r4.current.setSampler("  ")
      r4.current.setScheduler("  ")
      for (let i = 0; i < r4.current.arch.slots.length; i++) {
        const slot = r4.current.arch.slots[i]
        r4.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://cdn/${slot.role}.safetensors`
        )
      }
    })
    host.saveUserBlueprint.mockResolvedValueOnce(undefined)
    await act(async () => {
      await r4.current.handleSave()
    })
    expect(notify.notifySuccess).toHaveBeenCalledWith(
      "Blueprint updated",
      "edit2"
    )
  })

  it("covers non-finite defaults, optional slot errors, and resolve reuse", async () => {
    const onSaved = vi.fn()
    host.getBlueprint.mockResolvedValueOnce({
      id: "nan",
      name: "Nan",
      arch: "z-image",
      models: [],
      defaults: { steps: "x", cfg: NaN, guidance: undefined },
      capabilities: { negative: false },
      thumbnailPath: null,
    })
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved, editBlueprintId: "nan" })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))

    const requiredArch = ARCHES.find((a) => a.slots.every((s) => s.required))!
    act(() => {
      result.current.applyArch(requiredArch.id)
      result.current.setName("Req")
      result.current.setIdManual("req")
      result.current.setIdTouched(true)
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        result.current.updateModelUrl(
          i,
          `https://civitai.com/models/${i}?modelVersionId=1`
        )
      }
    })
    host.resolveModelUrl.mockResolvedValue({
      filename: "bad/name.safetensors",
      downloadUrl: "https://civitai.com/models/0",
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notify.notifyError).toHaveBeenCalledWith(
      expect.stringMatching(/could not read a filename/i)
    )

    host.resolveModelUrl.mockImplementation(async (url: string) => ({
      filename: "already.safetensors",
      downloadUrl: url,
    }))
    act(() => {
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        result.current.updateModelUrl(
          i,
          `https://cdn.example.com/${result.current.arch.slots[i].role}.safetensors`
        )
      }
    })
    const resolveCallsBefore = host.resolveModelUrl.mock.calls.length
    host.saveUserBlueprint.mockResolvedValueOnce(undefined)
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.resolveModelUrl.mock.calls.length).toBe(resolveCallsBefore)

    act(() => {
      result.current.setName("")
    })
    expect(result.current.footerStatus).toContain("needs a name")
    act(() => {
      result.current.setName("Two")
      result.current.setIdManual("two")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        result.current.updateModelUrl(i, "")
      }
    })
    expect(result.current.footerStatus).toContain("models missing")
  })
})

describe("useRecipeBlueprintForm ids and single-shot save", () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it("derives a valid id from a non-Latin name and lowercases typed ids", () => {
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn() })
    )
    act(() => result.current.setName("風景"))
    expect(result.current.id).toMatch(/^blueprint-[a-z0-9]+$/)

    act(() => {
      result.current.setIdTouched(true)
      result.current.setIdManual("My Pack")
    })
    expect(result.current.id).toBe("my-pack")
  })

  it("saves a new blueprint once on double-click while URLs resolve", async () => {
    let releaseResolve = () => {}
    const gate = new Promise<void>((resolve) => {
      releaseResolve = resolve
    })
    host.resolveModelUrl.mockImplementation(async (url: string) => {
      await gate
      return { filename: "resolved.safetensors", downloadUrl: url }
    })
    const onSaved = vi.fn()
    const { result } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    act(() => {
      result.current.applyArch("z-image")
      result.current.setName("My Flux!")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        result.current.updateModelUrl(i, `https://civitai.com/models/${i + 1}`)
      }
    })

    let first: Promise<void> = Promise.resolve()
    let second: Promise<void> = Promise.resolve()
    act(() => {
      first = result.current.handleSave()
    })
    // Busy (and so the Save button disabled) while URLs are still resolving.
    expect(result.current.busy).toBe(true)
    act(() => {
      second = result.current.handleSave()
    })
    await act(async () => {
      releaseResolve()
      await Promise.all([first, second])
    })

    expect(host.saveUserBlueprint).toHaveBeenCalledTimes(1)
    expect(host.saveUserBlueprint).toHaveBeenCalledWith(
      expect.objectContaining({ id: "my-flux", createNew: true })
    )
    expect(onSaved).toHaveBeenCalledTimes(1)
    expect(result.current.busy).toBe(false)
  })

  it("shows the backend refusal when the id is already taken", async () => {
    host.resolveModelUrl.mockImplementation(async (url: string) => ({
      filename: "resolved.safetensors",
      downloadUrl: url,
    }))
    host.saveUserBlueprint.mockRejectedValueOnce(
      new Error(
        "A Blueprint with the id 'my-flux' already exists. Pick another id, such as 'my-flux-2'."
      )
    )
    const onSaved = vi.fn()
    const { result } = renderHook(() => useRecipeBlueprintForm({ onSaved }))
    act(() => {
      result.current.applyArch("z-image")
      result.current.setName("My Flux")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        result.current.updateModelUrl(i, `https://civitai.com/models/${i + 1}`)
      }
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(notifyHostError).toHaveBeenCalledWith(
      withErrorText(
        "A Blueprint with the id 'my-flux' already exists. Pick another id, such as 'my-flux-2'."
      ),
      "Couldn't save the Blueprint"
    )
    expect(onSaved).not.toHaveBeenCalled()
    expect(result.current.busy).toBe(false)

    // One click puts the suggested id in the field; Save then uses it.
    expect(result.current.idSuggestion).toEqual({
      taken: "my-flux",
      suggestion: "my-flux-2",
    })
    act(() => result.current.applySuggestedId())
    expect(result.current.id).toBe("my-flux-2")
    expect(result.current.idSuggestion).toBeNull()
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserBlueprint).toHaveBeenLastCalledWith(
      expect.objectContaining({ id: "my-flux-2", createNew: true })
    )
    expect(onSaved).toHaveBeenCalledWith("my-flux-2")
  })

  it("offers no id when the save failed for another reason", async () => {
    host.saveUserBlueprint.mockRejectedValueOnce(new Error("disk full"))
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn() })
    )
    act(() => {
      result.current.applyArch("z-image")
      result.current.setName("My Flux")
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        result.current.updateModelUrl(i, `https://x/m${i}.safetensors`)
      }
    })
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserBlueprint).toHaveBeenCalled()
    expect(result.current.idSuggestion).toBeNull()
  })
})

describe("useRecipeBlueprintForm edits keep what the form does not show", () => {
  const flux = ARCHES.find((a) => a.id === "flux")!
  const savedModels = [
    ...flux.slots.map((slot) => ({
      role: slot.role,
      path: slot.path,
      filename: `${slot.role}.safetensors`,
      url: `https://cdn.example/${slot.role}.safetensors`,
      sha256: `sha-${slot.role}`,
      gated: false,
      ready: true,
    })),
    // Hand-added model the arch has no slot for.
    {
      role: "upscaler",
      path: "upscale_models",
      filename: "4x.pth",
      url: "https://cdn.example/4x.pth",
      sha256: "sha-up",
      gated: true,
      ready: false,
    },
  ]

  beforeEach(() => {
    vi.clearAllMocks()
    host.saveUserBlueprint.mockResolvedValue(undefined)
    host.getBlueprint.mockResolvedValue({
      id: "hand-edited",
      name: "Hand edited",
      description: "d",
      category: "photo",
      runtime: "comfyui-nightly",
      flowType: "img2img",
      arch: "flux",
      sampler: "euler",
      scheduler: "simple",
      capabilities: { negative: false },
      defaults: {
        width: 832,
        height: 1216,
        steps: 25,
        guidance: 3,
        seed: 42,
        myKnob: "x",
      },
      models: savedModels,
      thumbnailPath: "/saved/thumbnail.png",
    })
  })

  async function loadEdit() {
    const onSaved = vi.fn()
    const view = renderHook(() =>
      useRecipeBlueprintForm({ onSaved, editBlueprintId: "hand-edited" })
    )
    await waitFor(() => expect(view.result.current.loadingEdit).toBe(false))
    return { ...view, onSaved }
  }

  function lastPayload() {
    return host.saveUserBlueprint.mock.calls.at(-1)?.[0] as {
      category: string
      runtime: string
      flowType: string
      defaults: Record<string, unknown>
      models: Array<Record<string, unknown>>
    }
  }

  it("keeps extra models, checksums, custom size and other saved defaults", async () => {
    const { result } = await loadEdit()
    act(() => result.current.setSteps(30))
    await act(async () => {
      await result.current.handleSave()
    })

    const payload = lastPayload()
    expect(payload.category).toBe("photo")
    expect(payload.runtime).toBe("comfyui-nightly")
    expect(payload.flowType).toBe("img2img")
    expect(payload.defaults).toMatchObject({
      width: 832,
      height: 1216,
      seed: 42,
      myKnob: "x",
      steps: 30,
      guidance: 3,
      cfg: 1,
    })
    expect(payload.models).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          role: "upscaler",
          filename: "4x.pth",
          sha256: "sha-up",
          gated: true,
        }),
        expect.objectContaining({
          role: flux.slots[0].role,
          sha256: `sha-${flux.slots[0].role}`,
        }),
      ])
    )
    expect(payload.models).toHaveLength(savedModels.length)
  })

  it("drops a checksum when its URL changes, and arch-specific extras on an arch switch", async () => {
    const { result } = await loadEdit()
    act(() =>
      result.current.updateModelUrl(0, "https://cdn.example/new.safetensors")
    )
    await act(async () => {
      await result.current.handleSave()
    })
    const changed = lastPayload().models.find(
      (m) => m.role === flux.slots[0].role
    )
    expect(changed?.sha256).toBeNull()

    act(() => result.current.applyArch("z-image"))
    act(() => result.current.confirmArchChange())
    act(() => {
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        const slot = result.current.arch.slots[i]
        result.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://cdn.example/z-${slot.role}.safetensors`
        )
      }
    })
    await act(async () => {
      await result.current.handleSave()
    })
    const switched = lastPayload()
    expect(switched.models.some((m) => m.role === "upscaler")).toBe(false)
    expect(switched.defaults.myKnob).toBeUndefined()
    // Still the pack's own category: that is not arch-specific.
    expect(switched.category).toBe("photo")
  })

  it("does not bring back extras an earlier save dropped", async () => {
    const { result } = await loadEdit()
    const fillSlots = () => {
      for (let i = 0; i < result.current.arch.slots.length; i++) {
        const slot = result.current.arch.slots[i]
        act(() =>
          result.current.updateModelUrl(
            i,
            `https://cdn.example/${result.current.arch.id}-${slot.role}.safetensors`
          )
        )
      }
    }

    // Save once on another arch: the flux-only extras are dropped from disk.
    act(() => result.current.applyArch("z-image"))
    act(() => result.current.confirmArchChange())
    fillSlots()
    await act(async () => {
      await result.current.handleSave()
    })
    expect(lastPayload().models.some((m) => m.role === "upscaler")).toBe(false)

    // Back to flux and save again: the pack as first loaded must not leak back in.
    act(() => result.current.applyArch("flux"))
    act(() => result.current.confirmArchChange())
    fillSlots()
    await act(async () => {
      await result.current.handleSave()
    })
    const again = lastPayload()
    expect(again.models.some((m) => m.role === "upscaler")).toBe(false)
    expect(again.defaults.myKnob).toBeUndefined()
    expect(again.defaults.width).toBe(flux.defaults.width)
  })

  it("writes thumbnail changes only on Save", async () => {
    const revoke = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => {})
    const { result } = await loadEdit()

    act(() =>
      result.current.pickThumbnail({
        bytes: [1, 2],
        ext: "png",
        previewUrl: "blob:new",
      })
    )
    expect(result.current.pendingThumb?.previewUrl).toBe("blob:new")
    expect(host.setUserBlueprintThumbnail).not.toHaveBeenCalled()

    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.setUserBlueprintThumbnail).toHaveBeenCalledWith(
      "hand-edited",
      [1, 2],
      "png"
    )
    // The manifest is saved first, then the image.
    expect(host.saveUserBlueprint.mock.invocationCallOrder[0]).toBeLessThan(
      host.setUserBlueprintThumbnail.mock.invocationCallOrder[0]
    )
    expect(result.current.pendingThumb).toBeNull()
    expect(result.current.thumbnailPath).toBe("/t.png")

    act(() => result.current.clearThumbnail())
    expect(result.current.thumbnailPath).toBeNull()
    expect(host.clearUserBlueprintThumbnail).not.toHaveBeenCalled()
    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.clearUserBlueprintThumbnail).toHaveBeenCalledWith("hand-edited")
    revoke.mockRestore()
  })

  it("leaving without Save writes nothing", async () => {
    const { result, unmount } = await loadEdit()
    act(() => {
      result.current.pickThumbnail({
        bytes: [1],
        ext: "png",
        previewUrl: "blob:x",
      })
    })
    act(() => result.current.clearThumbnail())
    unmount()
    expect(host.saveUserBlueprint).not.toHaveBeenCalled()
    expect(host.setUserBlueprintThumbnail).not.toHaveBeenCalled()
    expect(host.clearUserBlueprintThumbnail).not.toHaveBeenCalled()
  })

  it("tracks unsaved changes from load to save", async () => {
    const { result } = await loadEdit()
    expect(result.current.dirty).toBe(false)

    act(() => result.current.setName("Renamed"))
    expect(result.current.dirty).toBe(true)
    act(() => result.current.setName("Hand edited"))
    expect(result.current.dirty).toBe(false)

    act(() => result.current.clearThumbnail())
    expect(result.current.dirty).toBe(true)
    act(() => result.current.setSteps(31))
    await act(async () => {
      await result.current.handleSave()
    })
    expect(result.current.dirty).toBe(false)
  })

  it("an untouched new form is not dirty", () => {
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn() })
    )
    expect(result.current.dirty).toBe(false)
    act(() => result.current.setName("Something"))
    expect(result.current.dirty).toBe(true)
  })
})

describe("useRecipeBlueprintForm arch switches", () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it("asks before replacing model URLs the user entered", () => {
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn() })
    )
    const mine = "https://cdn.example/my-unet.safetensors"
    act(() => result.current.updateModelUrl(0, mine))

    act(() => result.current.applyArch("sdxl"))
    expect(result.current.archId).toBe("z-image")
    expect(result.current.pendingArch).toBe("sdxl")

    // Keep current: nothing changes.
    act(() => result.current.cancelArchChange())
    expect(result.current.pendingArch).toBeNull()
    expect(result.current.archId).toBe("z-image")
    expect(result.current.models[0].url).toBe(mine)

    // Confirm: the new arch's slots replace the entered URL.
    act(() => result.current.applyArch("sdxl"))
    act(() => result.current.confirmArchChange())
    expect(result.current.pendingArch).toBeNull()
    expect(result.current.archId).toBe("sdxl")
    expect(result.current.models.map((m) => m.role)).toEqual(
      ARCHES.find((a) => a.id === "sdxl")!.slots.map((s) => s.role)
    )
    expect(result.current.models.some((m) => m.url === mine)).toBe(false)
  })

  it("switches straight away when only the prefilled defaults are there", () => {
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn() })
    )
    act(() => result.current.applyArch("flux"))
    expect(result.current.archId).toBe("flux")
    expect(result.current.pendingArch).toBeNull()

    // Clearing a URL is not "entered" either.
    act(() => result.current.updateModelUrl(1, ""))
    act(() => result.current.applyArch("sd3.5"))
    expect(result.current.archId).toBe("sd3.5")
  })

  it("ignores a switch while the blueprint is still loading", () => {
    host.getBlueprint.mockReturnValue(new Promise(() => {}))
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn(), editBlueprintId: "slow" })
    )
    expect(result.current.loadingEdit).toBe(true)
    act(() => result.current.applyArch("sdxl"))
    expect(result.current.archId).toBe("z-image")
    expect(result.current.pendingArch).toBeNull()
  })
})

describe("useRecipeBlueprintForm unknown arch", () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  function loadPack(arch: string) {
    host.getBlueprint.mockResolvedValueOnce({
      id: "future",
      name: "Future",
      description: "",
      arch,
      capabilities: { negative: true },
      defaults: { steps: 40, cfg: 5 },
      models: [
        {
          role: "unet",
          path: "diffusion_models",
          filename: "f.safetensors",
          url: "https://x/f.safetensors",
        },
      ],
      thumbnailPath: null,
    })
    return renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn(), editBlueprintId: "future" })
    )
  }

  it("opens read-only and never saves it as another arch", async () => {
    const { result } = loadPack("hidream")
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.unknownArch).toBe("hidream")
    expect(result.current.name).toBe("Future")
    expect(result.current.footerStatus).toBe("Unknown model family · read-only")

    // No switch to a known arch either: the picker is not offered.
    act(() => result.current.applyArch("sdxl"))
    expect(result.current.pendingArch).toBeNull()

    await act(async () => {
      await result.current.handleSave()
    })
    expect(host.saveUserBlueprint).not.toHaveBeenCalled()
    expect(notify.notifyError).toHaveBeenCalledWith(
      expect.stringContaining('"hidream"'),
      "Can't save this blueprint"
    )
    expect(result.current.dirty).toBe(false)
  })

  it("a known arch (or an alias Rust already resolved) loads as usual", async () => {
    const { result } = loadPack("sd3.5")
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.unknownArch).toBeNull()
    expect(result.current.archId).toBe("sd3.5")
  })
})

describe("useRecipeBlueprintForm Generate defaults", () => {
  beforeEach(() => {
    vi.clearAllMocks()
    host.saveUserBlueprint.mockResolvedValue(undefined)
  })

  function newForm(archId: (typeof ARCHES)[number]["id"]) {
    const view = renderHook(() => useRecipeBlueprintForm({ onSaved: vi.fn() }))
    act(() => view.result.current.applyArch(archId))
    act(() => {
      view.result.current.setName("Pack")
      view.result.current.arch.slots.forEach((slot, i) =>
        view.result.current.updateModelUrl(
          i,
          slot.defaultUrl ?? `https://cdn.example/${slot.role}.safetensors`
        )
      )
    })
    return view
  }

  async function save(result: {
    current: { handleSave: () => Promise<void> }
  }) {
    await act(async () => {
      await result.current.handleSave()
    })
  }

  it("refuses an empty, zero or negative Steps or CFG instead of saving it", async () => {
    const { result } = newForm("sdxl")

    act(() => result.current.setSteps(null))
    await save(result)
    expect(notify.notifyError).toHaveBeenLastCalledWith(
      "Steps needs a value from 1 to 150",
      "Check Generate defaults"
    )

    act(() => result.current.setSteps(0))
    await save(result)
    expect(notify.notifyError).toHaveBeenLastCalledWith(
      "Steps must be from 1 to 150",
      "Check Generate defaults"
    )

    act(() => {
      result.current.setSteps(25)
      result.current.setCfg(-1)
    })
    await save(result)
    expect(notify.notifyError).toHaveBeenLastCalledWith(
      "CFG must be from 1 to 30",
      "Check Generate defaults"
    )
    expect(host.saveUserBlueprint).not.toHaveBeenCalled()

    act(() => result.current.setCfg(6.5))
    await save(result)
    expect(host.saveUserBlueprint).toHaveBeenCalledWith(
      expect.objectContaining({
        defaults: expect.objectContaining({ steps: 25, cfg: 6.5 }),
      })
    )
  })

  it("checks Guidance on guidance archs, and not the hidden CFG", async () => {
    const { result } = newForm("flux")
    act(() => {
      result.current.setGuidance(0)
      result.current.setCfg(null)
    })
    await save(result)
    expect(notify.notifyError).toHaveBeenLastCalledWith(
      "Guidance must be from 1 to 30",
      "Check Generate defaults"
    )
    expect(host.saveUserBlueprint).not.toHaveBeenCalled()

    act(() => result.current.setGuidance(3.5))
    await save(result)
    expect(host.saveUserBlueprint).toHaveBeenCalledWith(
      expect.objectContaining({
        defaults: expect.objectContaining({ guidance: 3.5, cfg: 1 }),
      })
    )
  })

  it("saves Flux.1 Schnell as Flux with its marker, keeping the models", async () => {
    const { result } = newForm("flux")
    const models = result.current.models
    // Same slots: picking the variant never asks to drop the entered URLs.
    act(() => result.current.applyArch("flux:schnell"))
    expect(result.current.pendingArch).toBeNull()
    expect(result.current.archId).toBe("flux:schnell")
    expect(result.current.models).toEqual(models)
    expect(result.current.steps).toBe(4)

    await save(result)
    const payload = host.saveUserBlueprint.mock.calls[0][0]
    expect(payload.arch).toBe("flux")
    expect(payload.defaults).toMatchObject({
      fluxVariant: "schnell",
      steps: 4,
      cfg: 1,
    })
    expect(payload.defaults).not.toHaveProperty("guidance")
  })

  it("opens a saved Schnell Blueprint as Flux.1 Schnell", async () => {
    host.getBlueprint.mockResolvedValue({
      id: "fast",
      name: "Fast",
      description: "",
      arch: "flux",
      sampler: "euler",
      scheduler: "simple",
      capabilities: { negative: false, loras: true },
      defaults: { steps: 4, cfg: 1, fluxVariant: "schnell" },
      models: [],
      thumbnailPath: null,
    })
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn(), editBlueprintId: "fast" })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.archId).toBe("flux:schnell")
    expect(result.current.arch.label).toBe("Flux.1 Schnell")
  })

  it("loads a saved 0, negative or missing default as the arch's own", async () => {
    const sdxl = ARCHES.find((a) => a.id === "sdxl")!
    host.getBlueprint.mockResolvedValue({
      id: "broken",
      name: "Broken",
      description: "",
      arch: "sdxl",
      sampler: "euler",
      scheduler: "normal",
      capabilities: { negative: true },
      defaults: { steps: 0, cfg: -3, guidance: null },
      models: [],
      thumbnailPath: null,
    })
    const { result } = renderHook(() =>
      useRecipeBlueprintForm({ onSaved: vi.fn(), editBlueprintId: "broken" })
    )
    await waitFor(() => expect(result.current.loadingEdit).toBe(false))
    expect(result.current.steps).toBe(sdxl.defaults.steps)
    expect(result.current.cfg).toBe(sdxl.defaults.cfg)
  })
})
